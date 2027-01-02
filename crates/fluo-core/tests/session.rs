use fluo_core::{Library, Settings};
use std::fs;
use tempfile::tempdir;

#[test]
fn game_and_collection_survive_reopening() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let id = db.add_game("Лето 旅", r"C:\Games\夏", "demo.exe").unwrap();
    assert!(
        db.add_game("duplicate", r"c:\games\夏\", "demo.exe")
            .is_err()
    );
    db.edit_game(
        id,
        &fluo_core::GameEdit {
            status: 3,
            favorite: true,
            notes: "Текст".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let list = db.create_collection("Мои игры").unwrap();
    db.set_member(list, id, true).unwrap();
    db.set_member(list, id, true).unwrap();
    drop(db);
    let s = Library::inspect(d.path()).unwrap().snapshot().unwrap();
    assert_eq!(s.collections[0].games, vec![id]);
    assert_eq!(s.games[0].notes.as_deref(), Some("Текст"));
    assert_eq!(s.games[0].status, 3);
}

#[test]
fn session_heartbeat_survives_reopen_and_completion_counts_only_once() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let id = db.add_game("Test", "C:\\Demo", "demo.exe").unwrap();
    let session = db.start_session(id, "demo.exe").unwrap();
    assert!(db.start_session(id, "demo.exe").is_err());
    db.heartbeat(session, 54, 23, 2).unwrap();
    drop(db);
    let mut db = Library::open(d.path()).unwrap();
    let s = db.snapshot().unwrap();
    assert_eq!((s.sessions[0].seconds, s.sessions[0].lines_read), (54, 2));
    db.finish_session(session, 60, 31, 3, false).unwrap();
    assert!(db.finish_session(session, 99, 10, 1, false).is_err());
    assert!(db.heartbeat(session, 80, 23, 2).is_err());
    let session = db.start_session(id, "demo.exe").unwrap();
    db.finish_session(session, 120, 55, 7, true).unwrap();
    let s = db.snapshot().unwrap();
    assert_eq!((s.games[0].total_seconds, s.games[0].chars_read), (180, 86));
    assert_eq!(s.sessions[0].state, 2);
}

#[test]
fn invalid_exe_or_missing_game_cannot_create_a_session() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    assert!(db.add_game("Test", r"C:\Demo", r"..\other.exe").is_err());
    assert!(db.start_session(99, "demo.exe").is_err());
    assert!(db.snapshot().unwrap().sessions.is_empty());
}

#[test]
fn legacy_theme_aliases_keep_original_light_or_dark_appearance() {
    let d = tempdir().unwrap();
    for (old, new) in [
        ("DiscordLight", "Light"),
        ("DiscordOnyx", "Amoled"),
        ("Sakura", "Iris"),
        ("Sunset", "Dark"),
    ] {
        fs::write(
            d.path().join("settings.json"),
            format!(r#"{{"Theme":"{old}"}}"#),
        )
        .unwrap();
        assert_eq!(Settings::load(d.path()).unwrap().appearance().theme, new);
    }
}

#[test]
fn v5_migration_keeps_original_snapshot_and_adds_reading_fields() {
    let d = tempdir().unwrap();
    let db = rusqlite::Connection::open(d.path().join("library.db")).unwrap();
    for sql in [
        include_str!("../migrations/1.sql"),
        include_str!("../migrations/2.sql"),
        include_str!("../migrations/3.sql"),
        include_str!("../migrations/4.sql"),
        include_str!("../migrations/5.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.execute_batch("pragma user_version=5; INSERT INTO games(title,folder_path,folder_key,date_added_utc) VALUES('Demo','a','a','2020-01-01');").unwrap();
    drop(db);
    let s = Library::open(d.path()).unwrap().snapshot().unwrap();
    assert_eq!(s.games[0].chars_read, 0);
    let original = rusqlite::Connection::open_with_flags(
        d.path().join("library.db.v5.bak"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(
        original
            .query_row("pragma user_version", [], |row| row.get::<_, u32>(0))
            .unwrap(),
        5
    );
}
