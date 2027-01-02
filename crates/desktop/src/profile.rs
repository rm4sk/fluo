use crate::{
    describe,
    launch::{self, Resume},
};
use fluo_core::{Library, Settings, backup, locations::Layout};
mod storage;
#[cfg(all(test, windows))]
mod upstream;
use std::collections::BTreeMap;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard},
};
pub(crate) use storage::launch_paths;
use tempfile::TempDir;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const BUSY: &str = "Профиль занят. Завершите игру или дождитесь окончания операции.";

pub struct Preview {
    pub root: PathBuf,
    pub layout: Layout,
    pub scan: crate::scan::Scanner,
    pub editions: Mutex<Option<crate::vndb::Editions>>,
    pub frames: crate::vndb::frames::Frames,
    pub steamgrid: crate::steamgrid::Session,
    pub requests: crate::vndb::Requests,
    pub sync: crate::vndb::account::review::Session,
    pub auto_sync: crate::vndb::account::background::Hub,
    pub translator: crate::translation::Engine,
    pub metadata: crate::vndb::queue::Queue,
    pub discord: crate::discord::Hub,
    pub shortcuts: crate::shortcuts::Hub,
    pub reading: crate::reading::Hub,
    pub releases: crate::release::Checks,
    pub measurement: crate::statistics::Measurement,
    _lock: fs::File,
    activity: RwLock<()>,
    pending: Mutex<Option<TempDir>>,
    resumes: Mutex<BTreeMap<i64, Resume>>,
}

fn initialise(root: &Path, live: bool) -> fluo_core::Result<BTreeMap<i64, Resume>> {
    Library::preflight(root)?;
    Settings::load(root)?;
    let mut library = Library::open(root)?;
    launch::recover(&mut library, live)
}

pub fn timestamp() -> Result<String, String> {
    Ok(OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(describe)?
        .replace(':', "-"))
}

// Do not call Settings::load here. Recovery can modify the profile and is
// unsafe when the database failed validation. Never display raw profile data.
pub fn startup_document(root: &Path) -> Option<serde_json::Value> {
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(root.join("settings.json"))
        .ok()?
        .take(1024 * 1024)
        .read_to_end(&mut data)
        .ok()?;
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
    serde_json::from_slice(data).ok()
}

