use fluo_core::{Library, launch::LaunchOptions};
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;

fn fixture(dir: &std::path::Path) -> (Library, i64, LaunchOptions) {
    let game_root = dir.join("Папка игры");
    fs::create_dir_all(game_root.join("bin")).unwrap();
    fs::create_dir_all(game_root.join("Data")).unwrap();
    fs::write(game_root.join("game.exe"), [1; 5]).unwrap();
    fs::write(game_root.join("bin").join("main.exe"), [0; 11]).unwrap();
    let mut db = Library::open(dir).unwrap();
    let id = db
        .add_game("Summer", game_root.to_str().unwrap(), "game.exe")
        .unwrap();
    let opts = db.launch_options(id).unwrap();
    (db, id, opts)
}

#[test]
fn edit_keeps_other_game_fields_and_refreshes_the_move_fingerprint() {
    let dir = tempdir().unwrap();
    let (mut db, id, _) = fixture(dir.path());
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer
        .execute_batch(
            "UPDATE games SET notes='original',locale_method=2,locale='ja-JP',is_missing=1",
        )
        .unwrap();
    let mut opts = db.launch_options(id).unwrap();
    opts.exe = r"bin\main.exe".into();
    opts.args = r#"--lang ja "東京 2026""#.into();
    opts.extra = "reader, helper.exe".into();
    opts.working_dir = "Data".into();
    db.set_launch_options(id, &opts).unwrap();
    let saved = db.launch_options(id).unwrap();
    assert_eq!(saved.locale_method, 2);
    assert_eq!(saved.extra, "reader, helper.exe");
    assert_eq!(saved.args, opts.args);
    assert_eq!(saved.working_dir, "Data");
    assert_eq!(saved.exe, opts.exe);
    assert_eq!(saved.extra_names(), ["reader.exe", "helper.exe"]);
    let state = db.snapshot().unwrap();
    assert_eq!(state.games[0].notes.as_deref(), Some("original"));
    assert!(!state.games[0].missing);
    let fp: String = writer
        .query_row(
            "SELECT fingerprint FROM games WHERE exe_size=11",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(fp.ends_with(r"|bin\main.exe|11"));
}

#[test]
fn reject_paths_outside_the_game_and_edits_of_a_live_or_moved_game() {
    let dir = tempdir().unwrap();
    let (mut db, id, opts) = fixture(dir.path());
    fs::write(dir.path().join("external.exe"), []).unwrap();
    for exe in [
        "..\\external.exe",
        "game.exe:ads.exe",
        "bin\\..\\game.exe",
        "x.bat",
        "",
        dir.path().join("external.exe").to_str().unwrap(),
    ] {
        let mut bad = opts.clone();
        bad.exe = exe.into();
        assert!(db.set_launch_options(id, &bad).is_err(), "accepted {exe}");
    }
    let mut bad = opts.clone();
    bad.folder = dir.path().to_str().unwrap().into();
    bad.exe = "external.exe".into();
    assert!(db.set_launch_options(id, &bad).is_err());
    let mut bad = opts.clone();
    bad.args = "a\0b".into();
    assert!(db.set_launch_options(id, &bad).is_err());
    let mut bad = opts.clone();
    bad.working_dir = "..".into();
    assert!(db.set_launch_options(id, &bad).is_err());
    let active = db.start_session(id, "game.exe").unwrap();
    assert!(db.set_launch_options(id, &opts).is_err());
    db.finish_session(active, 1, 0, 0, false).unwrap();
    assert_eq!(db.launch_options(id).unwrap(), opts);
}

#[test]
fn resolving_direct_and_wrapper_commands_preserves_windows_argument_syntax() {
    let dir = tempdir().unwrap();
    let (_, _, mut opts) = fixture(dir.path());
    opts.exe = r"bin\main.exe".into();
    opts.args = r#""夏 の 日" --windowed"#.into();
    let direct = opts.resolve().unwrap();
    assert_eq!(direct.args, opts.args);
    assert_eq!(direct.working_dir, direct.game.parent().unwrap());
    assert_eq!(direct.tool, direct.game);
    let wrapper = dir.path().join("test tool.exe");
    fs::write(&wrapper, []).unwrap();
    opts.wrapper = wrapper.to_str().unwrap().into();
    opts.wrapper_args = r#"--jp "{exe}" {args}"#.into();
    opts.working_dir = ".".into();
    let custom = opts.resolve().unwrap();
    assert_eq!(custom.tool, wrapper);
    assert_eq!(custom.working_dir, dir.path().join("Папка игры"));
    assert_eq!(
        custom.args,
        format!("--jp \"{}\" {}", direct.game.display(), opts.args)
    );
    opts.wrapper_args.clear();
    assert_eq!(
        opts.resolve().unwrap().args,
        format!("\"{}\"", direct.game.display())
    );
    opts.wrapper = "relative.exe".into();
    assert!(opts.resolve().is_err());
    opts.wrapper.clear();
    opts.working_dir = "missing".into();
    assert_eq!(opts.resolve().unwrap().working_dir, direct.working_dir);
}

#[test]
fn keep_legacy_default_locale_when_editing_an_unrelated_field() {
    let dir = tempdir().unwrap();
    let (mut db, id, _) = fixture(dir.path());
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    for legacy in [None, Some(""), Some("ja-JP")] {
        writer
            .execute("UPDATE games SET locale=?1", [legacy])
            .unwrap();
        let mut opts = db.launch_options(id).unwrap();
        assert_eq!(opts.locale, "ja-JP");
        opts.args = "--window".into();
        db.set_launch_options(id, &opts).unwrap();
        let stored: Option<String> = writer
            .query_row("SELECT locale FROM games", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored.as_deref(), legacy);
        opts.locale_method = 5;
        assert!(db.set_launch_options(id, &opts).is_err());
    }
}

#[test]
fn detecting_a_launcher_does_not_change_the_saved_exe_until_confirmed() {
    let dir = tempdir().unwrap();
    let (mut db, game, mut opts) = fixture(dir.path());
    let folder = std::path::Path::new(&opts.folder);
    fs::write(folder.join("SiglusEngine.exe"), b"fixture").unwrap();
    fs::write(folder.join("unins000.exe"), b"installer").unwrap();
    fs::write(folder.join("scene.pck"), b"fixture").unwrap();
    let mut scan = fluo_core::Settings::load(dir.path())
        .unwrap()
        .scan_options();
    scan.excluded.push(folder.join("bin"));
    let found = db
        .detect_launch_files(game, &opts.folder, &scan, || false)
        .unwrap();
    assert_eq!(found.engine, "SiglusEngine");
    assert_eq!(found.candidates.len(), 2);
    assert_eq!(found.candidates[0].relative, "SiglusEngine.exe");
    assert!(found.confident);
    assert_eq!(db.launch_options(game).unwrap(), opts);
    let read = Connection::open(dir.path().join("library.db")).unwrap();
    let engine = || {
        read.query_row(
            "SELECT COALESCE(engine,'') FROM games WHERE id=?1",
            [game],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    assert_ne!(engine(), found.engine);
    opts.exe.clone_from(&found.candidates[0].relative);
    opts.args = "--chapter 3".into();
    db.set_launch_options(game, &opts).unwrap();
    let saved = db.launch_options(game).unwrap();
    assert_eq!(saved.exe, "SiglusEngine.exe");
    assert_eq!(saved.args, "--chapter 3");
    assert_eq!(engine(), found.engine);
}

#[test]
fn launch_detection_checks_identity_depth_cancellation_and_disappearing_files() {
    let dir = tempdir().unwrap();
    let (mut db, game, mut opts) = fixture(dir.path());
    let mut scan = fluo_core::Settings::load(dir.path())
        .unwrap()
        .scan_options();
    let root = std::path::Path::new(&opts.folder);
    let nested = root.join("bin").join("deep");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("extra.exe"), b"fixture").unwrap();
    scan.depth = 1;
    assert!(
        db.detect_launch_files(game, "other", &scan, || false)
            .is_err()
    );
    assert!(
        db.detect_launch_files(game, &opts.folder, &scan, || true)
            .is_err()
    );
    let found = db
        .detect_launch_files(game, &opts.folder, &scan, || false)
        .unwrap();
    assert_eq!(found.candidates.len(), 2);
    assert!(
        found
            .candidates
            .iter()
            .all(|c| !c.relative.ends_with("extra.exe"))
    );
    let original = opts.exe.clone();
    opts.exe = found
        .candidates
        .iter()
        .find(|c| c.relative.ends_with("main.exe"))
        .unwrap()
        .relative
        .clone();
    fs::remove_file(root.join("bin").join("main.exe")).unwrap();
    assert!(db.set_launch_options(game, &opts).is_err());
    assert_eq!(db.launch_options(game).unwrap().exe, original);
    db.start_session(game, &original).unwrap();
    assert!(
        db.detect_launch_files(game, &opts.folder, &scan, || false)
            .is_err()
    );
}
