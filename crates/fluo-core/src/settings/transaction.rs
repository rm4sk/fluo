//! Coordinate settings.json with a SQLite transaction. Only the transaction id
//! lives in app_meta. The local recovery record contains hashes, never preferences.
use super::replace;
use crate::{Error, Library, Result};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const PENDING: &str = "settings.pending.json";
const KEY: &str = "fluo.rust.settings.commit";
const UNCERTAIN: &str = "Не удалось согласовать настройки с библиотекой. Проверьте settings.json и settings.json.bak. Исходные файлы сохранены.";

const TOKEN: &str = "vndb_token.dat";
const ROLLBACK: &str = "vndb_token.rollback.dat";
const TOKEN_ERROR: &str = "Не удалось восстановить файл доступа VNDB. Проверьте папку данных Fluo.";
pub(crate) const TOKEN_LIMIT: u64 = 64 * 1024;

#[derive(Clone, Copy)]
pub(crate) enum TokenUpdate<'a> {
    Keep,
    Store(&'a [u8]),
    Remove,
}

// Only digests of the protected bytes go in the journal. Both filenames
// are fixed locally, never supplied by a recovered JSON document.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct TokenChange {
    before: Option<[u8; 32]>,
    after: Option<[u8; 32]>,
}

fn read_protected(path: &Path) -> Result<Option<Vec<u8>>> {
    use std::io::{ErrorKind, Read};

    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
        Ok(meta) if !meta.is_file() || crate::backup::is_link(&meta) => {
            return Err(Error::Invalid(TOKEN_ERROR));
        }
        Ok(_) => {}
    }
    let mut blob = Vec::new();
    fs::File::open(path)?
        .take(TOKEN_LIMIT + 1)
        .read_to_end(&mut blob)?;
    if blob.len() as u64 > TOKEN_LIMIT {
        return Err(Error::Invalid(TOKEN_ERROR));
    }
    Ok(Some(blob))
}

pub(crate) fn read_vndb_token(root: &Path) -> Result<Option<Vec<u8>>> {
    let _guard = super::SETTINGS_IO
        .lock()
        .map_err(|_| Error::Invalid(TOKEN_ERROR))?;
    recover(root)?;
    read_protected(&root.join(TOKEN))
}

impl TokenChange {
    fn prepare(root: &Path, update: TokenUpdate<'_>) -> Result<Option<Self>> {
        let after = match update {
            TokenUpdate::Keep => return Ok(None),
            TokenUpdate::Store(bytes) => Some(digest(bytes)),
            TokenUpdate::Remove => None,
        };
        let path = root.join(TOKEN);
        let before = read_protected(&path)?.as_deref().map(digest);
        if read_protected(&root.join(ROLLBACK))?.is_some() {
            return Err(Error::Invalid(TOKEN_ERROR));
        }
        if before == after {
            return Ok(None);
        }
        // Windows may allow renaming a read-only file but deny cleanup after commit.
        if before.is_some() && fs::symlink_metadata(path)?.permissions().readonly() {
            return Err(Error::Invalid(TOKEN_ERROR));
        }
        Ok(Some(Self { before, after }))
    }

    fn apply(self, root: &Path, update: TokenUpdate<'_>) -> Result<()> {
        if self.before.is_some() {
            fs::rename(root.join(TOKEN), root.join(ROLLBACK))?;
        }
        if let TokenUpdate::Store(bytes) = update {
            replace(root, TOKEN, bytes)?;
        }
        Ok(())
    }

