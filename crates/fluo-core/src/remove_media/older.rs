//! Optional cleanup of launcher images. Never inspect a game folder for art.
use super::{MediaPlan, key, owned};
use crate::{Error, Library, Result, artwork::read_image, backup};
use rusqlite::Connection;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
};

pub(super) const CHANGED: Error =
    Error::Invalid("Список изображений изменился. Откройте меню удаления заново.");
const LARGE: Error = Error::Invalid("Слишком много старых изображений для безопасной проверки.");

#[derive(Serialize)]
pub struct OlderArt {
    pub files: Vec<String>,
    pub stamp: String,
}

impl Library {
    pub fn older_art(&self, game: i64, expected_folder: &str) -> Result<OlderArt> {
        let root = super::media_root(&self.0)?;
        let plan = MediaPlan::read(&self.0, game, &root, true)?;
        plan.review(&self.0, game, expected_folder)
    }
    pub fn remove_with_older_art(
        &mut self,
        game: i64,
        expected_folder: &str,
        stamp: &str,
    ) -> Result<super::RemovedMedia> {
        self.remove_selected_media(game, expected_folder, Some(stamp))
    }
}

// 1.7.1 wrote <id> and <id>_custom. Rust uses the same ID with an
// exact six-character tempfile suffix. Do not glob arbitrary user files.
fn variant(relative: &str, game: i64, kind: &str) -> bool {
    if !owned(relative, game, kind) {
        return false;
    }
    let Some(stem) = Path::new(relative).file_stem().and_then(|v| v.to_str()) else {
        return false;
    };
    stem == game.to_string()
        || stem == format!("{game}_custom")
        || stem
            .rsplit_once('_')
            .is_some_and(|(_, tail)| tail.len() == 6)
}

impl MediaPlan {
    pub(super) fn find_older(
        &mut self,
        root: &Path,
        game: i64,
        referenced: &HashSet<PathBuf>,
        folders: &HashSet<PathBuf>,
    ) -> Result<()> {
        if backup::linked(root)? {
            return Err(CHANGED);
        }
        let mut budget = 128 * 1024 * 1024usize;
        for kind in ["Covers", "Banners"] {
            let folder = root.join(kind);
            if key(&folder)
                .ancestors()
                .any(|parent| folders.contains(parent))
            {
                continue;
            }
            match fs::symlink_metadata(&folder) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
                Ok(m) if !m.is_dir() || backup::is_link(&m) => continue,
                Ok(_) => {}
            }
            for entry in fs::read_dir(&folder)? {
                let entry = entry?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let relative = format!("{kind}/{name}");
                if !variant(&relative, game, kind) || referenced.contains(&key(&entry.path())) {
                    continue;
                }
                let meta = fs::symlink_metadata(entry.path())?;
                if !meta.is_file() || backup::is_link(&meta) || meta.len() > 16 * 1024 * 1024 {
                    continue;
                }
                budget = budget.checked_sub(meta.len() as usize).ok_or(LARGE)?;
                let Ok((bytes, ext)) = read_image(&entry.path(), false) else {
                    continue;
                };
                let suffix = name.rsplit_once('.').unwrap().1.to_ascii_lowercase();
                if suffix != ext && !(suffix == "jpeg" && ext == "jpg") {
                    continue;
                }
                self.older.insert(relative, Sha256::digest(&bytes).into());
                if self.older.len() > 128 {
                    return Err(LARGE);
                }
            }
        }
        Ok(())
    }

    pub(super) fn review(
        &self,
        db: &Connection,
        game: i64,
        expected_folder: &str,
    ) -> Result<OlderArt> {
        let folder: String =
            db.query_row("SELECT folder_path FROM games WHERE id=?1", [game], |r| {
                r.get(0)
            })?;
        if folder != expected_folder {
            return Err(CHANGED);
        }
        let mut hash = Sha256::new();
        hash.update(game.to_le_bytes());
        hash.update(folder.as_bytes());
        for (file, digest) in &self.older {
            hash.update([0]);
            hash.update(file.as_bytes());
            hash.update(digest);
        }
        let mut stamp = String::with_capacity(64);
        for b in hash.finalize() {
            write!(&mut stamp, "{b:02x}").expect("String");
        }
        Ok(OlderArt {
            files: self.older.keys().cloned().collect(),
            stamp,
        })
    }
}
