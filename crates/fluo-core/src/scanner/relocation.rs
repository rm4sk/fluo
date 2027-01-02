//! Lexical Windows paths only. The previous drive may be disconnected.
use crate::{Error, Result, backup::valid_component};

#[derive(Debug, Clone)]
pub struct PathChange {
    source: Vec<String>,
    destination: String,
}

fn path(raw: &str) -> Option<String> {
    let value = raw.replace('/', "\\");
    if !value.as_bytes().first()?.is_ascii_alphabetic() || !value.get(1..)?.starts_with(":\\") {
        return None;
    }
    let base = value.trim_end_matches('\\');
    if base.len() > 2 && !base[3..].split('\\').all(valid_component) {
        return None;
    }
    Some(base.to_owned())
}

impl PathChange {
    pub fn new(old: &str, new: &str) -> Result<Self> {
        let invalid = || Error::Invalid("Укажите полные пути на локальных дисках.");
        let from = path(old).ok_or_else(invalid)?;
        let destination = path(new).ok_or_else(invalid)?;
        if from.to_lowercase() == destination.to_lowercase() {
            return Err(Error::Invalid("Прежний и новый путь совпадают."));
        }
        Ok(Self {
            source: from.split('\\').map(str::to_lowercase).collect(),
            destination,
        })
    }

    /// Relative launch paths and unrelated folders must remain untouched.
    pub fn replace(&self, raw: &str) -> Option<String> {
        let full = path(raw)?;
        let mut parts = full.split('\\');
        for expected in &self.source {
            if parts.next()?.to_lowercase() != *expected {
                return None;
            }
        }
        let mut result = self.destination.clone();
        for part in parts {
            result.push('\\');
            result.push_str(part);
        }
        if result.len() == 2 {
            result.push('\\');
        }
        Some(result)
    }
}

use super::key;
use crate::{Library, Settings};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const STALE: &str = "Пути изменились. Проверьте перенос заново.";
const COLLISION: &str = "Новая папка уже занята другой игрой. Выберите другой путь.";

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Mapping {
    from: String,
    to: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Entry {
    id: i64,
    title: String,
    folder: Mapping,
    missing: bool,
    #[serde(skip)]
    previous_key: String,
    #[serde(skip)]
    exe: Option<String>,
    #[serde(skip)]
    work: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Relocation {
    source: String,
    destination: String,
    games: Vec<Entry>,
    roots: Vec<Mapping>,
    missing: usize,
    #[serde(skip)]
    include_roots: bool,
    #[serde(skip)]
    previous_roots: Vec<PathBuf>,
    #[serde(skip)]
    next_roots: Vec<PathBuf>,
}

fn plan(
    conn: &Connection,
    settings: &Settings,
    old: &str,
    new: &str,
    include_roots: bool,
) -> Result<Relocation> {
    let change = PathChange::new(old, new)?;
    if conn
        .prepare("SELECT 1 FROM sessions WHERE state=0 LIMIT 1")?
        .exists([])?
    {
        return Err(Error::Invalid(
            "Закройте запущенные игры перед переносом библиотеки.",
        ));
    }
    let mut existing = HashSet::new();
    let mut destinations = HashSet::new();
    let mut games = Vec::new();
    let mut query = conn.prepare(
        "SELECT id,title,folder_path,folder_key,exe_path,working_dir FROM games ORDER BY id",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let from: String = row.get(2)?;
        let previous_key: String = row.get(3)?;
        existing.insert(previous_key.to_lowercase());
        existing.insert(
            from.replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase(),
        );
        let Some(to) = change.replace(&from) else {
            continue;
        };
        if !destinations.insert(key(Path::new(&to))) {
            return Err(Error::Invalid(COLLISION));
        }
        games.push(Entry {
            id: row.get(0)?,
            title: row.get(1)?,
            missing: !Path::new(&to).is_dir(),
            folder: Mapping { from, to },
            previous_key,
            exe: row.get(4)?,
            work: row.get(5)?,
        });
    }
    if !existing.is_disjoint(&destinations) {
        return Err(Error::Invalid(COLLISION));
    }
    let missing = games.iter().filter(|g| g.missing).count();
    let mut roots = Vec::new();
    let previous_roots = if include_roots {
        settings.scan_options().roots
    } else {
        Vec::new()
    };
    let mut next_roots = Vec::new();
    let mut seen = HashSet::new();
    for dir in &previous_roots {
        let next = if let Some((from, to)) =
            dir.to_str().and_then(|s| change.replace(s).map(|p| (s, p)))
        {
            let path = PathBuf::from(&to);
            roots.push(Mapping {
                from: from.to_owned(),
                to,
            });
            path
        } else {
            dir.clone()
        };
        if seen.insert(key(&next)) {
            next_roots.push(next);
        }
    }
    if games.is_empty() && roots.is_empty() {
        return Err(Error::Invalid("Нет совпадающих папок игр или поиска."));
    }
    Ok(Relocation {
        source: old.to_owned(),
        destination: new.to_owned(),
        games,
        roots,
        missing,
        include_roots,
        previous_roots,
        next_roots,
    })
}

impl Library {
    pub fn preview_relocation(
        &self,
        root: &Path,
        old: &str,
        new: &str,
        include_roots: bool,
    ) -> Result<Relocation> {
        plan(&self.0, &Settings::load(root)?, old, new, include_roots)
    }

    /// The caller can only confirm a previously presented native plan. Rebuild
    /// it under a write transaction and commit any root updates with the rows.
    pub fn apply_relocation(
        &mut self,
        root: &Path,
        expected: &Relocation,
        allow_missing: bool,
    ) -> Result<()> {
        if expected.missing > 0 && !allow_missing {
            return Err(Error::Invalid("Подтвердите перенос в недоступные папки."));
        }
        let mut settings = Settings::load(root)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if plan(
            &tx,
            &settings,
            &expected.source,
            &expected.destination,
            expected.include_roots,
        )? != *expected
        {
            return Err(Error::Invalid(STALE));
        }
        let change = PathChange::new(&expected.source, &expected.destination)?;
        let adjusted = |s: &Option<String>| {
            s.as_deref()
                .and_then(|s| change.replace(s))
                .or_else(|| s.clone())
        };
        for game in &expected.games {
            let target = &game.folder.to;
            let n=tx.execute("UPDATE games SET folder_path=?2,folder_key=?3,exe_path=?4,working_dir=?5,is_missing=?6 WHERE id=?1",
                params![game.id,target,key(Path::new(target)),adjusted(&game.exe),adjusted(&game.work),game.missing])?;
            if n != 1 {
                return Err(Error::Invalid(STALE));
            }
        }
        if expected.roots.is_empty() {
            tx.commit()?;
        } else {
            settings.0["ScanRoots"] = serde_json::to_value(&expected.next_roots)?;
            settings.commit_with(root, tx)?;
        }
        Ok(())
    }
}
