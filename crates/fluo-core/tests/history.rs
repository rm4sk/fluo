use fluo_core::{Library, Settings};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::Path;

const STEPS: [&str; 6] = [
    include_str!("../migrations/1.sql"),
    include_str!("../migrations/2.sql"),
    include_str!("../migrations/3.sql"),
    include_str!("../migrations/4.sql"),
    include_str!("../migrations/5.sql"),
    include_str!("../migrations/6.sql"),
];

fn legacy(root: &Path, schema: usize) -> Connection {
    let c = Connection::open(root.join("library.db")).unwrap();
    c.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; PRAGMA foreign_keys=ON;",
    )
    .unwrap();
    for sql in STEPS.iter().take(schema) {
        c.execute_batch(sql).unwrap();
    }
    c.pragma_update(None, "user_version", schema as i64)
        .unwrap();
    c.execute_batch("
    INSERT INTO games(id,title,notes,folder_path,folder_key,exe_path,date_added_utc,total_seconds,favorite,upscale_profile_id)
    VALUES(17,'Лето 旅','Заметка','D:\\Games\\Test','sample','test.exe','2021-08-03T10:00:00Z',111,1,77);
    INSERT INTO collections(id,name) VALUES(8,'Классика');
    INSERT INTO collection_games(collection_id,game_id) VALUES(8,17);
    INSERT INTO sessions(id,game_id,start_utc,end_utc,duration_seconds,last_heartbeat_utc,state)
    VALUES(9,17,'2022-10-10T12:15:00Z','2022-10-10T12:16:51Z',111,'2022-10-10T12:16:51Z',1);
    INSERT INTO screenshots(id,game_id,file_path,created_utc,added_utc) VALUES (19,17,'@Screenshots/17/image.png','2021-01-02','2021-01-02');
    INSERT INTO upscale_profiles(id,name,game_id,json) VALUES(77,'Игра',17,'{\"Algorithm\":\"bilinear\",\"Extensions\":1}');
    ").unwrap();
    if schema >= 2 {
        c.execute("UPDATE games SET vndb_notes='Сохранить'", [])
            .unwrap();
    }
    if schema >= 3 {
        c.execute("UPDATE games SET locale_method=2", []).unwrap();
    }
    if schema >= 4 {
        c.execute("UPDATE games SET steam_app_id=1234", []).unwrap();
    }
    if schema >= 5 {
        c.execute("UPDATE games SET translator='Перевод'", [])
            .unwrap();
    }
    if schema >= 6 {
        c.execute("UPDATE sessions SET chars_read=48,lines_read=9", [])
            .unwrap();
    }
    c
}

fn read_version(c: &Connection) -> usize {
    c.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
        .unwrap() as usize
}

#[test]
fn migrate_each_source_schema_with_committed_wal_frames_and_related_records() {
    for v in 1..=6 {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let writer = legacy(root, v);
        let db = Library::open(root).unwrap();
        assert_eq!(read_version(&writer), 6);
        let data = db.snapshot().unwrap();
        assert_eq!(data.games.len(), 1);
        assert!(data.games[0].favorite);
        assert_eq!(data.games[0].title, "Лето 旅");
        assert_eq!(data.games[0].notes.as_deref(), Some("Заметка"));
        assert_eq!(data.games[0].steam_id, (v >= 4).then_some(1234));
        assert_eq!(data.collections[0].games, [17]);
        assert_eq!(data.sessions[0].seconds, 111);
        assert_eq!(data.sessions[0].chars_read, if v == 6 { 48 } else { 0 });
        assert_eq!(db.screenshots(17).unwrap()[0].id, 19);
        assert_eq!(
            db.game_scaling(&Settings::load(root).unwrap(), 17)
                .unwrap()
                .algorithm,
            "bilinear"
        );
        assert_eq!(
            writer
                .query_row(
                    "SELECT vndb_notes,locale_method,translator FROM games WHERE id=17",
                    [],
                    |r| Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<String>>(2)?
                    ))
                )
                .unwrap(),
            (
                (v >= 2).then(|| "Сохранить".into()),
                if v >= 3 { 2 } else { 0 },
                (v >= 5).then(|| "Перевод".into())
            )
        );
        assert!(
            !writer
                .prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap()
        );
        let backup = root.join(format!("library.db.v{v}.bak"));
        if v < 6 {
            let original =
                Connection::open_with_flags(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(read_version(&original), v);
            assert_eq!(
                original
                    .query_row("SELECT notes FROM games WHERE id=17", [], |r| r
                        .get::<_, String>(0))
                    .unwrap(),
                "Заметка"
            );
        } else {
            assert!(!backup.exists());
        }
        assert_eq!(
            Library::open(root)
                .unwrap()
                .snapshot()
                .unwrap()
                .profiles
                .len(),
            4
        );
    }
}

