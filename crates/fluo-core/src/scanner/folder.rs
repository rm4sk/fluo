//! Manual folder selection is independent of scan roots and move heuristics.
use super::{Candidate, detect_executables, executable_path, fingerprint, key};
use crate::{Error, Library, Result, launch::local_directory, titles::clean_folder_name};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use std::path::{Path, PathBuf};

const CHANGED: &str = "Данные игры изменились. Выберите папку заново.";
const BUSY: &str = "Завершите игру перед сменой папки.";
const DUPLICATE: &str = "Эта папка уже принадлежит другой игре в библиотеке.";
const INVALID: &str = "Выберите исполняемый файл из списка.";
const UNAVAILABLE: &str = "Папка игры недоступна. Проверьте путь и подключение диска.";

/// Kept by the native chooser. A webview can only return a candidate index.
#[derive(Debug, Serialize)]
pub struct FolderPlan {
    game: Option<i64>,
    title: String,
    folder: PathBuf,
    previous: Option<String>,
    previous_exe: Option<String>,
    engine: &'static str,
    pub candidates: Vec<Candidate>,
    pub suggested: Option<usize>,
}

fn check_target(db: &Connection, folder: &Path, game: Option<i64>) -> Result<()> {
    local_directory(folder).map_err(|_| Error::Invalid(UNAVAILABLE))?;
    if folder.file_name().and_then(|f| f.to_str()).is_none() || folder.to_str().is_none() {
        return Err(Error::Invalid("Выберите папку игры внутри диска."));
    }
    let used: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM games WHERE folder_key=?1 AND id IS NOT ?2)",
        params![key(folder), game],
        |row| row.get(0),
    )?;
    if used {
        return Err(Error::Invalid(DUPLICATE));
    }
    if let Some(id) = game {
        let playing: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE game_id=?1 AND state=0)",
            [id],
            |row| row.get(0),
        )?;
        if playing {
            return Err(Error::Invalid(BUSY));
        }
    }
    Ok(())
}

impl Library {
    /// Discover launch alternatives for the current entry without moving it or
    /// saving a new executable. The client can assert, but never supply, the root.
    pub fn detect_launch_files(
        &self,
        game: i64,
        expected_folder: &str,
        options: &super::ScanOptions,
        cancelled: impl FnMut() -> bool,
    ) -> Result<super::Detection> {
        let current = self.launch_options(game)?;
        if current.folder != expected_folder {
            return Err(Error::Invalid(
                "Игра запущена или её папка изменилась. Откройте настройки заново.",
            ));
        }
        let root = Path::new(&current.folder);
        check_target(&self.0, root, Some(game))?;
        detect_executables(root, options.depth, &options.excluded, cancelled).map_err(|error| {
            if error.kind() == std::io::ErrorKind::Interrupted {
                Error::Io(error)
            } else {
                Error::Invalid(
                    "Не удалось проверить папку игры. Проверьте доступ и исключения поиска.",
                )
            }
        })
    }

    pub fn preview_folder(
        &self,
        game: Option<i64>,
        folder: &Path,
        depth: u8,
        cancelled: impl FnMut() -> bool,
    ) -> Result<FolderPlan> {
        check_target(&self.0, folder, game)?;
        let (title, previous, previous_exe) = if let Some(id) = game {
            let options = self.launch_options(id)?;
            (
                self.shortcut_title(id)?,
                Some(options.folder),
                Some(options.exe),
            )
        } else {
            let name = folder
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or(Error::Invalid(UNAVAILABLE))?;
            (clean_folder_name(name), None, None)
        };
        let mut found = detect_executables(folder, depth, &[], cancelled)?;
        let mut suggested = found.confident.then_some(0);
        // Keep a known launch file even if it is deeper than the current scan depth.
        if let (Some(old), Some(exe)) = (&previous, &previous_exe) {
            let path = Path::new(exe);
            let relative = if path.is_absolute() {
                path.strip_prefix(old).ok()
            } else {
                Some(path)
            };
            if let Some(name) = relative.and_then(Path::to_str)
                && let Ok(file) = executable_path(folder, name)
            {
                let name = name.replace('/', "\\");
                let previous_name = name.to_lowercase();
                if let Some(index) = found
                    .candidates
                    .iter()
                    .position(|c| c.relative.to_lowercase() == previous_name)
                {
                    let chosen = found.candidates.remove(index);
                    found.candidates.insert(0, chosen);
                } else {
                    found.candidates.insert(
                        0,
                        Candidate {
                            relative: name,
                            size: file.metadata()?.len(),
                            score: 0,
                            reasons: vec![],
                        },
                    );
                }
                suggested = Some(0);
            }
        }
        Ok(FolderPlan {
            game,
            title,
            folder: folder.into(),
            previous,
            previous_exe,
            engine: found.engine,
            candidates: found.candidates,
            suggested,
        })
    }

    /// Only the library record changes. Never rename, copy or remove a game file.
    pub fn apply_folder(&mut self, plan: &FolderPlan, index: Option<usize>) -> Result<i64> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_target(&tx, &plan.folder, plan.game)?;
        let folder = plan.folder.to_str().ok_or(Error::Invalid(UNAVAILABLE))?;
        let (exe, bytes) = match index {
            None if plan.candidates.is_empty() => (None, 0),
            Some(i) => {
                let candidate = plan.candidates.get(i).ok_or(Error::Invalid(INVALID))?;
                let file = executable_path(&plan.folder, &candidate.relative)
                    .map_err(|_| Error::Invalid(CHANGED))?;
                if file.metadata()?.len() != candidate.size {
                    return Err(Error::Invalid(CHANGED));
                }
                (Some(candidate.relative.as_str()), candidate.size)
            }
            None => return Err(Error::Invalid(INVALID)),
        };
        let hash = fingerprint(&plan.folder, exe, bytes);
        let size = i64::try_from(bytes).map_err(|_| Error::Invalid(INVALID))?;
        let folder_key = key(&plan.folder);
        let id = if let Some(id) = plan.game {
            let count = tx.execute(
                "UPDATE games SET folder_path=?1,folder_key=?2,exe_path=?3,engine=?4,
                 exe_size=?5,fingerprint=?6,is_missing=0
                 WHERE id=?7 AND folder_path=?8 AND COALESCE(exe_path,'')=?9",
                params![
                    folder,
                    folder_key,
                    exe,
                    plan.engine,
                    size,
                    hash,
                    id,
                    plan.previous,
                    plan.previous_exe
                ],
            )?;
            if count != 1 {
                return Err(Error::Invalid(CHANGED));
            }
            id
        } else {
            tx.execute(
                "INSERT INTO games(folder_path,folder_key,exe_path,engine,exe_size,fingerprint,title,date_added_utc,custom_genres)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),'[]')",
                params![folder, folder_key, exe, plan.engine, size, hash, plan.title],
            )?;
            tx.last_insert_rowid()
        };
        tx.commit()?;
        Ok(id)
    }
}
