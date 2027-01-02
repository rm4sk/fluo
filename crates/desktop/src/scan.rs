pub(crate) mod folder;
pub(crate) mod relocation;
use crate::{describe, profile::Preview};
use fluo_core::{
    Library, Settings,
    scanner::{Detection, FolderPlan, ScanOptions, ScanPlan, Selection},
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};
use tauri::State;

const LOST: &str = "Результаты поиска устарели. Запустите поиск ещё раз.";

struct Ticket {
    id: String,
    cancelled: AtomicBool,
}

struct Job<T> {
    ticket: Arc<Ticket>,
    plan: Option<T>,
}

#[derive(Default)]
pub struct Scanner {
    search: Pending<ScanPlan>,
    folder: Pending<FolderPlan>,
    launch: Pending<()>,
    relocation: Pending<fluo_core::scanner::Relocation>,
}

impl Scanner {
    pub fn invalidate(&self) -> Result<(), String> {
        self.search.invalidate()?;
        self.folder.invalidate()?;
        self.launch.invalidate()?;
        self.relocation.invalidate()
    }
}

struct Pending<T>(Mutex<Option<Job<T>>>);

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> Pending<T> {
    fn lock(&self) -> Result<MutexGuard<'_, Option<Job<T>>>, String> {
        self.0.lock().map_err(|_| LOST.into())
    }

    fn start(&self, id: &str) -> Result<Arc<Ticket>, String> {
        let ticket = Arc::new(Ticket {
            id: id.to_owned(),
            cancelled: AtomicBool::new(false),
        });
        let mut active = self.lock()?;
        if let Some(old) = active.replace(Job {
            ticket: Arc::clone(&ticket),
            plan: None,
        }) {
            old.ticket.cancelled.store(true, Ordering::Relaxed);
        }
        Ok(ticket)
    }

    fn stop(&self, id: &str) -> Result<(), String> {
        let mut active = self.lock()?;
        if let Some(job) = active.take_if(|job| job.ticket.id == id) {
            job.ticket.cancelled.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn invalidate(&self) -> Result<(), String> {
        if let Some(job) = self.lock()?.take() {
            job.ticket.cancelled.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

impl Pending<()> {
    fn detect(
        &self,
        owner: &Preview,
        ticket: &Arc<Ticket>,
        game: i64,
        folder: &str,
    ) -> Result<Option<Detection>, String> {
        let cancelled = || ticket.cancelled.load(Ordering::Relaxed);
        if cancelled() {
            return Ok(None);
        }
        let result = (|| {
            let _guard = owner.read()?;
            let options = Settings::load(&owner.root)
                .map_err(describe)?
                .scan_options();
            Library::inspect(&owner.root)
                .and_then(|db| db.detect_launch_files(game, folder, &options, cancelled))
                .map_err(describe)
        })();
        // A later search, profile restore or launch edit owns the UI now.
        if self
            .lock()?
            .take_if(|job| Arc::ptr_eq(&job.ticket, ticket))
            .is_none()
        {
            return Ok(None);
        }
        result.map(Some)
    }
}

#[tauri::command]
pub async fn detect_launch_files(
    state: State<'_, Arc<Preview>>,
    id: String,
    game: i64,
    folder: String,
) -> Result<Option<Detection>, String> {
    let owner = Arc::clone(state.inner());
    let ticket = owner.scan.launch.start(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        owner.scan.launch.detect(&owner, &ticket, game, &folder)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn cancel_launch_detection(state: State<'_, Arc<Preview>>, id: String) -> Result<(), String> {
    state.scan.launch.stop(&id)
}

impl Pending<ScanPlan> {
    fn discover(
        &self,
        owner: &Preview,
        ticket: &Arc<Ticket>,
        online: bool,
        automatic: bool,
    ) -> Result<Option<Value>, String> {
        let cancelled = || ticket.cancelled.load(Ordering::Relaxed);
        if cancelled() {
            return Ok(None);
        }
        let guard = owner.read()?;
        let settings = Settings::load(&owner.root).map_err(describe)?;
        if automatic && (online || settings.active_schedule(&owner.root) == (false, 0)) {
            return Ok(None);
        }
        let mut lookup = crate::vndb::lookup(cancelled);
        let query = online.then_some(&mut lookup as &mut fluo_core::scanner::ReleaseQuery<'_>);
        let found = Library::inspect(&owner.root).and_then(|db| {
            db.preview_scan_with(&settings.scan_options(), &settings, query, cancelled)
        });
        drop(guard);
        if cancelled() {
            return Ok(None);
        }
        let plan = found.map_err(describe)?;
        let mut info = serde_json::to_value(&plan).map_err(describe)?;
        // A busy profile may still display results. Save cache entries only under
        // an exclusive guard and never overwrite unrelated settings from the scan snapshot.
        let exclusive = if plan.steam.has_updates() {
            owner.exclusive().ok()
        } else {
            None
        };
        let mut active = self.lock()?;
        if let Some(job) = active.as_mut().filter(|j| Arc::ptr_eq(&j.ticket, ticket)) {
            if plan.steam.has_updates() {
                let cached = exclusive.as_ref().is_some_and(|_| {
                    Settings::load(&owner.root)
                        .and_then(|mut s| {
                            s.remember_steam(&plan)?;
                            s.save(&owner.root)
                        })
                        .is_ok()
                });
                info["cache_failed"] = json!(!cached);
            }
            job.plan = Some(plan);
            return Ok(Some(info));
        }
        Ok(None)
    }

    fn keep(&self, owner: &Preview, id: &str, game: i64) -> Result<(), String> {
        let _guard = owner.exclusive()?;
        let mut active = self.lock()?;
        let plan = active
            .as_mut()
            .filter(|j| j.ticket.id == id)
            .and_then(|j| j.plan.as_mut())
            .ok_or(LOST)?;
        let db = Library::inspect(&owner.root).map_err(describe)?;
        let mut prefs = Settings::load(&owner.root).map_err(describe)?;
        prefs.keep_steam_game(&db, plan, game).map_err(describe)?;
        prefs.save(&owner.root).map_err(describe)?;
        plan.steam.review.retain(|entry| entry.game != game);
        Ok(())
    }

    fn apply(&self, owner: &Preview, id: &str, choices: &[Selection]) -> Result<usize, String> {
        let _guard = owner.exclusive()?;
        let mut active = self.lock()?;
        let plan = active
            .as_ref()
            .filter(|j| j.ticket.id == id)
            .and_then(|j| j.plan.as_ref())
            .ok_or(LOST)?;
        let count = Library::open(&owner.root)
            .and_then(|mut db| db.apply_scan(plan, choices))
            .map_err(describe)?;
        active.take();
        Ok(count)
    }
}

impl Preview {
    pub fn remove_entry(
        &self,
        game: i64,
        exclude: bool,
        media_folder: Option<String>,
        older_stamp: Option<String>,
    ) -> Result<Option<String>, String> {
        let _guard = self.exclusive()?;
        self.scan.invalidate()?;
        let mut db = Library::open(&self.root).map_err(describe)?;
        let mut warnings = Vec::new();
        if older_stamp.is_some() && media_folder.is_none() {
            return Err("Для удаления старых изображений подтвердите удаление файлов.".into());
        }
        let path = if let Some(expected) = media_folder {
            let report = match older_stamp {
                Some(stamp) => db.remove_with_older_art(game, &expected, &stamp),
                None => db.remove_entry_with_media(game, &expected),
            }
            .map_err(describe)?;
            if report.failed != 0 {
                warnings.push(
                    "Игра удалена, но часть изображений осталась в хранилище Fluo.".to_string(),
                );
            }
            expected
        } else {
            db.remove_entry(game).map_err(describe)?
        };
        // SQLite already committed. A settings write failure must not look like a failed removal.
        if exclude
            && let Err(message) = edit_paths(self, |options| {
                options.excluded.push(path.into());
                Ok(())
            })
        {
            warnings.push(format!(
                "Игра удалена, но не удалось добавить папку в исключения. {message}"
            ));
        }
        Ok((!warnings.is_empty()).then(|| warnings.join("\n")))
    }
}

fn update_paths(
    owner: &Preview,
    edit: impl FnOnce(&mut ScanOptions) -> Result<(), String>,
) -> Result<Value, String> {
    let _guard = owner.exclusive()?;
    edit_paths(owner, edit)
}

fn edit_paths(
    owner: &Preview,
    edit: impl FnOnce(&mut ScanOptions) -> Result<(), String>,
) -> Result<Value, String> {
    let mut settings = Settings::load(&owner.root).map_err(describe)?;
    let active = settings.active_schedule(&owner.root) != (false, 0);
    let mut options = settings.scan_options();
    edit(&mut options)?;
    settings.set_scan_options(&options).map_err(describe)?;
    settings.save(&owner.root).map_err(describe)?;
    owner.scan.invalidate()?;
    if active {
        settings.approve_schedule(&owner.root).map_err(describe)?;
    }
    Ok(options_view(owner, &settings))
}

#[tauri::command]
pub fn scan_options(state: State<'_, Arc<Preview>>) -> Result<Value, String> {
    let _guard = state.read()?;
    Ok(options_view(
        &state,
        &Settings::load(&state.root).map_err(describe)?,
    ))
}

fn options_view(owner: &Preview, settings: &Settings) -> Value {
    let mut info = json!(settings.scan_options());
    let (startup, minutes) = settings.active_schedule(&owner.root);
    info["startup"] = json!(startup);
    info["minutes"] = json!(minutes);
    info
}

#[tauri::command]
pub fn set_schedule(
    state: State<'_, Arc<Preview>>,
    startup: bool,
    minutes: u16,
) -> Result<Value, String> {
    let _guard = state.exclusive()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    settings.set_scan_schedule(startup, minutes);
    settings.save(&state.root).map_err(describe)?;
    settings.approve_schedule(&state.root).map_err(describe)?;
    Ok(options_view(&state, &settings))
}

#[tauri::command]
pub async fn pick_folders(
    state: State<'_, Arc<Preview>>,
    exclude: bool,
) -> Result<Option<Value>, String> {
    let Some(files) = rfd::AsyncFileDialog::new()
        .set_title(if exclude {
            "Исключить папки из поиска"
        } else {
            "Выберите папки, в которых находятся игры"
        })
        .pick_folders()
        .await
    else {
        return Ok(None);
    };
    update_paths(&state, |opts| {
        let dest = if exclude {
            &mut opts.excluded
        } else {
            &mut opts.roots
        };
        dest.extend(files.iter().map(|f| f.path().to_owned()));
        Ok(())
    })
    .map(Some)
}

#[tauri::command]
pub fn remove_folder(
    state: State<'_, Arc<Preview>>,
    exclude: bool,
    index: usize,
) -> Result<Value, String> {
    update_paths(&state, |opts| {
        let list = if exclude {
            &mut opts.excluded
        } else {
            &mut opts.roots
        };
        if index >= list.len() {
            return Err(LOST.into());
        }
        list.remove(index);
        Ok(())
    })
}

#[tauri::command]
pub fn set_depth(state: State<'_, Arc<Preview>>, depth: u8) -> Result<Value, String> {
    update_paths(&state, |options| {
        options.depth = depth;
        Ok(())
    })
}

#[tauri::command]
pub async fn scan_library(
    state: State<'_, Arc<Preview>>,
    id: String,
    online: bool,
    automatic: bool,
) -> Result<Option<Value>, String> {
    let owner = Arc::clone(state.inner());
    let ticket = owner.scan.search.start(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        owner
            .scan
            .search
            .discover(&owner, &ticket, online, automatic)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, Arc<Preview>>, id: String) -> Result<(), String> {
    state.scan.search.stop(&id)
}

#[tauri::command]
pub async fn keep_steam_game(
    state: State<'_, Arc<Preview>>,
    id: String,
    game: i64,
) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || owner.scan.search.keep(&owner, &id, game))
        .await
        .map_err(describe)?
}

#[tauri::command]
pub async fn apply_scan(
    state: State<'_, Arc<Preview>>,
    id: String,
    choices: Vec<Selection>,
) -> Result<usize, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || owner.scan.search.apply(&owner, &id, &choices))
        .await
        .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> (tempfile::TempDir, Preview) {
        let dir = tempfile::tempdir().unwrap();
        let owner = Preview::open(dir.path().join("PreviewData")).unwrap();
        let games = dir.path().join("Games");
        let game = games.join("Novel");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("main.exe"), b"dummy").unwrap();
        update_paths(&owner, |paths| {
            paths.roots.push(games);
            Ok(())
        })
        .unwrap();
        (dir, owner)
    }

    #[test]
    fn launch_detection_discards_cancelled_superseded_and_invalidated_requests() {
        let (dir, owner) = fixture();
        let path = dir.path().join("Games").join("Novel");
        let folder = path.to_str().unwrap();
        let game = Library::open(&owner.root)
            .unwrap()
            .add_game("Novel", folder, "main.exe")
            .unwrap();
        let jobs = &owner.scan.launch;
        let old = jobs.start("stale").unwrap();
        let next = jobs.start("current").unwrap();
        assert!(jobs.detect(&owner, &old, game, folder).unwrap().is_none());
        jobs.stop("stale").unwrap();
        let result = jobs.detect(&owner, &next, game, folder).unwrap().unwrap();
        assert_eq!(result.candidates[0].relative, "main.exe");
        assert!(jobs.detect(&owner, &next, game, folder).unwrap().is_none());
        let cancelled = jobs.start("abort").unwrap();
        jobs.stop("abort").unwrap();
        assert!(
            jobs.detect(&owner, &cancelled, game, folder)
                .unwrap()
                .is_none()
        );
        let stale = jobs.start("reset").unwrap();
        owner.scan.invalidate().unwrap();
        assert!(jobs.detect(&owner, &stale, game, folder).unwrap().is_none());
    }

    fn pick() -> Vec<Selection> {
        vec![Selection {
            row: 0,
            exe: Some(0),
        }]
    }

    #[test]
    fn path_change_is_single_use_and_invalidates_old_search_results() {
        let (dir, owner) = fixture();
        let source = dir.path().join("Games");
        let dest = dir.path().join("Moved");
        fs::create_dir_all(&dest).unwrap();
        let mut settings = Settings::load(&owner.root).unwrap();
        settings.set_scan_schedule(true, 15);
        settings.save(&owner.root).unwrap();
        settings.approve_schedule(&owner.root).unwrap();
        let job = &owner.scan.relocation;
        let preview = |token: &str| {
            let ticket = job.start(token).unwrap();
            job.preview(
                &owner,
                &ticket,
                source.to_str().unwrap(),
                dest.to_str().unwrap(),
                true,
            )
            .unwrap()
            .unwrap()
        };
        let scan = owner.scan.search.start("before").unwrap();
        let old = preview("old");
        assert_eq!(old["roots"].as_array().unwrap().len(), 1);
        job.stop("old").unwrap();
        assert!(job.confirm(&owner, "old", false).is_err());
        preview("next");
        assert!(job.confirm(&owner, "old", false).is_err());
        let result = job.confirm(&owner, "next", false).unwrap();
        assert_eq!(result["roots"][0], dest.to_str().unwrap());
        assert_eq!(result["minutes"], 15);
        assert_eq!(result["startup"], true);
        assert!(scan.cancelled.load(Ordering::Relaxed));
        assert!(job.confirm(&owner, "next", false).is_err());
        assert!(source.join("Novel/main.exe").exists());
    }

    #[test]
    fn folder_approval_is_single_use_and_does_not_replace_a_pending_scan() {
        let (root, owner) = fixture();
        let folder = root.path().join("Games/Novel");
        let scan = owner.scan.search.start("scan").unwrap();
        owner
            .scan
            .search
            .discover(&owner, &scan, false, false)
            .unwrap();
        let pick = owner.scan.folder.start("choose").unwrap();
        let plan = owner
            .scan
            .folder
            .inspect(&owner, &pick, None, &folder)
            .unwrap()
            .unwrap();
        assert_eq!(plan["candidates"][0]["relative"], "main.exe");
        assert_eq!(plan["suggested"], 0);
        assert!(owner.scan.folder.apply(&owner, "fake", Some(0)).is_err());
        assert!(owner.scan.folder.apply(&owner, "choose", Some(1)).is_err());
        assert!(
            Library::inspect(&owner.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .is_empty()
        );
        assert!(owner.scan.search.lock().unwrap().is_some());
        let id = owner.scan.folder.apply(&owner, "choose", Some(0)).unwrap();
        assert!(owner.scan.folder.apply(&owner, "choose", Some(0)).is_err());
        assert!(owner.scan.search.lock().unwrap().is_none());
        let next = root.path().join("New");
        fs::create_dir(&next).unwrap();
        fs::write(next.join("other.exe"), b"fixture").unwrap();
        let pick = owner.scan.folder.start("move").unwrap();
        let plan = owner
            .scan
            .folder
            .inspect(&owner, &pick, Some(id), &next)
            .unwrap()
            .unwrap();
        assert_eq!(plan["previous"], folder.to_str().unwrap());
        assert_eq!(
            owner.scan.folder.apply(&owner, "move", Some(0)).unwrap(),
            id
        );
        assert_eq!(
            Library::inspect(&owner.root)
                .unwrap()
                .launch_options(id)
                .unwrap()
                .folder,
            next.to_str().unwrap()
        );
    }

    #[test]
    fn cancelled_superseded_or_restored_folder_picks_never_commit() {
        let (root, owner) = fixture();
        let folder = root.path().join("Games/Novel");
        let old = owner.scan.folder.start("first").unwrap();
        let new = owner.scan.folder.start("second").unwrap();
        assert!(
            owner
                .scan
                .folder
                .inspect(&owner, &old, None, &folder)
                .unwrap()
                .is_none()
        );
        owner.scan.folder.stop("first").unwrap();
        assert!(
            owner
                .scan
                .folder
                .inspect(&owner, &new, None, &folder)
                .unwrap()
                .is_some()
        );
        owner.scan.folder.stop("second").unwrap();
        assert!(owner.scan.folder.apply(&owner, "second", Some(0)).is_err());
        let new = owner.scan.folder.start("third").unwrap();
        owner
            .scan
            .folder
            .inspect(&owner, &new, None, &folder)
            .unwrap();
        owner.scan.invalidate().unwrap();
        assert!(owner.scan.folder.apply(&owner, "third", Some(0)).is_err());
        assert!(
            Library::inspect(&owner.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .is_empty()
        );
    }

    #[test]
    fn earlier_art_is_never_an_implicit_part_of_removal() {
        let (_dir, owner) = fixture();
        let db_path = r"C:\test";
        let mut db = Library::open(&owner.root).unwrap();
        let game = db.add_game("Novel", db_path, "game.exe").unwrap();
        let file = owner.root.join(format!("Covers/{game}.png"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, include_bytes!("../../../Fluo.App/Assets/fluo.png")).unwrap();
        let stamp = db.older_art(game, db_path).unwrap().stamp;
        drop(db);
        assert!(
            owner
                .remove_entry(game, false, None, Some(stamp.clone()))
                .is_err()
        );
        assert!(
            owner
                .remove_entry(game, false, Some(db_path.into()), Some("stale".into()))
                .is_err()
        );
        assert!(file.is_file());
        assert!(
            owner
                .remove_entry(game, false, Some(db_path.into()), Some(stamp))
                .unwrap()
                .is_none()
        );
        assert!(!file.exists());
    }

    #[test]
    fn removal_needs_explicit_media_consent_for_the_same_game_folder() {
        let (dir, owner) = fixture();
        let folder = dir.path().join("Games/Novel");
        let path = folder.to_str().unwrap();
        let mut db = Library::open(&owner.root).unwrap();
        let id = db.add_game("Novel", path, "main.exe").unwrap();
        let image = dir.path().join("input.png");
        fs::write(&image, include_bytes!("../../../Fluo.App/Assets/fluo.png")).unwrap();
        db.import_art(&owner.root, id, fluo_core::ArtKind::Cover, &image)
            .unwrap();
        drop(db);
        let count = || fs::read_dir(owner.root.join("Covers")).unwrap().count();
        assert!(
            owner
                .remove_entry(id, false, Some("stale".into()), None)
                .is_err()
        );
        assert_eq!(count(), 1);
        let busy = owner.read().unwrap();
        assert!(
            owner
                .remove_entry(id, false, Some(path.into()), None)
                .is_err()
        );
        drop(busy);
        assert!(
            owner
                .remove_entry(id, false, Some(path.into()), None)
                .unwrap()
                .is_none()
        );
        assert_eq!(count(), 0);
        assert!(image.exists() && folder.join("main.exe").exists());
    }

    #[test]
    fn removed_game_is_discovered_again_only_without_exclusion() {
        for exclude in [false, true] {
            let (dir, owner) = fixture();
            let ticket = owner.scan.search.start("add").unwrap();
            owner
                .scan
                .search
                .discover(&owner, &ticket, false, false)
                .unwrap();
            owner.scan.search.apply(&owner, "add", &pick()).unwrap();
            let game = Library::inspect(&owner.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games[0]
                .id;
            let busy = owner.read().unwrap();
            assert!(owner.remove_entry(game, exclude, None, None).is_err());
            drop(busy);
            assert!(
                owner
                    .remove_entry(game, exclude, None, None)
                    .unwrap()
                    .is_none()
            );
            assert!(dir.path().join("Games/Novel/main.exe").exists());
            let next = owner.scan.search.start("again").unwrap();
            let result = owner
                .scan
                .search
                .discover(&owner, &next, false, false)
                .unwrap()
                .unwrap();
            assert_eq!(result["rows"].as_array().unwrap().is_empty(), exclude);
        }
    }

    #[test]
    fn steam_review_is_bound_to_the_scan_and_preserves_pending_imports() {
        let (dir, owner) = fixture();
        let common = dir.path().join("Games/SteamLibrary/steamapps/common");
        fs::create_dir_all(&common).unwrap();
        let game = Library::open(&owner.root)
            .unwrap()
            .add_game("Old library entry", common.to_str().unwrap(), "unused.exe")
            .unwrap();
        let scanner = &owner.scan.search;
        let ticket = scanner.start("review").unwrap();
        let result = scanner
            .discover(&owner, &ticket, false, false)
            .unwrap()
            .unwrap();
        assert_eq!(result["steam"]["review"][0]["game"], game);
        assert!(scanner.keep(&owner, "old", game).is_err());
        assert!(scanner.keep(&owner, "review", game + 1).is_err());
        scanner.keep(&owner, "review", game).unwrap();
        assert!(scanner.keep(&owner, "review", game).is_err());
        assert_eq!(scanner.apply(&owner, "review", &pick()).unwrap(), 1);
        let ticket = scanner.start("again").unwrap();
        let result = scanner
            .discover(&owner, &ticket, false, false)
            .unwrap()
            .unwrap();
        assert_eq!(result["steam"]["review"], json!([]));
        assert_eq!(
            Library::inspect(&owner.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .len(),
            2
        );
    }

    #[test]
    fn cancelled_scan_cannot_commit_or_overwrite_a_newer_result() {
        let (_dir, owner) = fixture();
        let old = owner.scan.search.start("old").unwrap();
        owner.scan.search.stop("old").unwrap();
        let next = owner.scan.search.start("new").unwrap();
        assert!(
            owner
                .scan
                .search
                .discover(&owner, &old, false, false)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            owner
                .scan
                .search
                .discover(&owner, &next, false, false)
                .unwrap()
                .unwrap()["rows"][0]["title"],
            "Novel"
        );
        owner.scan.search.stop("old").unwrap();
        assert!(owner.scan.search.apply(&owner, "old", &pick()).is_err());
        assert_eq!(owner.scan.search.apply(&owner, "new", &pick()).unwrap(), 1);
        assert!(owner.scan.search.apply(&owner, "new", &pick()).is_err());
        assert_eq!(
            Library::inspect(&owner.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .len(),
            1
        );
    }

    #[test]
    fn restoring_a_profile_invalidates_outstanding_results() {
        let (dir, owner) = fixture();
        let archive = dir.path().join("sample.fluobackup");
        fluo_core::backup::create(&owner.root, &archive, false).unwrap();
        let ticket = owner.scan.search.start("first").unwrap();
        owner
            .scan
            .search
            .discover(&owner, &ticket, false, false)
            .unwrap();
        owner.prepare(&archive).unwrap();
        owner.restore().unwrap();
        assert!(owner.scan.search.apply(&owner, "first", &pick()).is_err());
        assert!(
            Library::inspect(&owner.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .is_empty()
        );
    }
    #[test]
    fn editing_exclusions_invalidates_an_earlier_scan() {
        let (_dir, owner) = fixture();
        let ticket = owner.scan.search.start("first").unwrap();
        owner
            .scan
            .search
            .discover(&owner, &ticket, false, false)
            .unwrap();
        update_paths(&owner, |paths| {
            paths.excluded.push(paths.roots[0].join("Novel"));
            Ok(())
        })
        .unwrap();
        assert!(owner.scan.search.apply(&owner, "first", &pick()).is_err());
        let next = owner.scan.search.start("next").unwrap();
        assert!(
            owner
                .scan
                .search
                .discover(&owner, &next, false, false)
                .unwrap()
                .unwrap()["rows"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn imported_settings_cannot_enable_background_discovery() {
        let (dir, owner) = fixture();
        let mut settings = Settings::load(&owner.root).unwrap();
        settings.set_scan_schedule(true, 15);
        settings.save(&owner.root).unwrap();
        assert_eq!(settings.active_schedule(&owner.root), (false, 0));
        settings.approve_schedule(&owner.root).unwrap();
        assert_eq!(
            Settings::load(&owner.root)
                .unwrap()
                .active_schedule(&owner.root),
            (true, 15)
        );
        let archive = dir.path().join("auto.fluobackup");
        fluo_core::backup::create(&owner.root, &archive, false).unwrap();
        owner.prepare(&archive).unwrap();
        owner.restore().unwrap();
        assert_eq!(
            Settings::load(&owner.root)
                .unwrap()
                .active_schedule(&owner.root),
            (false, 0)
        );
    }
    #[test]
    fn changing_approved_paths_requires_an_updated_local_schedule() {
        let (dir, owner) = fixture();
        let mut settings = Settings::load(&owner.root).unwrap();
        settings.set_scan_schedule(false, 30);
        settings.approve_schedule(&owner.root).unwrap();
        assert_eq!(settings.active_schedule(&owner.root), (false, 30));
        let mut paths = settings.scan_options();
        paths.roots.push(dir.path().join("other"));
        settings.set_scan_options(&paths).unwrap();
        assert_eq!(settings.active_schedule(&owner.root), (false, 0));
    }
}
