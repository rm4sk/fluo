use fluo_core::{Library, Session, SessionScope};
use rusqlite::Connection;
use tempfile::tempdir;
fn row(db: &Library, id: i64) -> Session {
    db.snapshot()
        .unwrap()
        .sessions
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}
fn complete(db: &mut Library, game: i64, seconds: i64, chars: i64, recovered: bool) -> i64 {
    let id = db.start_session(game, "test.exe").unwrap();
    db.finish_session(id, seconds, chars, 3, recovered).unwrap();
    id
}

#[test]
fn game_summary_uses_persisted_last_duration_even_during_another_session() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = db.add_game("A", r"C:\Lab\a", "demo.exe").unwrap();
    let summary = |db: &Library, scope| {
        let view = db.snapshot_for(false, scope).unwrap();
        let item = serde_json::to_value(&view.games[0]).unwrap();
        (
            item["last_played"].clone(),
            item["last_session_seconds"].as_i64(),
        )
    };
    assert_eq!(
        summary(&db, SessionScope::None),
        (serde_json::Value::Null, Some(0))
    );
    let previous = complete(&mut db, game, 125, 10, false);
    let latest = db.start_session(game, "live.exe").unwrap();
    let current_start = serde_json::json!(row(&db, latest).start);
    assert_eq!(
        summary(&db, SessionScope::Game(game)),
        (current_start.clone(), Some(125))
    );
    db.finish_session(latest, 73, 2, 1, true).unwrap();
    assert_eq!(summary(&db, SessionScope::All), (current_start, Some(73)));
    db.remove_session(&row(&db, latest)).unwrap();
    assert_eq!(
        summary(&db, SessionScope::None),
        (serde_json::json!(row(&db, previous).start), Some(125))
    );
    db.remove_session(&row(&db, previous)).unwrap();
    assert_eq!(
        summary(&db, SessionScope::Game(game)),
        (serde_json::Value::Null, Some(0))
    );
}

#[test]
fn scoped_history_preserves_totals_and_exact_session_order() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let a = db.add_game("A", r"C:\Lab\a", "demo.exe").unwrap();
    let b = db.add_game("B", r"C:\Lab\b", "demo.exe").unwrap();
    complete(&mut db, a, 60, 120, false);
    complete(&mut db, b, 240, 560, true);
    db.start_session(a, "live.exe").unwrap();
    let full = db.snapshot().unwrap();
    let catalog = db.snapshot_for(false, SessionScope::None).unwrap();
    assert!(catalog.sessions.is_empty());
    assert_eq!(
        serde_json::to_value(&catalog.games).unwrap(),
        serde_json::to_value(&full.games).unwrap()
    );
    for (game, count) in [(a, 2), (b, 1), (b + 1, 0)] {
        let detail = db.snapshot_for(false, SessionScope::Game(game)).unwrap();
        let rows: Vec<_> = full.sessions.iter().filter(|s| s.game_id == game).collect();
        assert_eq!(detail.sessions.len(), count);
        assert_eq!(
            serde_json::to_value(detail.sessions).unwrap(),
            serde_json::to_value(rows).unwrap()
        );
    }
    let stats = db.snapshot_for(false, SessionScope::All).unwrap();
    assert_eq!(stats.sessions.len(), 3);
    assert_eq!(
        serde_json::to_value(stats).unwrap(),
        serde_json::to_value(full).unwrap()
    );
}

#[test]
fn catalog_does_not_decode_history_before_it_is_requested() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let a = db.add_game("A", r"C:\Lab\a", "demo.exe").unwrap();
    let b = db.add_game("B", r"C:\Lab\b", "demo.exe").unwrap();
    complete(&mut db, b, 120, 99, false);
    Connection::open(dir.path().join("library.db"))
        .unwrap()
        .execute("UPDATE sessions SET lines_read='unreadable'", [])
        .unwrap();
    assert!(
        db.snapshot_for(false, SessionScope::None)
            .unwrap()
            .sessions
            .is_empty()
    );
    assert!(
        db.snapshot_for(false, SessionScope::Game(a))
            .unwrap()
            .sessions
            .is_empty()
    );
    assert!(db.snapshot_for(false, SessionScope::Game(b)).is_err());
    assert!(db.snapshot().is_err());
}
fn totals(conn: &Connection, game: i64) -> (i64, i64, i64, i64, Option<String>) {
    conn.query_row("SELECT total_seconds,total_chars_read,last_session_seconds,last_session_chars,last_played_utc FROM games WHERE id=?1",[game],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap()
}
#[test]
fn remove_completed_session_rebuilds_reading_and_time_including_empty_history() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let a = db.add_game("A", r"Z:\Fake", "test.exe").unwrap();
    let b = db.add_game("B", r"Z:\Test", "test.exe").unwrap();
    let first = complete(&mut db, a, 120, 9, false);
    let middle = complete(&mut db, a, 10, 60, false);
    let last = complete(&mut db, a, 90, 120, true);
    let other = complete(&mut db, b, 900, 6, false);
    let check = Connection::open(dir.path().join("library.db")).unwrap();
    let keep = totals(&check, b);
    let original = row(&db, first);
    let recovered = row(&db, last);
    let selected = row(&db, middle);
    db.remove_session(&selected).unwrap();
    assert_eq!(
        totals(&check, a),
        (210, 129, 90, 120, Some(recovered.start.clone()))
    );
    assert!(db.remove_session(&selected).is_err());
    db.remove_session(&recovered).unwrap();
    assert_eq!(
        totals(&check, a),
        (120, 9, 120, 9, Some(original.start.clone()))
    );
    db.remove_session(&original).unwrap();
    assert_eq!(totals(&check, a), (0, 0, 0, 0, None));
    assert_eq!(totals(&check, b), keep);
    assert_eq!(db.snapshot().unwrap().sessions[0].id, other);
}

#[test]
fn rejects_stale_rows_other_games_and_active_play_and_rolls_back_on_recalculation_failure() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = db.add_game("A", r"Z:\Fake", "test.exe").unwrap();
    let completed = complete(&mut db, game, 20, 2, false);
    let old = row(&db, completed);
    let live = db.start_session(game, "test.exe").unwrap();
    assert!(db.remove_session(&row(&db, live)).is_err());
    assert!(db.remove_session(&old).is_err());
    db.cancel_start(live).unwrap();
    let mut wrong = row(&db, completed);
    wrong.game_id += 1;
    assert!(db.remove_session(&wrong).is_err());
    let check = Connection::open(dir.path().join("library.db")).unwrap();
    check
        .execute("UPDATE sessions SET lines_read=12", [])
        .unwrap();
    assert!(db.remove_session(&old).is_err());
    let changed = row(&db, completed);
    check.execute_batch("CREATE TRIGGER reject_update BEFORE UPDATE OF total_seconds ON games BEGIN SELECT RAISE(ABORT,'busy'); END").unwrap();
    assert!(db.remove_session(&changed).is_err());
    assert_eq!(row(&db, completed).lines_read, 12);
    assert_eq!(totals(&check, game).0, 20);
}
