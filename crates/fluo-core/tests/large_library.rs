//! Run with cargo test -p fluo-core --test large_library -- --ignored --nocapture
use fluo_core::{Library, SessionScope, Settings, backup};
use rusqlite::Connection;
use std::fs;
use std::time::Instant;

fn large_fixture(dir: &std::path::Path) -> (Library, Connection) {
    let db = Library::open(dir).unwrap();
    let writer = Connection::open(dir.join("library.db")).unwrap();
    let mut settings = Settings::load(dir).unwrap();
    settings.set_appearance("Peony", Some(false)).unwrap();
    settings.save(dir).unwrap();
    // Keep an uncommitted edit open during the backup and commit before restoring.
    writer.execute_batch("
 PRAGMA foreign_keys=ON; PRAGMA wal_autocheckpoint=0;
 BEGIN IMMEDIATE;
 WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<5000)
 INSERT INTO games(id,title,notes,folder_path,folder_key,date_added_utc,total_seconds,total_chars_read)
 SELECT i,'Игра 旅 '||i,'Заметка '||i,'Z:/Test/'||i,'key'||i,'2025-01-01T10:00:00Z',300,420 FROM n;
 WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10)
 INSERT INTO sessions(game_id,start_utc,end_utc,duration_seconds,last_heartbeat_utc,state,chars_read,lines_read)
 SELECT id,'2025-01-01T12:00:00Z','2025-01-01T12:00:30Z',30,'2025-01-01T12:00:30Z',1,42,3 FROM games CROSS JOIN n;
 INSERT INTO collections(id,name) SELECT id,'Коллекция '||id FROM games WHERE id<=50;
 INSERT INTO collection_games(collection_id,game_id) SELECT 1+(id-1)%50,id FROM games;
 COMMIT;
 BEGIN IMMEDIATE;
 UPDATE games SET notes='Не подтверждено' WHERE id=5000;
 ").unwrap();
    (db, writer)
}

#[test]
#[ignore = "large SQLite and archive exercise in isolated temporary directories"]
fn large_library_wal_snapshot_with_active_writer() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let (db, writer) = large_fixture(dir);
    assert!(dir.join("library.db-wal").metadata().unwrap().len() > 100_000);
    let check = Instant::now();
    Library::preflight(dir).unwrap();
    println!(
        "read-only startup checks with active writer: {:?}",
        check.elapsed()
    );
    let original = db.snapshot().unwrap();
    assert_eq!(
        (
            original.games.len(),
            original.sessions.len(),
            original.collections.len()
        ),
        (5000, 50000, 50)
    );
    let archive = dir.join("large.fluobackup");
    let now = Instant::now();
    let report = backup::create(dir, &archive, true).unwrap();
    println!(
        "created {} bytes from {} bytes in {:?}",
        fs::metadata(&archive).unwrap().len(),
        report.bytes,
        now.elapsed()
    );
    writer.execute_batch("COMMIT").unwrap();
    assert_eq!(report.games, 5000);
    let stage = backup::stage(&archive, dir).unwrap();
    let view = Library::inspect(stage.path()).unwrap().snapshot().unwrap();
    assert_eq!(
        view.games
            .iter()
            .find(|g| g.id == 5000)
            .unwrap()
            .notes
            .as_deref(),
        Some("Заметка 5000")
    );
    assert_eq!(
        Settings::load(stage.path()).unwrap().appearance().theme,
        "Peony"
    );
    assert_eq!(
        view.collections
            .iter()
            .map(|c| c.games.len())
            .sum::<usize>(),
        5000
    );
    let expected = serde_json::to_vec(&original).unwrap();
    let actual = serde_json::to_vec(&view).unwrap();
    assert!(actual == expected, "restored snapshot differs");
    println!(
        "verified {} serialized bytes in {:?}",
        actual.len(),
        now.elapsed()
    );
}

// Compare just the nested library field on identical data. This includes dropping
// the temporary JSON tree, but excludes SQLite, transport and the WebView.
#[test]
#[ignore = "run separately with --release --ignored --nocapture for timings"]
fn large_library_wire_format() {
    let root = tempfile::tempdir().unwrap();
    let (db, _writer) = large_fixture(root.path());
    let data = db.snapshot().unwrap();
    assert_eq!((data.games.len(), data.sessions.len()), (5000, 50000));
    let full = serde_json::to_vec(&data).unwrap().len();
    let options = Settings::load(root.path()).unwrap().stats_options();
    let report = db.statistics(&options).unwrap();
    let report_bytes = serde_json::to_vec(&report).unwrap().len();
    let activity = &serde_json::to_value(report).unwrap()["activity"];
    assert_eq!(activity["count"], 50000);
    assert_eq!(activity["average_seconds"], 30);
    assert!(report_bytes < 2048);
    println!("Statistics {report_bytes} bytes for 50000 sessions");
    for (scope, count) in [(SessionScope::None, 0), (SessionScope::Game(2500), 10)] {
        let part = db.snapshot_for(false, scope).unwrap();
        assert_eq!(part.sessions.len(), count);
        assert!(part.sessions.iter().all(|row| row.game_id == 2500));
        let partial = serde_json::to_vec(&part).unwrap().len();
        assert!(partial < full);
        println!("{scope:?} {partial} bytes vs all {full} bytes");
        let catalog = |snapshot: &fluo_core::Snapshot| {
            serde_json::to_vec(&(&snapshot.games, &snapshot.profiles, &snapshot.collections))
                .unwrap()
        };
        assert!(catalog(&data) == catalog(&part));
    }
    let encode = |tree: bool| {
        if tree {
            serde_json::to_string(&serde_json::to_value(&data).unwrap()).unwrap()
        } else {
            serde_json::to_string(&data).unwrap()
        }
    };
    let parse = |s: String| serde_json::from_str::<serde_json::Value>(&s).unwrap();
    assert_eq!(parse(encode(true)), parse(encode(false)));
    let measure = |tree| {
        let start = Instant::now();
        let body = std::hint::black_box(encode(tree));
        (start.elapsed().as_micros(), body.len())
    };
    for pair in 0..5 {
        let first = measure(pair % 2 == 0);
        let second = measure(pair % 2 != 0);
        let (tree, direct) = if pair % 2 == 0 {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(tree.1, direct.1);
        println!(
            "wire {} bytes, tree {} us, direct {} us",
            tree.1, tree.0, direct.0
        );
    }
}