#[test]
fn interrupted_upgrade_retains_old_snapshot_and_can_retry_with_new_writes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let writer = legacy(root, 2);
    let previous = root.join("library.db.v2.bak");
    writer
        .backup(rusqlite::MAIN_DB, &previous, rusqlite::backup::NO_PROGRESS)
        .unwrap();
    let original = fs::read(&previous).unwrap();
    writer
        .execute("UPDATE games SET notes='Новая заметка' WHERE id=17", [])
        .unwrap();
    let db = Library::open(root).unwrap();
    assert_eq!(
        db.snapshot().unwrap().games[0].notes.as_deref(),
        Some("Новая заметка")
    );
    assert_eq!(fs::read(&previous).unwrap(), original);
    let copy = Connection::open_with_flags(
        root.join("library.db.v2.1.bak"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(read_version(&copy), 2);
    assert_eq!(
        copy.query_row("SELECT notes FROM games WHERE id=17", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "Новая заметка"
    );
}

#[test]
fn broken_upgrade_rolls_back_all_changes_without_accumulating_archives() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let writer = legacy(root, 1);
    writer
        .execute("ALTER TABLE games ADD COLUMN translator TEXT", [])
        .unwrap();
    for _ in 0..2 {
        assert!(Library::open(root).is_err());
        assert_eq!(read_version(&writer), 1);
        assert!(writer.prepare("SELECT vndb_notes FROM games").is_err());
        assert_eq!(
            writer
                .query_row("SELECT notes FROM games WHERE id=17", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            "Заметка"
        );
    }
    assert!(!root.join("library.db.v1.bak").exists());
    assert!(!root.join("library.db.v1.1.bak").exists());
}

#[test]
fn rejects_partial_database_even_when_the_version_and_game_list_are_valid() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let writer = legacy(root, 6);
    writer.execute_batch("DROP TABLE translations").unwrap();
    let archive = root.join("incomplete.fluobackup");
    assert!(fluo_core::backup::create(root, &archive, true).is_err());
    assert!(!archive.exists());
    assert_eq!(read_version(&writer), 6);
}

#[test]
fn startup_preflight_preserves_live_wal_and_every_legacy_schema() {
    for v in 1..=STEPS.len() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let writer = legacy(root, v);
        let path = root.join("library.db-wal");
        let before = fs::read(&path).unwrap();
        assert!(!before.is_empty());
        Library::preflight(root).unwrap();
        assert_eq!(fs::read(path).unwrap(), before);
        assert_eq!(read_version(&writer), v);
        assert!(!root.join(format!("library.db.v{v}.bak")).exists());
    }
}

#[test]
fn incomplete_or_inconsistent_profiles_cannot_replace_the_last_working_copy() {
    for change in [
        "DROP TABLE app_meta; CREATE TABLE app_meta(key TEXT, value TEXT)",
        "ALTER TABLE vndb_sync_state DROP COLUMN server_value",
        "PRAGMA foreign_keys=OFF; INSERT INTO collection_games(collection_id,game_id) VALUES(801,802)",
        "PRAGMA user_version=7",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let writer = legacy(root, 6);
        writer.execute_batch(change).unwrap();
        drop(writer);
        let path = root.join("library.db");
        let original = fs::read(&path).unwrap();
        assert!(Library::preflight(root).is_err(), "{change}");
        let archive = root.join("unsafe.fluobackup");
        assert!(
            fluo_core::backup::create(root, &archive, true).is_err(),
            "{change}"
        );
        assert!(!archive.exists());
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn new_profile_is_allowed_but_a_missing_database_with_sidecars_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    Library::preflight(root).unwrap();
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    for name in ["library.db-wal", "library.db-shm", "library.db-journal"] {
        let path = root.join(name);
        fs::write(&path, b"preserve").unwrap();
        assert!(Library::preflight(root).is_err());
        assert!(!root.join("library.db").exists());
        assert_eq!(fs::read(&path).unwrap(), b"preserve");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn extra_columns_and_tables_do_not_block_the_original_profile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let writer = legacy(root, 6);
    writer
        .execute_batch(
            "ALTER TABLE games ADD COLUMN custom_note TEXT; CREATE TABLE extra(key TEXT);",
        )
        .unwrap();
    Library::preflight(root).unwrap();
}
