use fluo_core::{Library, scanner::fingerprint};
use rusqlite::Connection;
use std::{fs, path::Path};

fn add(folder: &Path, name: &str, bytes: &[u8]) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn relocate_keeps_identity_history_notes_and_launch_options_with_old_folder_still_present() {
    let root = tempfile::tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let old = root.path().join("Old");
    let new = root.path().join("Новое место 旅");
    for folder in [&old, &new] {
        add(folder, "bin/sub/main.exe", b"sample");
    }
    add(&new, "game.exe", b"alternate");
    let id = db
        .add_game("Лето", old.to_str().unwrap(), "game.exe")
        .unwrap();
    let conn = Connection::open(root.path().join("library.db")).unwrap();
    conn.execute_batch(r"UPDATE games SET exe_path='bin\sub\main.exe', is_missing=1, launch_args='--ja', notes='Сохранить', favorite=1, steam_app_id=567, vndb_id='v123'").unwrap();
    db.create_collection_for("Личное", Some(id)).unwrap();
    let session = db.start_session(id, "old.exe").unwrap();
    db.finish_session(session, 100, 17, 1, false).unwrap();
    let plan = db.preview_folder(Some(id), &new, 1, || false).unwrap();
    let selected = plan.suggested.unwrap();
    assert_eq!(plan.candidates[selected].relative, r"bin\sub\main.exe");
    assert_eq!(db.launch_options(id).unwrap().folder, old.to_str().unwrap());
    assert_eq!(db.apply_folder(&plan, Some(selected)).unwrap(), id);
    let opts = db.launch_options(id).unwrap();
    assert_eq!(opts.folder, new.to_str().unwrap());
    assert_eq!(opts.exe, r"bin\sub\main.exe");
    assert_eq!(opts.args, "--ja");
    assert_eq!(opts.steam_id, Some(567));
    assert_eq!(opts.resolve().unwrap().game, new.join("bin/sub/main.exe"));
    let snap = db.snapshot().unwrap();
    assert_eq!(snap.games.len(), 1);
    let game = &snap.games[0];
    assert!(!game.missing && game.favorite);
    assert_eq!(game.title, "Лето");
    assert_eq!(game.notes.as_deref(), Some("Сохранить"));
    assert_eq!(game.vndb_id.as_deref(), Some("v123"));
    assert_eq!(game.total_seconds, 100);
    assert_eq!(snap.collections[0].games, vec![id]);
    assert_eq!(snap.sessions.len(), 1);
    let stored: (i64, String) = conn
        .query_row("SELECT exe_size,fingerprint FROM games", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(stored, (6, fingerprint(&new, Some(&opts.exe), 6)));
    assert_eq!(fs::read(old.join("bin/sub/main.exe")).unwrap(), b"sample");
    assert!(db.apply_folder(&plan, Some(selected)).is_err());
}

#[test]
fn folder_import_requires_a_valid_choice_and_rechecks_files_and_ownership() {
    let root = tempfile::tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let folder = root.path().join("Summer");
    add(&folder, "a.exe", b"first");
    add(&folder, "b.exe", b"other");
    let plan = db.preview_folder(None, &folder, 3, || false).unwrap();
    assert_eq!(plan.suggested, None);
    assert_eq!(plan.candidates.len(), 2);
    assert!(db.apply_folder(&plan, None).is_err());
    assert!(db.apply_folder(&plan, Some(2)).is_err());
    add(&folder, "a.exe", b"modified");
    assert!(db.apply_folder(&plan, Some(0)).is_err());
    assert!(db.snapshot().unwrap().games.is_empty());
    let id = db.apply_folder(&plan, Some(1)).unwrap();
    assert_eq!(db.launch_options(id).unwrap().exe, "b.exe");
    assert!(db.apply_folder(&plan, Some(1)).is_err());
    assert!(db.preview_folder(None, &folder, 3, || false).is_err());
    assert_eq!(db.snapshot().unwrap().games.len(), 1);
}

#[test]
fn active_games_and_concurrent_path_edits_cannot_be_overwritten() {
    let root = tempfile::tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let old = root.path().join("Lost");
    let folder = root.path().join("Found");
    add(&folder, "renamed.exe", b"new");
    let id = db
        .add_game("Demo", old.to_str().unwrap(), "old.exe")
        .unwrap();
    let plan = db.preview_folder(Some(id), &folder, 3, || false).unwrap();
    assert_eq!(plan.suggested, Some(0));
    let session = db.start_session(id, "old.exe").unwrap();
    assert!(db.apply_folder(&plan, Some(0)).is_err());
    db.finish_session(session, 1, 0, 0, false).unwrap();
    let conn = Connection::open(root.path().join("library.db")).unwrap();
    conn.execute_batch("UPDATE games SET exe_path='other.exe'")
        .unwrap();
    assert!(db.apply_folder(&plan, Some(0)).is_err());
    let fresh = db.preview_folder(Some(id), &folder, 3, || false).unwrap();
    db.add_game("Owner", folder.to_str().unwrap(), "renamed.exe")
        .unwrap();
    assert!(db.apply_folder(&fresh, Some(0)).is_err());
    assert!(db.preview_folder(Some(id), &folder, 3, || false).is_err());
    assert_eq!(db.launch_options(id).unwrap().folder, old.to_str().unwrap());
}

#[test]
fn empty_folder_can_be_registered_then_repaired_with_the_launch_editor() {
    let root = tempfile::tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let folder = root.path().join("Empty");
    fs::create_dir(&folder).unwrap();
    assert!(
        db.preview_folder(None, Path::new("relative"), 3, || false)
            .is_err()
    );
    assert!(db.preview_folder(None, &folder, 3, || true).is_err());
    let plan = db.preview_folder(None, &folder, 3, || false).unwrap();
    assert!(plan.candidates.is_empty());
    let id = db.apply_folder(&plan, None).unwrap();
    assert!(db.snapshot().unwrap().games[0].exe.is_none());
    add(&folder, "new.exe", b"demo");
    let mut opts = db.launch_options(id).unwrap();
    opts.exe = "new.exe".into();
    db.set_launch_options(id, &opts).unwrap();
    assert_eq!(db.launch_options(id).unwrap().exe, "new.exe");
}