pub fn startup_language(root: &Path) -> crate::language::Language {
    let doc = startup_document(root).unwrap_or_default();
    crate::language::Language::from_code(
        &doc["Language"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase(),
    )
}

pub fn runtime_message(root: &Path) -> String {
    let language = startup_language(root);
    format!("{}\n\n{}",language.tr("Не удалось запустить интерфейс Fluo. Проверьте установку Microsoft Edge WebView2 Runtime и доступ к папке приложения."),language.tr("Открыть страницу Microsoft в браузере?"))
}

pub fn failure_message(root: &Path, err: &(dyn std::error::Error + 'static)) -> String {
    use fluo_core::Error;
    let language = startup_language(root);
    let reason = match err.downcast_ref::<Error>() {
        Some(Error::Invalid("Newer Fluo database" | "Unsupported settings version")) => {
            "Профиль создан в более новой версии Fluo. Откройте его в этой версии или обновите приложение."
        }
        Some(Error::Json(_) | Error::Invalid("Expected a settings object")) => {
            "Не удалось прочитать настройки. Сохраните папку целиком и проверьте settings.json."
        }
        Some(Error::Invalid(message)) => *message,
        _ => {
            "Проверьте доступ к папке и закройте другие экземпляры Fluo. Перед восстановлением скопируйте папку целиком."
        }
    };
    format!(
        "{}\n\n{}\n\n{}",
        language.tr("Не удалось открыть профиль Fluo"),
        language.tr(reason),
        root.display()
    )
}

impl Preview {
    #[cfg(test)]
    pub fn open(root: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        Self::open_at(root, Layout::Preview)
    }

    pub fn open_at(root: PathBuf, layout: Layout) -> Result<Self, Box<dyn std::error::Error>> {
        let lock = storage::acquire(&root, &layout)?;
        let resumes = Mutex::new(initialise(&root, true)?);
        Ok(Self {
            root,
            layout,
            resumes,
            _lock: lock,
            scan: Default::default(),
            editions: Default::default(),
            frames: Default::default(),
            steamgrid: Default::default(),
            requests: Default::default(),
            sync: Default::default(),
            auto_sync: Default::default(),
            translator: Default::default(),
            metadata: Default::default(),
            discord: Default::default(),
            shortcuts: Default::default(),
            reading: Default::default(),
            releases: Default::default(),
            measurement: Default::default(),
            activity: RwLock::new(()),
            pending: Mutex::new(None),
        })
    }

    pub fn read(&self) -> Result<RwLockReadGuard<'_, ()>, String> {
        self.activity.try_read().map_err(|_| BUSY.into())
    }
    pub fn exclusive(&self) -> Result<RwLockWriteGuard<'_, ()>, String> {
        let guard = self.activity.try_write().map_err(|_| BUSY)?;
        if !self.resumes.lock().map_err(|_| BUSY)?.is_empty() {
            return Err(BUSY.into());
        }
        Ok(guard)
    }

    pub fn resumable_games(&self) -> Result<Vec<i64>, String> {
        Ok(self
            .resumes
            .lock()
            .map_err(|_| BUSY)?
            .keys()
            .copied()
            .collect())
    }

    pub fn take_resume(&self, game: i64) -> Result<Resume, String> {
        self.resumes
            .lock()
            .map_err(|_| BUSY)?
            .remove(&game)
            .ok_or_else(|| BUSY.into())
    }

    pub fn cancel(&self) -> Result<(), String> {
        self.pending.try_lock().map_err(|_| BUSY)?.take();
        Ok(())
    }

    pub fn prepare(&self, archive: &Path) -> Result<backup::Report, String> {
        let mut pending = self.pending.try_lock().map_err(|_| BUSY)?;
        pending.take();
        let parent = self.root.parent().ok_or("Недоступен каталог профиля")?;
        let (staged, report) = backup::prepare(archive, parent).map_err(describe)?;
        initialise(staged.path(), false).map_err(describe)?;
        *pending = Some(staged);
        Ok(report)
    }

    pub fn restore(&self) -> Result<(), String> {
        let _guard = self.exclusive()?;
        let mut pending = self.pending.try_lock().map_err(|_| BUSY)?;
        self.scan.invalidate()?;
        self.editions.lock().map_err(describe)?.take();
        self.frames.reset().map_err(describe)?;
        self.steamgrid.reset().map_err(describe)?;
        self.sync.reset().map_err(describe)?;
        self.auto_sync.reset();
        self.releases.reset();
        self.discord.wake();
        let staged = pending.as_ref().ok_or("Сначала проверьте архив")?;
        self.metadata.reset().map_err(describe)?;
        storage::switch(&self.root, &self.layout, staged.path())?;
        if let Some(dir) = pending.take() {
            let _ = dir.keep();
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::storage::RESTORE_MARKER;
    use super::*;
    use fluo_core::locations::Location;
    #[test]
    fn build_channel_is_the_only_switch_for_portable_profile_access() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("Fluo.exe");
        fs::write(d.path().join("portable.txt"), b"").unwrap();
        fs::create_dir(d.path().join("Data")).unwrap();
        let old = d.path().join("Data/settings.json");
        fs::write(&old, b"not valid JSON").unwrap();
        let (mode, root) = launch_paths(&exe, || panic!("must not look up LocalAppData")).unwrap();
        if env!("CARGO_PKG_VERSION_PRE").is_empty() {
            assert_eq!(mode, Layout::Portable);
            assert_eq!(root, d.path().join("Data"));
            return;
        }
        assert_eq!(mode, Layout::Preview);
        let app = Preview::open_at(root.clone(), mode).unwrap();
        assert_eq!(app.root, d.path().join("PreviewData"));
        assert_eq!(fs::read(&old).unwrap(), b"not valid JSON");
        assert!(!d.path().join("Data/library.db").exists());
    }

    #[test]
    fn stable_profiles_lock_independently_and_keep_their_own_archives_across_restores() {
        for portable in [true, false] {
            let d = tempfile::tempdir().unwrap();
            let folder = d.path().join("Fluo приложение 旅");
            fs::create_dir(&folder).unwrap();
            let local = d.path().join("Local");
            fs::create_dir(&local).unwrap();
            if portable {
                fs::write(folder.join("portable.txt"), b"").unwrap();
            }
            let (mode, root) =
                Layout::stable(&folder.join("Fluo.exe"), || Some(local.clone())).unwrap();
            let preview = Preview::open(folder.join("PreviewData")).unwrap();
            let app = Preview::open_at(root.clone(), mode.clone()).unwrap();
            assert!(Preview::open_at(root.clone(), mode.clone()).is_err());
            let backups = Location::Backup.prepare_in(&root, &app.layout).unwrap();
            assert_eq!(backups, root.join("Backups"));
            let archive = backups.join("check.fluobackup");
            backup::create(&root, &archive, true).unwrap();
            let bytes = fs::read(&archive).unwrap();
            for name in ["первый", "второй"] {
                Library::open(&root)
                    .unwrap()
                    .add_game(name, r"C:\Example", "vn.exe")
                    .unwrap();
                app.prepare(&archive).unwrap();
                app.restore().unwrap();
                assert!(
                    Library::inspect(&root)
                        .unwrap()
                        .snapshot()
                        .unwrap()
                        .games
                        .is_empty()
                );
                let prior = Library::inspect(&mode.previous(&root))
                    .unwrap()
                    .snapshot()
                    .unwrap();
                assert_eq!(prior.games[0].title, name);
                assert_eq!(fs::read(&archive).unwrap(), bytes);
                assert!(!root.join(RESTORE_MARKER).exists());
            }
            assert!(!preview.root.join("Backups").exists());
            assert!(!folder.join("PreviewBackups").exists());
            drop(app);
            let reopened = Preview::open_at(root, mode).unwrap();
            assert_eq!(fs::read(&archive).unwrap(), bytes);
            assert!(reopened.root.join("library.db").exists());
        }
    }

    #[test]
    fn stable_restore_can_be_retried_after_a_blocked_history_destination() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Data");
        let previous = d.path().join("Data.previous");
        let app = Preview::open_at(root.clone(), Layout::Portable).unwrap();
        let archive = Location::Backup
            .prepare_in(&root, &app.layout)
            .unwrap()
            .join("a.fluobackup");
        backup::create(&root, &archive, true).unwrap();
        fs::write(&previous, b"busy").unwrap();
        app.prepare(&archive).unwrap();
        assert!(app.restore().is_err());
        assert_eq!(fs::read(&previous).unwrap(), b"busy");
        fs::remove_file(previous).unwrap();
        app.restore().unwrap();
        assert!(archive.is_file());
    }

    #[cfg(windows)]
    #[test]
    fn redirected_profiles_are_rejected_before_window_settings_or_recovery() {
        let lab = tempfile::tempdir().unwrap();
        let target = lab.path().join("outside");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("settings.json"), b"private").unwrap();
        let status=std::process::Command::new("pwsh")
            .args(["-NonInteractive","-NoProfile","-Command","$ErrorActionPreference='Stop'; foreach($name in 'PreviewData','Data.previous'){New-Item -ItemType Junction -Path $name -Target (Resolve-Path -LiteralPath ./outside).Path | Out-Null}"])
            .current_dir(lab.path()).status().unwrap();
        assert!(status.success());
        assert!(launch_paths(&lab.path().join("Fluo.exe"), || None).is_err());
        assert!(Preview::open_at(lab.path().join("Data"), Layout::Portable).is_err());
        assert!(!lab.path().join("Data").exists());
        if env!("CARGO_PKG_VERSION_PRE").is_empty() {
            fs::write(lab.path().join("portable.txt"), b"").unwrap();
            let status = std::process::Command::new("pwsh")
                .args(["-NonInteractive", "-NoProfile", "-Command", "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path Data -Target (Resolve-Path -LiteralPath ./outside).Path | Out-Null"])
                .current_dir(lab.path())
                .status()
                .unwrap();
            assert!(status.success());
            assert!(launch_paths(&lab.path().join("Fluo.exe"), || None).is_err());
            fs::remove_dir(lab.path().join("Data")).unwrap();
            fs::remove_file(lab.path().join("portable.txt")).unwrap();
        }
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        assert_eq!(fs::read(target.join("settings.json")).unwrap(), b"private");
        for name in ["PreviewData", "Data.previous"] {
            fs::remove_dir(lab.path().join(name)).unwrap();
        }
    }

    #[test]
    fn archive_handoff_is_recoverable_before_and_after_the_move() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Data");
        let previous = d.path().join("Data.previous");
        fs::create_dir_all(previous.join("Backups")).unwrap();
        fs::write(previous.join("Backups/keep"), b"archive").unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join(RESTORE_MARKER), b"").unwrap();
        drop(Preview::open_at(root.clone(), Layout::Portable).unwrap());
        assert!(!root.join(RESTORE_MARKER).exists());
        fs::write(root.join(RESTORE_MARKER), b"").unwrap();
        drop(Preview::open_at(root.clone(), Layout::Portable).unwrap());
        assert_eq!(fs::read(root.join("Backups/keep")).unwrap(), b"archive");
        assert!(!root.join(RESTORE_MARKER).exists());
        // Ambiguous recovery must keep both sets intact.
        fs::create_dir(previous.join("Backups")).unwrap();
        fs::write(previous.join("Backups/other"), b"other").unwrap();
        fs::write(root.join(RESTORE_MARKER), b"").unwrap();
        assert!(Preview::open_at(root.clone(), Layout::Portable).is_err());
        assert_eq!(fs::read(root.join("Backups/keep")).unwrap(), b"archive");
        assert_eq!(fs::read(previous.join("Backups/other")).unwrap(), b"other");
    }

    #[test]
    fn archive_handoff_rejects_a_file_in_place_of_the_backup_folder_before_switching() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Data");
        let app = Preview::open_at(root.clone(), Layout::Portable).unwrap();
        let archive = d.path().join("fixture.fluobackup");
        backup::create(&root, &archive, false).unwrap();
        fs::write(root.join("Backups"), b"personal").unwrap();
        Library::open(&root)
            .unwrap()
            .add_game("Old", r"C:\Example", "game.exe")
            .unwrap();
        app.prepare(&archive).unwrap();
        assert!(app.restore().is_err());
        assert!(!d.path().join("Data.previous").exists());
        assert_eq!(fs::read(root.join("Backups")).unwrap(), b"personal");
        assert_eq!(
            Library::inspect(&root).unwrap().snapshot().unwrap().games[0].title,
            "Old"
        );
    }

    #[test]
    fn runtime_notice_respects_language_without_opening_a_profile_or_leaking_settings() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("PreviewData");
        assert!(runtime_message(&root).contains("Открыть страницу Microsoft"));
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        for (code, phrase) in [
            ("en", "Open the Microsoft page"),
            ("ru", "Открыть страницу Microsoft"),
            ("uk", "Відкрити сторінку Microsoft"),
            ("ja", "Microsoft のページ"),
        ] {
            let settings = format!(r#"{{"Language":"{code}","Token":"private"}}"#);
            fs::write(root.join("settings.json"), &settings).unwrap();
            let text = runtime_message(&root);
            assert!(text.contains(phrase), "{text}");
            assert!(text.contains("WebView2 Runtime"));
            assert!(!text.contains("private"));
            assert_eq!(
                fs::read_to_string(root.join("settings.json")).unwrap(),
                settings
            );
            assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        }
    }

    #[test]
    fn startup_notice_uses_the_saved_language_without_recovering_or_echoing_settings() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("PreviewData");
        fs::create_dir(&root).unwrap();
        let pending = root.join("settings.pending.json");
        fs::write(&pending, b"private pending data").unwrap();
        fs::write(root.join("library.db-wal"), b"keep").unwrap();
        let err = Library::preflight(&root).unwrap_err();
        for (code, missing) in [
            ("ru", "файл library.db отсутствует"),
            ("en", "library.db is missing"),
            ("uk", "файл library.db відсутній"),
            ("ja", "library.db がありません"),
        ] {
            let settings = format!(r#"{{"Language":"{code}","Token":"private"}}"#);
            fs::write(root.join("settings.json"), settings).unwrap();
            let text = failure_message(&root, &err);
            assert!(text.contains(missing), "{text}");
            assert!(text.contains("PreviewData"));
            assert!(!text.contains("private"));
        }
        assert_eq!(fs::read(pending).unwrap(), b"private pending data");
        assert!(!root.join("library.db").exists());
    }

    #[test]
    fn lost_main_database_does_not_replace_the_last_wal_with_an_empty_library() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("PreviewData");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("library.db-wal"), b"last transaction").unwrap();
        assert!(Preview::open(root.clone()).is_err());
        assert!(!root.join("library.db").exists());
        assert_eq!(
            fs::read(root.join("library.db-wal")).unwrap(),
            b"last transaction"
        );
    }
    fn live_fixture(tmp: &Path) -> (PathBuf, Library, i64, std::process::Child) {
        use std::{
            process::{Command, Stdio},
            time::Duration,
        };
        let root = tmp.join("PreviewData");
        let preview = Preview::open(root.clone()).unwrap();
        let mut db = Library::open(&root).unwrap();
        let exe = tmp.join("Игра 旅.exe");
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        fs::copy(system.join("sort.exe"), &exe).unwrap();
        let game = db
            .add_game("Demo", tmp.to_str().unwrap(), "Игра 旅.exe")
            .unwrap();
        let id = db.start_session(game, exe.to_str().unwrap()).unwrap();
        // Keep a harmless local child alive on a private input pipe for the restart.
        let mut child = Command::new(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(child.try_wait().unwrap().is_none());
        db.heartbeat(id, 35, 18, 3).unwrap();
        drop(preview);
        (root, db, game, child)
    }

    #[test]
    fn restart_retains_a_live_process_session_but_restore_never_attaches() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, mut db, game, mut child) = live_fixture(tmp.path());
        let reopened = Preview::open(root.clone()).unwrap();
        let data = db.snapshot().unwrap();
        assert_eq!(data.sessions[0].state, 0);
        assert!(reopened.exclusive().is_err());
        let next = reopened.take_resume(game).unwrap();
        assert_eq!(next.process.id(), child.id());
        assert!(reopened.take_resume(game).is_err());
        assert!(
            db.start_session(game, next.row.exe.as_deref().unwrap())
                .is_err()
        );
        assert_eq!(next.row.seconds, 35);
        assert_eq!((next.row.chars, next.row.lines), (18, 3));
        // A staged backup may contain identical absolute paths and must never
        // take over a running process, even on the same machine.
        drop(db);
        let staged = tmp.path().join("restored");
        fs::create_dir(&staged).unwrap();
        fs::copy(root.join("library.db"), staged.join("library.db")).unwrap();
        initialise(&staged, false).unwrap();
        let restored = Library::inspect(&staged).unwrap().snapshot().unwrap();
        assert_eq!(restored.sessions[0].state, 2);
        drop(child.stdin.take());
        child.wait().unwrap();
        let hub = crate::reading::Hub::default();
        let mut count = 0;
        crate::launch::resume(&root, next, &hub, || false, |_| count += 1).unwrap();
        assert_eq!(count, 0);
        let end = Library::inspect(&root).unwrap().snapshot().unwrap();
        assert_eq!(end.sessions.len(), 1);
        assert_eq!((end.sessions[0].state, end.games[0].total_seconds), (2, 35));
    }

    #[test]
    fn resumed_game_reports_saved_values_and_finishes_the_same_session() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, db, game, mut child) = live_fixture(tmp.path());
        fs::write(
            root.join("settings.json"),
            r#"{"MinSessionSeconds":0,"ProcessGraceSeconds":1,"CountOnlyWhenForeground":true}"#,
        )
        .unwrap();
        let view = Preview::open(root.clone()).unwrap();
        assert_eq!(view.resumable_games().unwrap(), [game]);
        let original = db.interrupted_sessions().unwrap()[0].id;
        let mut started = 0;
        let mut ticks = 0;
        let pending = view.take_resume(game).unwrap();
        let hub = crate::reading::Hub::default();
        launch::resume(
            &root,
            pending,
            &hub,
            || false,
            |event| match event {
                launch::Event::Started {
                    minimize,
                    restore,
                    changed,
                    direct,
                } => {
                    assert!(direct.is_none());
                    assert!(!minimize && !restore && !changed);
                    started += 1;
                }
                launch::Event::Tick {
                    seconds,
                    chars,
                    lines,
                    ..
                } => {
                    assert!(seconds >= 35);
                    assert_eq!((chars, lines), (18, 3));
                    ticks += 1;
                    drop(child.stdin.take());
                }
                _ => {}
            },
        )
        .unwrap();
        child.wait().unwrap();
        assert_eq!(started, 1);
        assert!(ticks > 0);
        let end = db.snapshot().unwrap();
        assert_eq!(end.sessions.len(), 1);
        let row = &end.sessions[0];
        assert_eq!(
            (row.id, row.state, row.chars_read, row.lines_read),
            (original, 1, 18, 3)
        );
        assert_eq!(end.games[0].total_seconds, row.seconds);
    }

    #[test]
    fn a_restarted_process_with_the_same_path_is_not_the_previous_session() {
        use std::process::{Command, Stdio};
        let tmp = tempfile::tempdir().unwrap();
        let (root, db, _, mut first) = live_fixture(tmp.path());
        drop(first.stdin.take());
        first.wait().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(70));
        let mut later = Command::new(tmp.path().join("Игра 旅.exe"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let view = Preview::open(root).unwrap();
        assert!(later.try_wait().unwrap().is_none());
        assert!(view.resumable_games().unwrap().is_empty());
        assert_eq!(db.snapshot().unwrap().sessions[0].state, 2);
        drop(later.stdin.take());
        later.wait().unwrap();
    }

    #[test]
    fn bad_settings_after_a_resume_claim_do_not_leave_an_unowned_session() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, db, game, mut child) = live_fixture(tmp.path());
        let view = Preview::open(root.clone()).unwrap();
        let pending = view.take_resume(game).unwrap();
        fs::write(root.join("settings.json"), b"not-json").unwrap();
        let hub = crate::reading::Hub::default();
        let result = launch::resume(
            &root,
            pending,
            &hub,
            || false,
            |_| panic!("settings should fail before monitoring"),
        );
        drop(child.stdin.take());
        child.wait().unwrap();
        assert!(result.is_err());
        assert!(db.interrupted_sessions().unwrap().is_empty());
    }

    #[test]
    fn only_a_new_owner_can_recover_the_previous_heartbeat() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("PreviewData");
        let owner = Preview::open(root.clone()).unwrap();
        let mut db = Library::open(&root).unwrap();
        let id = db.add_game("Test", "C:\\Demo", "demo.exe").unwrap();
        let session = db.start_session(id, "demo.exe").unwrap();
        db.heartbeat(session, 35, 12, 2).unwrap();
        assert!(Preview::open(root.clone()).is_err());
        assert_eq!(db.snapshot().unwrap().sessions[0].state, 0);
        drop(owner);
        let new_owner = Preview::open(root.clone()).unwrap();
        drop(new_owner);
        let _reopened = Preview::open(root).unwrap();
        let data = db.snapshot().unwrap();
        assert_eq!(data.sessions.len(), 1);
        assert_eq!(data.sessions[0].lines_read, 2);
        assert_eq!(data.sessions[0].state, 2);
        assert_eq!(
            (data.games[0].total_seconds, data.games[0].chars_read),
            (35, 12)
        );
    }

    #[test]
    fn interrupted_switch_restores_previous_profile_before_creating_a_new_database() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("PreviewData");
        let previous = d.path().join("PreviewData.previous");
        std::fs::create_dir(&previous).unwrap();
        Library::open(&previous)
            .unwrap()
            .add_game("Old", "C:\\Demo", "demo.exe")
            .unwrap();
        let _owner = Preview::open(root.clone()).unwrap();
        let s = Library::inspect(&root).unwrap().snapshot().unwrap();
        assert_eq!(s.games[0].title, "Old");
    }

    #[test]
    fn confirmation_switches_to_checked_bytes_only_and_keeps_old_data() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("PreviewData");
        let app = Preview::open(root.clone()).unwrap();
        let archive = d.path().join("copy.fluobackup");
        fluo_core::backup::create(&root, &archive, true).unwrap();
        Library::open(&root)
            .unwrap()
            .add_game("Old", "C:\\Demo", "demo.exe")
            .unwrap();
        app.prepare(&archive).unwrap();
        std::fs::write(&archive, b"replaced after verification").unwrap();
        let playing = app.read().unwrap();
        assert!(app.restore().is_err());
        assert_eq!(
            Library::inspect(&root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .len(),
            1
        );
        drop(playing);
        app.restore().unwrap();
        assert!(
            Library::inspect(&root)
                .unwrap()
                .snapshot()
                .unwrap()
                .games
                .is_empty()
        );
        let old = Library::inspect(&d.path().join("PreviewData.previous"))
            .unwrap()
            .snapshot()
            .unwrap();
        assert_eq!(old.games[0].title, "Old");
        assert!(app.restore().is_err());
    }
}
