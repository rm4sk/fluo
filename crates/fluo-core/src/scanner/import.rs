//! Separate discovery from confirmed writes. The webview picks indices in a native plan.
use super::{
    Candidate, ReleaseQuery, SteamSummary, detect_executables, find_game_folders, fingerprint, key,
    steam,
};
use crate::{Error, Library, Result, Settings, titles::clean_folder_name};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

const STALE: &str = "Список устарел. Повторите поиск игр.";
const INVALID: &str = "Проверьте выбранные игры и файлы запуска.";

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
    pub depth: u8,
}

pub(crate) fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        path.is_absolute()
            && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    path.is_absolute()
}

fn distinct(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut keys = HashSet::new();
    paths.into_iter().filter(|p| keys.insert(key(p))).collect()
}

impl Settings {
    pub fn scan_options(&self) -> ScanOptions {
        let get = |field: &str| {
            distinct(
                self.0[field]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from),
            )
        };
        ScanOptions {
            roots: get("ScanRoots"),
            excluded: get("ExcludedPaths"),
            depth: self.0["ScanDepth"].as_i64().unwrap_or(3).clamp(1, 8) as u8,
        }
    }

    pub fn set_scan_options(&mut self, options: &ScanOptions) -> Result<()> {
        if options
            .roots
            .iter()
            .chain(&options.excluded)
            .any(|p| p.to_str().is_none())
        {
            return Err(Error::Invalid("Недопустимый путь к папке"));
        }
        self.0["ScanRoots"] = json!(distinct(options.roots.clone()));
        self.0["ExcludedPaths"] = json!(distinct(options.excluded.clone()));
        self.0["ScanDepth"] = json!(options.depth.clamp(1, 8));
        Ok(())
    }
}

/// Validate relative paths again at launch. Never allow absolute paths, alternate
/// file streams, parent components, or junctions inside a game directory.
pub fn executable_path(folder: &Path, relative: &str) -> Result<PathBuf> {
    let invalid = Error::Invalid("Проверьте путь к исполняемому файлу");
    if !local(folder)
        || !relative.to_ascii_lowercase().ends_with(".exe")
        || relative.contains([':', '\0'])
        || crate::backup::linked(folder)?
    {
        return Err(invalid);
    }
    let mut file = folder.to_owned();
    for piece in relative.split(['\\', '/']) {
        if piece.is_empty() || piece.ends_with(['.', ' ']) {
            return Err(invalid);
        }
        file.push(piece);
        if crate::backup::linked(&file)? {
            return Err(invalid);
        }
    }
    if !file.is_file() {
        return Err(invalid);
    }
    Ok(file)
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Add,
    Move,
    Missing,
    Returned,
}

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub action: Change,
    pub title: String,
    pub folder: PathBuf,
    pub previous: Option<PathBuf>,
    pub steam_id: Option<i32>,
    pub engine: &'static str,
    pub candidates: Vec<Candidate>,
    pub suggested: Option<usize>,
    #[serde(skip)]
    id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ScanPlan {
    pub rows: Vec<Proposal>,
    pub unreadable: Vec<PathBuf>,
    pub checked: usize,
    pub known: usize,
    pub steam: SteamSummary,
}

#[derive(Debug, Deserialize)]
pub struct Selection {
    pub row: usize,
    pub exe: Option<usize>,
}

struct Existing {
    id: i64,
    title: String,
    folder: PathBuf,
    exe: Option<String>,
    fingerprint: Option<String>,
    missing: bool,
    hidden: bool,
}

// Stored launcher paths may use either Windows separator. Match the same
// Unicode casing rules as folder keys, while keeping relative paths relative.
fn launcher_key(relative: &str) -> String {
    relative.replace('/', "\\").to_lowercase()
}

#[derive(Default)]
struct MissingGames<'a> {
    // Preserve scan_records' original id order for unmatched rows.
    remaining: BTreeMap<i64, &'a Existing>,
    signatures: HashMap<&'a str, Vec<i64>>,
    launchers: HashMap<String, HashMap<String, Vec<i64>>>,
}

impl<'a> MissingGames<'a> {
    fn insert(&mut self, game: &'a Existing) {
        self.remaining.insert(game.id, game);
        if let Some(signature) = game.fingerprint.as_deref() {
            self.signatures.entry(signature).or_default().push(game.id);
        }
        if let (Some(name), Some(exe)) = (game.folder.file_name(), &game.exe) {
            self.launchers
                .entry(name.to_string_lossy().to_lowercase())
                .or_default()
                .entry(launcher_key(exe))
                .or_default()
                .push(game.id);
        }
    }

