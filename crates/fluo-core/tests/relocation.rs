#![cfg(windows)]
use fluo_core::{Library, Settings};
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;
#[test]
fn relocate_paths_updates_launch_fields_and_optional_roots_without_moving_files() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let old = root.join("Старая");
    let new = root.join("Новая");
    let mut db = Library::open(root).unwrap();
    let source = old.join("夏");
    let dest = new.join("夏");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("game.exe"), b"fixture").unwrap();
    let game = db
        .add_game("A", source.to_str().unwrap(), "game.exe")
        .unwrap();
    db.add_game("B", old.join("B").to_str().unwrap(), "other.exe")
        .unwrap();
    db.add_game("C", root.join("Старая-2").to_str().unwrap(), "stay.exe")
        .unwrap();
    let check = Connection::open(root.join("library.db")).unwrap();
    check
        .execute(
            "UPDATE games SET exe_path=?2,working_dir=?3,notes='private' WHERE id=?1",
            rusqlite::params![game, source.join("game.exe").to_str(), source.to_str()],
        )
        .unwrap();
    let mut settings = Settings::load(root).unwrap();
    let mut options = settings.scan_options();
    options.roots = vec![old.clone(), new.clone(), root.join("other")];
    options.excluded = vec![old.join("hidden")];
    settings.set_scan_options(&options).unwrap();
    settings.save(root).unwrap();
    let plan = db
        .preview_relocation(root, old.to_str().unwrap(), new.to_str().unwrap(), true)
        .unwrap();
    let view = serde_json::to_value(&plan).unwrap();
    assert_eq!(view["games"].as_array().unwrap().len(), 2);
    assert_eq!(view["roots"].as_array().unwrap().len(), 1);
    assert_eq!(view["missing"], 1);
    assert!(!view.to_string().contains("private"));
    assert!(db.apply_relocation(root, &plan, false).is_err());
    assert_eq!(Settings::load(root).unwrap().scan_options(), options);
    db.apply_relocation(root, &plan, true).unwrap();
    let now = Settings::load(root).unwrap().scan_options();
    assert_eq!(now.roots, vec![new, root.join("other")]);
    assert_eq!(now.excluded, options.excluded);
    let read = |id: i64| {
        check
            .query_row(
                "SELECT folder_path,exe_path,working_dir,notes,is_missing FROM games WHERE id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, bool>(4)?,
                    ))
                },
            )
            .unwrap()
    };
    assert_eq!(
        read(game),
        (
            dest.to_str().unwrap().into(),
            dest.join("game.exe").to_str().unwrap().into(),
            Some(dest.to_str().unwrap().into()),
            Some("private".into()),
            false
        )
    );
    assert_eq!(read(2).1, "other.exe");
    assert!(read(2).4);
    assert_eq!(read(3).0, root.join("Старая-2").to_str().unwrap());
    assert_eq!(fs::read(dest.join("game.exe")).unwrap(), b"fixture");
    assert!(!source.exists());
    assert!(db.apply_relocation(root, &plan, true).is_err());
}

#[test]
fn rejected_second_row_rolls_back_first_row_and_scan_settings() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    db.add_game("A", r"Z:\Fake\A", "a.exe").unwrap();
    db.add_game("B", r"Z:\Fake\B", "b.exe").unwrap();
    let mut settings = Settings::load(root).unwrap();
    let mut opts = settings.scan_options();
    opts.roots = vec![r"Z:\Fake".into()];
    settings.set_scan_options(&opts).unwrap();
    settings.save(root).unwrap();
    let check = Connection::open(root.join("library.db")).unwrap();
    let plan = db
        .preview_relocation(root, r"Z:\Fake", root.join("moved").to_str().unwrap(), true)
        .unwrap();
    check.execute_batch("CREATE TRIGGER reject_update BEFORE UPDATE OF folder_path ON games WHEN OLD.title='B' BEGIN SELECT RAISE(ABORT,'busy'); END").unwrap();
    assert!(db.apply_relocation(root, &plan, true).is_err());
    let folder: String = check
        .query_row("SELECT folder_path FROM games WHERE title='A'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(folder, r"Z:\Fake\A");
    assert_eq!(Settings::load(root).unwrap().scan_options(), opts);
}

#[test]
fn conflicts_active_games_and_changed_launch_details_block_all_writes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let a = db.add_game("A", r"Z:\Fake\A", "a.exe").unwrap();
    let b = db.add_game("B", r"Z:\Fake\B", "b.exe").unwrap();
    let check = Connection::open(root.join("library.db")).unwrap();
    let dest = root.join("Destination");
    let preview =
        |db: &Library| db.preview_relocation(root, r"Z:\Fake", dest.to_str().unwrap(), false);
    let plan = preview(&db).unwrap();
    let session = db.start_session(a, "a.exe").unwrap();
    assert!(db.apply_relocation(root, &plan, true).is_err());
    db.cancel_start(session).unwrap();
    check
        .execute("UPDATE games SET working_dir='elsewhere' WHERE id=?1", [b])
        .unwrap();
    assert!(db.apply_relocation(root, &plan, true).is_err());
    let fresh = preview(&db).unwrap();
    db.add_game(
        "C",
        root.join("destination").join("B").to_str().unwrap(),
        "target.exe",
    )
    .unwrap();
    assert!(db.apply_relocation(root, &fresh, true).is_err());
    assert!(preview(&db).is_err());
    assert_eq!(
        check
            .query_row("SELECT folder_path FROM games WHERE id=?1", [a], |r| r
                .get::<_, String>(
                0
            ))
            .unwrap(),
        r"Z:\Fake\A"
    );
}
