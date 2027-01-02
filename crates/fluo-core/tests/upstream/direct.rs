//! The in-place path never goes through a .fluobackup manifest. Use only
//! synthetic profiles beside the extracted reference, never a user's folders.
use super::{build_reference, reference};
use fluo_core::{Library, Settings};
use rusqlite::{Connection, OpenFlags, types::Value};
use std::{collections::BTreeMap, fs, path::Path};

const PAYLOADS: [&str; 3] = ["settings.json", "Covers/1.png", "Screenshots/1/旅.png"];
type Tables = BTreeMap<String, Vec<Vec<Value>>>;

fn reader(root: &Path) -> Connection {
    Connection::open_with_flags(root.join("library.db"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn contents(root: &Path) -> Tables {
    let c = reader(root);
    let mut result = BTreeMap::new();
    for table in [
        "app_meta",
        "collections",
        "collection_games",
        "games",
        "screenshots",
        "sessions",
        "translations",
        "upscale_profiles",
        "vn_meta",
        "vndb_sync_log",
        "vndb_sync_state",
    ] {
        let mut stmt = c
            .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
            .unwrap();
        let columns = stmt.column_count();
        let rows = stmt
            .query_map([], |row| {
                (0..columns)
                    .map(|i| row.get::<_, Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        result.insert(table.to_owned(), rows);
    }
    result
}

fn snapshot(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    reader(from)
        .backup(
            rusqlite::MAIN_DB,
            to.join("library.db"),
            rusqlite::backup::NO_PROGRESS,
        )
        .unwrap();
    for name in PAYLOADS {
        let dest = to.join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let expected = fs::read(from.join(name)).unwrap();
        fs::write(&dest, &expected).unwrap();
        assert_eq!(fs::read(dest).unwrap(), expected);
    }
    Library::preflight(to).unwrap();
    assert_eq!(contents(from), contents(to));
}

#[test]
#[ignore = "requires full Git history, Windows x64, PowerShell 7, .NET 8 SDK and NuGet"]
fn upstream_171_direct_profile_and_rollback() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    build_reference(dir);
    reference(dir, "Seed");
    let source = dir.join("Тест Seed 旅");
    let saved = dir.join("Резерв 旅");
    let live = dir.join("Тест ReadRust 旅");
    let rollback = dir.join("Тест Rollback 旅");
    // Make a committed edit that a plain copy of library.db would miss.
    let writer = Connection::open(source.join("library.db")).unwrap();
    writer
        .execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        INSERT INTO app_meta(key,value) VALUES ('direct-wal', 'Последняя запись');",
        )
        .unwrap();
    assert!(source.join("library.db-wal").metadata().unwrap().len() > 0);
    snapshot(&source, &saved);
    drop(writer);
    let original = contents(&saved);
    assert!(
        original["app_meta"]
            .iter()
            .any(|r| r[1] == Value::Text("Последняя запись".into()))
    );
    let original_settings = fs::read(saved.join("settings.json")).unwrap();
    snapshot(&saved, &live);
    let before = Library::inspect(&live).unwrap().snapshot().unwrap();
    assert_eq!(before.games.len(), 1);
    let game = &before.games[0];
    assert_eq!(game.notes.as_deref(), Some("До перехода"));
    assert_eq!(before.collections[0].games, [game.id]);
    assert_eq!(before.sessions[0].lines_read, 3);
    assert_eq!(contents(&live), original);
    let patch = serde_json::from_value(serde_json::json!({
        "notes": {"before":"До перехода","after":"Правка Rust 旅"}
    }))
    .unwrap();
    assert!(
        Library::open(&live)
            .unwrap()
            .patch_game(game.id, &patch)
            .unwrap()
    );
    let mut settings = Settings::load(&live).unwrap();
    settings.set_appearance("Lagoon", Some(true)).unwrap();
    settings.save(&live).unwrap();
    reference(dir, "ReadRust");
    let after = Library::inspect(&live).unwrap().snapshot().unwrap();
    assert_eq!(after.games[0].notes.as_deref(), Some("Ответ Fluo.Core"));
    assert_eq!(Settings::load(&live).unwrap().appearance().theme, "Iris");
    assert_eq!(
        contents(&live)["vndb_sync_state"],
        original["vndb_sync_state"]
    );

    // Reject a damaged copy, retaining it and the edited one for comparison.
    let failed = dir.join("Несовместимая копия");
    snapshot(&live, &failed);
    Connection::open(failed.join("library.db"))
        .unwrap()
        .execute_batch("ALTER TABLE vndb_sync_state DROP COLUMN server_value")
        .unwrap();
    assert!(Library::preflight(&failed).is_err());
    snapshot(&saved, &rollback);
    reference(dir, "Rollback");
    assert_eq!(contents(&rollback), original);
    for root in [&saved, &source] {
        assert_eq!(contents(root), original);
        assert_eq!(
            fs::read(root.join("settings.json")).unwrap(),
            original_settings
        );
    }
    assert!(failed.join("library.db").exists());
    assert_ne!(contents(&live), original);
}
