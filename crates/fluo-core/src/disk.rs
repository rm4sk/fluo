use crate::{Error, Library, Result, backup, scanner};
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Default, Serialize)]
pub struct DiskUsage {
    pub game_bytes: u64,
    pub screenshot_bytes: u64,
    pub roots: usize,
    /// Unavailable roots or entries, not the number of skipped files beneath them.
    pub skipped: usize,
}

fn allowed_root(dir: &Path) -> bool {
    if !scanner::local(dir) || dir.parent().is_none() {
        return false;
    }
    let mut prefix = PathBuf::new();
    for component in dir.components() {
        prefix.push(component);
        match component {
            Component::Prefix(_) | Component::RootDir => continue,
            Component::Normal(name) if !name.to_string_lossy().contains(':') => {
                if backup::linked(&prefix).unwrap_or(true) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    dir.is_dir()
}

fn measure(dir: &Path, skipped: &mut usize, cancel: &mut impl FnMut() -> bool) -> Option<u64> {
    let mut todo = vec![dir.to_owned()];
    let mut total = 0_u64;
    while let Some(folder) = todo.pop() {
        if cancel() {
            return None;
        }
        if backup::linked(&folder).unwrap_or(true) {
            *skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            *skipped += 1;
            continue;
        };
        for entry in entries {
            if cancel() {
                return None;
            }
            let Ok(entry) = entry else {
                *skipped += 1;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                *skipped += 1;
                continue;
            };
            if backup::is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                todo.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Some(total)
}

impl Library {
    /// Only traverse the current game's folder. A relocation can finish while this worker runs.
    pub fn game_disk_usage(
        &self,
        game: i64,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<Option<DiskUsage>> {
        const MISSING: &str = "Папка игры недоступна. Проверьте путь и подключение диска.";
        let current = || -> Result<String> {
            self.0
                .query_row(
                    "SELECT folder_path FROM games WHERE id=?1 AND is_missing=0",
                    [game],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or(Error::Invalid(MISSING))
        };
        if cancel() {
            return Ok(None);
        }
        let path = current()?;
        let folder = Path::new(&path);
        if !allowed_root(folder) {
            return Err(Error::Invalid(MISSING));
        }
        let mut skipped = 0;
        let Some(game_bytes) = measure(folder, &mut skipped, &mut cancel) else {
            return Ok(None);
        };
        if cancel() {
            return Ok(None);
        }
        if current()? != path || !allowed_root(folder) {
            return Err(Error::Invalid(MISSING));
        }
        Ok(Some(DiskUsage {
            game_bytes,
            roots: 1,
            skipped,
            screenshot_bytes: 0,
        }))
    }

    /// Called only on explicit request. Do not retain a SQLite reader during the traversal.
    pub fn disk_usage(
        &self,
        root: &Path,
        include_hidden: bool,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<Option<DiskUsage>> {
        let folders = {
            let mut query = self
                .0
                .prepare("SELECT folder_path FROM games WHERE is_missing=0 AND (?1 OR hidden=0)")?;
            let rows = query.query_map([include_hidden], |row| {
                row.get::<_, String>(0).map(PathBuf::from)
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut report = DiskUsage::default();
        let mut roots = HashSet::new();
        let mut ordered = folders;
        ordered.sort_by_key(|folder| folder.components().count());
        for folder in ordered {
            if cancel() {
                return Ok(None);
            }
            if !allowed_root(&folder) {
                report.skipped += 1;
                continue;
            }
            let key = PathBuf::from(folder.to_string_lossy().to_lowercase());
            if key.ancestors().any(|parent| roots.contains(parent)) {
                continue;
            }
            roots.insert(key);
            let Some(size) = measure(&folder, &mut report.skipped, &mut cancel) else {
                return Ok(None);
            };
            report.game_bytes = report.game_bytes.saturating_add(size);
        }
        report.roots = roots.len();
        let screenshots = root.join("Screenshots");
        if screenshots.try_exists().unwrap_or(true) {
            if allowed_root(&screenshots) {
                let Some(size) = measure(&screenshots, &mut report.skipped, &mut cancel) else {
                    return Ok(None);
                };
                report.screenshot_bytes = size;
            } else {
                report.skipped += 1;
            }
        }
        Ok((!cancel()).then_some(report))
    }
}