    fn take_unique(
        &mut self,
        signature: &str,
        name: &str,
        candidates: &[Candidate],
    ) -> Option<&'a Existing> {
        let folder = self.launchers.get(&name.to_lowercase());
        let by_launcher = candidates
            .iter()
            .filter_map(|file| folder?.get(&launcher_key(&file.relative)))
            .flatten();
        let mut matches = self
            .signatures
            .get(signature)
            .into_iter()
            .flatten()
            .chain(by_launcher)
            .filter(|id| self.remaining.contains_key(*id));
        let &first = matches.next()?;
        // A game can match both ways. A second distinct id is ambiguous,
        // so leave both entries available for the next discovered folder.
        if matches.any(|&id| id != first) {
            return None;
        }
        self.remaining.remove(&first)
    }
}

impl Existing {
    fn marker(&self, action: Change) -> Proposal {
        Proposal {
            action,
            title: self.title.clone(),
            folder: self.folder.clone(),
            previous: None,
            engine: "",
            steam_id: None,
            candidates: vec![],
            suggested: None,
            id: Some(self.id),
        }
    }
}

fn present(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(meta) => Ok(meta.is_dir()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

pub(super) fn check_cancel(cancel: &mut impl FnMut() -> bool) -> Result<()> {
    if cancel() {
        return Err(io::Error::from(io::ErrorKind::Interrupted).into());
    }
    Ok(())
}

impl Library {
    fn scan_records(&self) -> Result<Vec<Existing>> {
        let mut stmt = self.0.prepare(
            "SELECT id,title,folder_path,exe_path,fingerprint,is_missing,hidden FROM games ORDER BY id",
        )?;
        Ok(stmt
            .query_map([], |row| {
                Ok(Existing {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    folder: PathBuf::from(row.get::<_, String>(2)?),
                    exe: row.get(3)?,
                    fingerprint: row.get(4)?,
                    missing: row.get(5)?,
                    hidden: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Build a read-only proposal. Skipped and inaccessible paths never count as deletions.
    pub fn preview_scan(
        &self,
        options: &ScanOptions,
        cancel: impl FnMut() -> bool,
    ) -> Result<ScanPlan> {
        self.preview_scan_with(options, &Settings::default(), None, cancel)
    }

    pub fn preview_scan_with(
        &self,
        options: &ScanOptions,
        settings: &Settings,
        query: Option<&mut ReleaseQuery<'_>>,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<ScanPlan> {
        if options.roots.is_empty() || options.roots.iter().any(|p| !local(p)) {
            return Err(Error::Invalid("Выберите локальную папку с играми"));
        }
        let depth = options.depth.clamp(1, 8);
        let steam = steam::discover(options, settings, query, &mut cancel)?;
        let mut discovery = find_game_folders(&steam.roots, &steam.excluded, depth, &mut cancel)?;
        discovery.folders.extend(steam.accepted.keys().cloned());
        let mut plan = ScanPlan {
            rows: vec![],
            unreadable: discovery.unreadable,
            checked: discovery.folders.len(),
            known: 0,
            steam: steam.summary,
        };
        let existing = self.scan_records()?;
        let known: HashSet<_> = existing.iter().map(|g| key(&g.folder)).collect();
        let launchers: HashSet<_> = existing
            .iter()
            .filter_map(|g| g.exe.as_ref().map(|e| key(&g.folder.join(e))))
            .collect();
        let excluded: HashSet<_> = options.excluded.iter().map(|p| key(p)).collect();
        let kept = settings.kept_steam_games();
        let show_hidden = settings.0["ShowHiddenGames"] == true;
        let mut missing = MissingGames::default();
        for game in &existing {
            check_cancel(&mut cancel)?;
            if !local(&game.folder) || game.folder.ancestors().any(|p| excluded.contains(&key(p))) {
                continue;
            }
            if (!game.hidden || show_hidden)
                && !kept.contains(&game.id)
                && steam.review_paths.contains(&key(&game.folder))
            {
                plan.steam.review.push(steam::SteamReview {
                    game: game.id,
                    title: game.title.clone(),
                    folder: game.folder.clone(),
                });
            }
            match present(&game.folder) {
                Ok(false) => missing.insert(game),
                Ok(true) if game.missing => plan.rows.push(game.marker(Change::Returned)),
                Err(_) => plan.unreadable.push(game.folder.clone()),
                _ => {}
            }
        }
        for folder in discovery.folders {
            check_cancel(&mut cancel)?;
            if known.contains(&key(&folder)) {
                plan.known += 1;
                continue;
            }
            let result = match detect_executables(&folder, depth, &options.excluded, &mut cancel) {
                Ok(detection) => detection,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => return Err(err.into()),
                Err(_) => {
                    plan.unreadable.push(folder);
                    continue;
                }
            };
            let Some(best) = result.candidates.first() else {
                continue;
            };
            if launchers.contains(&key(&folder.join(&best.relative))) {
                plan.known += 1;
                continue;
            }
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            let signature = fingerprint(&folder, Some(&best.relative), best.size);
            let moved = missing.take_unique(&signature, &name, &result.candidates);
            let suggested = moved
                .and_then(|g| g.exe.as_ref())
                .and_then(|exe| {
                    let previous = launcher_key(exe);
                    result
                        .candidates
                        .iter()
                        .position(|c| launcher_key(&c.relative) == previous)
                })
                .or(result.confident.then_some(0));
            let steam_game = steam.accepted.get(&folder);
            plan.rows.push(Proposal {
                action: if moved.is_some() {
                    Change::Move
                } else {
                    Change::Add
                },
                title: moved.map_or_else(
                    || {
                        steam_game
                            .map_or_else(|| clean_folder_name(&name), |(_, title)| title.clone())
                    },
                    |g| g.title.clone(),
                ),
                steam_id: steam_game.map(|(id, _)| *id),
                previous: moved.map(|g| g.folder.clone()),
                id: moved.map(|g| g.id),
                folder,
                engine: result.engine,
                candidates: result.candidates,
                suggested,
            });
        }
        plan.rows.extend(
            missing
                .remaining
                .into_values()
                .filter(|g| !g.missing)
                .map(|g| g.marker(Change::Missing)),
        );
        check_cancel(&mut cancel)?;
        Ok(plan)
    }

    /// Apply only confirmed choices, all or none. Preserve session and collection keys on moves.
    pub fn apply_scan(&mut self, plan: &ScanPlan, choices: &[Selection]) -> Result<usize> {
        if choices.is_empty() {
            return Err(Error::Invalid(INVALID));
        }
        let mut seen = HashSet::new();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for choice in choices {
            if !seen.insert(choice.row) {
                return Err(Error::Invalid(INVALID));
            }
            let row = plan.rows.get(choice.row).ok_or(Error::Invalid(INVALID))?;
            let path = row.folder.to_str().ok_or(Error::Invalid(INVALID))?;
            let changed = match row.action {
                Change::Missing | Change::Returned => {
                    let missing = row.action == Change::Missing;
                    if choice.exe.is_some() || present(&row.folder)? == missing {
                        return Err(Error::Invalid(STALE));
                    }
                    tx.execute("UPDATE games SET is_missing=?1 WHERE id=?2 AND folder_path=?3 AND is_missing<>?1",
                        params![missing,row.id,path])?
                }
                Change::Add | Change::Move => {
                    let cand = choice
                        .exe
                        .and_then(|index| row.candidates.get(index))
                        .ok_or(Error::Invalid(INVALID))?;
                    let exe = &cand.relative;
                    let file = executable_path(&row.folder, exe)?;
                    if file.metadata()?.len() != cand.size {
                        return Err(Error::Invalid(STALE));
                    }
                    let fp = fingerprint(&row.folder, Some(exe), cand.size);
                    let folder_key = key(&row.folder);
                    let size = i64::try_from(cand.size).map_err(|_| Error::Invalid(INVALID))?;
                    if let Some(old) = &row.previous {
                        if present(old)? {
                            return Err(Error::Invalid(STALE));
                        }
                        tx.execute("UPDATE games SET folder_path=?1,folder_key=?2,exe_path=?3,engine=?4,exe_size=?5,fingerprint=?6,is_missing=0,steam_app_id=COALESCE(?9,steam_app_id)
                            WHERE id=?7 AND folder_path=?8",params![path,folder_key,exe,row.engine,size,fp,row.id,old.to_str(),row.steam_id])?
                    } else {
                        tx.execute("INSERT INTO games(folder_path,folder_key,exe_path,engine,exe_size,fingerprint,title,steam_app_id,date_added_utc,custom_genres)
                            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),'[]')",
                            params![path,folder_key,exe,row.engine,size,fp,row.title,row.steam_id])?
                    }
                }
            };
            if changed != 1 {
                return Err(Error::Invalid(STALE));
            }
        }
        tx.commit()?;
        Ok(seen.len())
    }
}
