//! Delete current images only by default. Previous variants require a separate reviewed list.
mod older;
use crate::{Error, Library, Result, backup};
pub use older::OlderArt;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Debug, Default)]
pub struct RemovedMedia {
    pub removed: usize,
    pub failed: usize,
}

fn delete_record(db: &Connection, game: i64) -> Result<String> {
    db.query_row(
        "DELETE FROM games WHERE id=?1 AND NOT EXISTS
         (SELECT 1 FROM sessions WHERE game_id=?1 AND state=0) RETURNING folder_path",
        [game],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(Error::Invalid("Игра запущена или уже удалена"))
}

fn media_root(db: &Connection) -> Result<PathBuf> {
    db.path()
        .and_then(|path| Path::new(path).parent())
        .filter(|root| root.is_absolute())
        .map(Path::to_owned)
        .ok_or(Error::Invalid("Недоступная папка библиотеки"))
}

impl Library {
    /// Drop only database records. Foreign keys remove sessions and memberships.
    pub fn remove_entry(&mut self, game: i64) -> Result<String> {
        delete_record(&self.0, game)
    }

    /// The caller holds the exclusive profile guard through this operation.
    /// No filesystem change is allowed until deletion is durably committed.
    pub fn remove_entry_with_media(
        &mut self,
        game: i64,
        expected_folder: &str,
    ) -> Result<RemovedMedia> {
        self.remove_selected_media(game, expected_folder, None)
    }

    fn remove_selected_media(
        &mut self,
        game: i64,
        expected_folder: &str,
        older_stamp: Option<&str>,
    ) -> Result<RemovedMedia> {
        let root = media_root(&self.0)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let plan = MediaPlan::read(&tx, game, &root, older_stamp.is_some())?;
        if let Some(stamp) = older_stamp
            && (plan.older.is_empty() || plan.review(&tx, game, expected_folder)?.stamp != stamp)
        {
            return Err(older::CHANGED);
        }
        if delete_record(&tx, game)? != expected_folder {
            return Err(Error::Invalid(
                "Папка игры изменилась. Откройте меню заново.",
            ));
        }
        tx.commit()?;
        Ok(plan.apply(&root))
    }
}

fn key(path: &Path) -> PathBuf {
    // Normalize aliases only for comparison. Never resolve a DB-supplied path
    // on disk: a legacy screenshot can point to an offline drive or share.
    let normalized = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let mut result = PathBuf::new();
    for piece in Path::new(normalized.strip_prefix("//?/").unwrap_or(&normalized)).components() {
        match piece {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                result.pop();
            }
            _ => result.push(piece),
        }
    }
    result
}

fn owned(relative: &str, game: i64, kind: &str) -> bool {
    if game < 1 || !backup::valid_name(relative) {
        return false;
    }
    let Some((folder, rest)) = relative.split_once('/') else {
        return false;
    };
    if folder != kind {
        return false;
    }
    let Some((stem, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp"
    ) {
        return false;
    }
    if kind == "Screenshots" {
        return stem
            .strip_prefix(&format!("{game}/"))
            .is_some_and(|s| !s.is_empty() && !s.contains('/'));
    }
    let id = game.to_string();
    stem == id
        || stem == format!("{id}_custom")
        || ["custom", "vndb"].iter().any(|source| {
            stem.strip_prefix(&format!("{id}_{source}_"))
                .is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
                })
        })
}

#[derive(Default)]
struct MediaPlan {
    candidates: HashMap<PathBuf, String>,
    older: BTreeMap<String, [u8; 32]>,
    invalid: usize,
}

impl MediaPlan {
    fn read(db: &Connection, game: i64, root: &Path, include_older: bool) -> Result<Self> {
        let mut plan = Self::default();
        let mut shared = HashSet::new();
        let mut referenced = HashSet::new();
        let mut folders = HashSet::new();
        let mut query = db.prepare(
            "SELECT id, 'Covers', cover_path FROM games WHERE cover_path IS NOT NULL
             UNION ALL SELECT id, 'Banners', banner_path FROM games WHERE banner_path IS NOT NULL
             UNION ALL SELECT game_id, 'Screenshots', file_path FROM screenshots
             UNION ALL SELECT id, 'Game', folder_path FROM games",
        )?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let owner: i64 = row.get(0)?;
            let kind: String = row.get(1)?;
            let reference: String = row.get(2)?;
            if kind == "Game" {
                folders.insert(key(Path::new(&reference)));
                continue;
            }
            if include_older {
                let location = reference
                    .strip_prefix('@')
                    .map(|s| root.join(s.replace('\\', "/")))
                    .unwrap_or_else(|| PathBuf::from(&reference));
                referenced.insert(key(&location));
            }
            let Some(storage) = reference.strip_prefix('@') else {
                if owner != game {
                    shared.insert(key(Path::new(&reference)));
                }
                continue;
            };
            let relative = storage.replace('\\', "/");
            let path = key(&root.join(&relative));
            if owner != game {
                shared.insert(path);
            } else if owned(&relative, game, &kind) {
                plan.candidates.insert(path, relative);
            } else {
                plan.invalid += 1;
            }
        }
        plan.candidates.retain(|file, _| {
            !shared.contains(file) && !file.ancestors().any(|parent| folders.contains(parent))
        });
        if include_older {
            plan.find_older(root, game, &referenced, &folders)?;
        }
        Ok(plan)
    }

    fn apply(self, root: &Path) -> RemovedMedia {
        let mut report = RemovedMedia {
            removed: 0,
            failed: self.invalid,
        };
        let current = self.candidates.into_values().map(|name| (name, None));
        let older = self
            .older
            .into_iter()
            .map(|(name, digest)| (name, Some(digest)));
        for (relative, expected) in current.chain(older) {
            match remove_image(root, &relative, expected) {
                Ok(()) => report.removed += 1,
                Err(err) if err.kind() == io::ErrorKind::NotFound => (),
                Err(_) => report.failed += 1,
            }
        }
        report
    }
}

fn remove_image(root: &Path, relative: &str, expected: Option<[u8; 32]>) -> io::Result<()> {
    let refused = || io::Error::from(io::ErrorKind::InvalidData);
    let mut path = root.to_owned();
    if backup::linked(root)? {
        return Err(refused());
    }
    for component in relative.split('/') {
        path.push(component);
        if backup::linked(&path)? {
            return Err(refused());
        }
    }
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file()
        || backup::is_link(&meta)
        || !path.canonicalize()?.starts_with(root.canonicalize()?)
    {
        return Err(refused());
    }
    let mut header = [0; 16];
    fs::File::open(&path)?.read_exact(&mut header)?;
    if !matches!(
        image::guess_format(&header),
        Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP)
    ) {
        return Err(refused());
    }
    if let Some(hash) = expected {
        let (bytes, _) = crate::artwork::read_image(&path, false).map_err(|_| refused())?;
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != hash {
            return Err(refused());
        }
    }
    fs::remove_file(path)
}