    fn resolve(self, root: &Path, committed: bool) -> Result<()> {
        let path = root.join(TOKEN);
        let rollback = root.join(ROLLBACK);
        let current = read_protected(&path)?.as_deref().map(digest);
        let saved = read_protected(&rollback)?.as_deref().map(digest);
        if committed {
            if current != self.after || (saved.is_some() && saved != self.before) {
                return Err(Error::Invalid(TOKEN_ERROR));
            }
            if saved.is_some() {
                fs::remove_file(rollback)?;
            }
        } else if current == self.before {
            // The token was never moved, or a previous recovery restored it.
            if saved.is_some() {
                return Err(Error::Invalid(TOKEN_ERROR));
            }
        } else if (current.is_some() && current != self.after) || saved != self.before {
            return Err(Error::Invalid(TOKEN_ERROR));
        } else if saved.is_some() {
            // Includes interruption between moving the old file and storing the new one.
            fs::rename(rollback, path)?;
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct Change {
    id: String,
    before: Option<[u8; 32]>,
    after: [u8; 32],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<TokenChange>,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn stage(
    root: &Path,
    tx: &Transaction<'_>,
    previous: Option<&[u8]>,
    next: &[u8],
    token: Option<TokenChange>,
) -> Result<()> {
    let id: String = tx.query_row("SELECT hex(randomblob(16))", [], |row| row.get(0))?;
    tx.execute(
        "INSERT OR REPLACE INTO app_meta(key,value) VALUES(?1,?2)",
        [KEY, &id],
    )?;
    if let Some(bytes) = previous {
        replace(root, "settings.json.bak", bytes)?;
    }
    let change = Change {
        id,
        before: previous.map(digest),
        after: digest(next),
        token,
    };
    replace(root, PENDING, &serde_json::to_vec(&change)?)
}

pub(super) fn write(
    root: &Path,
    tx: Transaction<'_>,
    previous: Option<&[u8]>,
    next: &[u8],
    update: TokenUpdate<'_>,
) -> Result<()> {
    let token = TokenChange::prepare(root, update)?;
    stage(root, &tx, previous, next, token)?;
    let result = token
        .map_or(Ok(()), |change| change.apply(root, update))
        .and_then(|()| replace(root, "settings.json", next));
    if let Err(error) = result {
        drop(tx);
        recover(root)?;
        return Err(error);
    }
    if let Err(error) = tx.commit() {
        recover(root)?;
        return Err(error.into());
    }
    // A busy recovery file can be retired on the next read. The commit has
    // succeeded, so reporting a failure now could trigger a second operation.
    if token.is_none_or(|change| change.resolve(root, true).is_ok()) {
        let _ = fs::remove_file(root.join(PENDING));
    }
    Ok(())
}

pub(super) fn recover(root: &Path) -> Result<()> {
    let pending = root.join(PENDING);
    if !pending.try_exists()? {
        return Ok(());
    }
    let change: Change = serde_json::from_slice(&fs::read(&pending)?)?;
    let db = Library::inspect(root)?;
    let committed =
        db.0.prepare("SELECT 1 FROM app_meta WHERE key=?1 AND value=?2")?
            .exists([KEY, &change.id])?;
    let path = root.join("settings.json");
    let current = if path.try_exists()? {
        Some(digest(&fs::read(&path)?))
    } else {
        None
    };
    enum Recovery {
        Keep,
        Restore(Vec<u8>),
        Remove,
    }
    let mut restore = Recovery::Keep;
    if committed {
        if current.as_ref() != Some(&change.after) {
            return Err(Error::Invalid(UNCERTAIN));
        }
    } else if current != change.before {
        if current.as_ref() != Some(&change.after) {
            return Err(Error::Invalid(UNCERTAIN));
        }
        match change.before {
            Some(original) => {
                let saved = fs::read(root.join("settings.json.bak"))?;
                if digest(&saved) != original {
                    return Err(Error::Invalid(UNCERTAIN));
                }
                restore = Recovery::Restore(saved);
            }
            None => restore = Recovery::Remove,
        }
    }
    if let Some(token) = change.token {
        token.resolve(root, committed)?;
    }
    match restore {
        Recovery::Restore(bytes) => replace(root, "settings.json", &bytes)?,
        Recovery::Remove => fs::remove_file(path)?,
        Recovery::Keep => {}
    }
    fs::remove_file(pending)?;
    Ok(())
}

#[cfg(test)]
mod tests;
