use fluo_core::{
    Library, Settings,
    vndb::{
        account::{self, Identity},
        sync::{self, Choice, Field, SyncReset},
    },
};
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use tempfile::{TempDir, tempdir};

fn setup() -> (TempDir, Connection, Library, sync::List) {
    let d = tempdir().unwrap();
    let r = d.path();
    let mut db = Library::open(r).unwrap();
    let id = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    let who = Identity::parse(
        &json!({"id":"u52","username":"Sample","permissions":["listread","listwrite"]}),
    )
    .unwrap();
    account::remember(r, &who, b"opaque").unwrap();
    let sql = Connection::open(r.join("library.db")).unwrap();
    sql.execute("UPDATE games SET vndb_id='v2',status=1,user_rating=6.7,notes='private note',user_review='personal',vndb_notes='old',total_seconds=3870 WHERE id=?1",[id]).unwrap();
    let server = remote("new", 87);
    (d, sql, db, server)
}
fn remote(notes: &str, vote: i32) -> sync::List {
    sync::fetch("u52", None, |_| {
        Ok(json!({"more":false,"results":[{
            "id":"v2","labels":[{"id":2},{"id":11}],"vote":vote,"notes":notes
        }]}))
    })
    .unwrap()
}
fn count(sql: &Connection, query: &str) -> i64 {
    sql.query_row(query, [], |r| r.get(0)).unwrap()
}

#[test]
fn editing_a_note_checks_the_original_text_and_keeps_private_fields_separate() {
    let (_d, sql, mut db, _) = setup();
    let original = db.vn_notes(1, "v2").unwrap();
    sql.execute("UPDATE games SET vndb_notes='newer'", [])
        .unwrap();
    let draft = "  текст\r\n\tsecond line  ";
    assert_eq!(
        db.edit_vn_notes(1, "v2", &original, draft)
            .unwrap()
            .as_deref(),
        Some("newer")
    );
    assert_eq!(db.vn_notes(1, "v2").unwrap(), "newer");
    assert!(db.edit_vn_notes(1, "v2", "newer", draft).unwrap().is_none());
    let stored = db.vn_notes(1, "v2").unwrap();
    assert_eq!(stored, "  текст\n\tsecond line  ");
    assert!(
        db.edit_vn_notes(1, "v2", &stored, " \n\t")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE vndb_notes IS NULL
        AND notes='private note' AND user_review='personal'"
        ),
        1
    );
    assert_eq!(
        db.edit_vn_notes(1, "v2", &stored, draft)
            .unwrap()
            .as_deref(),
        Some("")
    );
    assert!(db.edit_vn_notes(1, "v2", "", "ok").unwrap().is_none());
    assert!(db.edit_vn_notes(1, "v2", "ok", &"а".repeat(10001)).is_err());
    assert!(db.edit_vn_notes(1, "v2", "ok", "a\0b").is_err());
    assert_eq!(db.vn_notes(1, "v2").unwrap(), "ok");
}

#[test]
fn game_sync_summary_exposes_only_field_states_for_the_current_link() {
    let (d, sql, db, _) = setup();
    let before = db.vn_sync_summary(1, "v2").unwrap();
    assert_eq!(
        before,
        json!({"removed":false,"last":null,
        "fields":{"status":"unknown","vote":"unknown","notes":"unknown"}})
    );
    assert!(db.vn_sync_summary(1, "v3").is_err());
    assert!(db.vn_sync_summary(9, "v2").is_err());
    sql.execute_batch(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,server_value,
            server_known,synced_utc,pending,last_error,conflict_kind) VALUES
        (1,'status','v2','1','1',1,'2026-02-02T00:00:00+05:00',0,NULL,NULL),
        (1,'vote','v2','67','87',1,'2026-02-01T22:00:00Z',1,'private error',NULL),
        (1,'notes','v2','local note','remote note',1,'invalid timestamp',1,'error','incoming'),
        (1,'future','v2','unknown','unknown',1,'2030-01-01T00:00:00Z',0,NULL,NULL);",
    )
    .unwrap();
    let saved = Library::inspect(d.path())
        .unwrap()
        .vn_sync_summary(1, "v2")
        .unwrap();
    assert_eq!(
        saved,
        json!({"removed":false,"last":"2026-02-01T22:00:00Z",
        "fields":{"status":"synced","vote":"failed","notes":"conflict"}})
    );
    sql.execute_batch(
        "UPDATE vndb_sync_state SET last_error=NULL WHERE field='vote';
         UPDATE vndb_sync_state SET vndb_id='v9' WHERE field='status';",
    )
    .unwrap();
    let changed = db.vn_sync_summary(1, "v2").unwrap();
    assert_eq!(changed["fields"]["status"], "unknown");
    assert_eq!(changed["fields"]["vote"], "pending");
    sql.execute(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value)
        VALUES(1,'entry','v2','removed')",
        [],
    )
    .unwrap();
    assert_eq!(
        db.vn_sync_summary(1, "v2").unwrap(),
        json!({"removed":true,"fields":{},"last":null})
    );
    sql.execute("UPDATE games SET vndb_id=NULL", []).unwrap();
    assert!(db.vn_sync_summary(1, "v2").is_err());
}

#[test]
fn game_activity_only_projects_recent_known_events_for_this_binding_and_account() {
    let (d, sql, db, _) = setup();
    assert!(db.vn_sync_activity(1, "v2").unwrap().is_empty());
    for i in 1..=12 {
        sql.execute(
            "INSERT INTO vndb_sync_log(time_utc,game_id,vndb_id,operation,result,message,fields)
            VALUES(?1,1,'v2','patch','ok','private note','private value')",
            [format!("2026-03-{i:02}T00:00:00Z")],
        )
        .unwrap();
    }
    sql.execute_batch(
        "INSERT INTO vndb_sync_log(time_utc,game_id,vndb_id,operation,result,message) VALUES
         ('2026-03-16T00:00:00Z',1,'v3','delete','ok','foreign vn'),
         ('2026-03-16T00:00:00Z',2,'v2','delete','ok','foreign game'),
         ('2026-03-16T00:00:00Z',1,'v2','future','ok','unknown operation'),
         ('2026-03-16T00:00:00Z',1,'v2','patch','private','unknown result'),
         ('not a date',1,'v2','patch','ok','malformed'),
         ('2026-03-17T00:00:00Z',1,'v2','add+patch','error','private reply');",
    )
    .unwrap();
    let list = Library::inspect(d.path())
        .unwrap()
        .vn_sync_activity(1, "v2")
        .unwrap();
    assert_eq!(list.len(), 8);
    assert_eq!(
        list[0],
        json!({"time":"2026-03-17T00:00:00Z","action":"add+patch","ok":false})
    );
    assert_eq!(
        list[7],
        json!({"time":"2026-03-06T00:00:00Z","action":"patch","ok":true})
    );
    assert!(!json!(list).to_string().contains("private"));
    assert!(db.vn_sync_activity(1, "v3").is_err());
    assert!(db.vn_sync_activity(2, "v2").is_err());
    account::disconnect(d.path(), true).unwrap();
    assert!(db.vn_sync_activity(1, "v2").unwrap().is_empty());
}

#[test]
fn list_removal_pauses_sends_until_confirmed_and_only_clears_the_current_entry() {
    let (d, sql, db, server) = setup();
    let root = d.path();
    sql.execute_batch(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,pending,attempts,last_error)
         VALUES(1,'vote','v2','67',1,2,'busy'),(1,'future','v2','keep',0,0,NULL);",
    )
    .unwrap();
    let previous = db.compare_list("u52", &server, false).unwrap();
    let settings = fs::read(root.join("settings.json")).unwrap();
    assert_eq!(
        sync::ListRemoval::title(root, "u52", 1, "v2").unwrap(),
        "Demo"
    );
    let pending = sync::ListRemoval::begin(root, "u52", 1, "v2").unwrap();
    assert!(sync::ListRemoval::title(root, "u52", 1, "v2").is_err());
    let summary = Library::inspect(root)
        .unwrap()
        .vn_sync_summary(1, "v2")
        .unwrap();
    assert_eq!(summary["unconfirmed"], true);
    assert!(db.sync_queue().unwrap().is_empty());
    assert!(
        db.compare_list("u52", &server, false)
            .unwrap()
            .items
            .is_empty()
    );
    assert!(previous.apply(root, &[Choice::Local; 3]).is_err());
    assert!(sync::ListRemoval::begin(root, "u52", 1, "v2").is_err());
    pending.refused().unwrap();
    assert_eq!(db.sync_queue().unwrap()[0].attempts, 2);
    assert_eq!(db.vn_sync_summary(1, "v2").unwrap()["removed"], false);
    let pending = sync::ListRemoval::begin(root, "u52", 1, "v2").unwrap();
    pending.confirmed().unwrap();
    assert_eq!(
        db.vn_sync_summary(1, "v2").unwrap(),
        json!({"removed":true,"fields":{},"last":null})
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state
      WHERE game_id=1 AND vndb_id='v2' AND server_known=1 AND pending=0 AND last_error IS NULL"
        ),
        4
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state WHERE field='future' AND local_value='keep'"
        ),
        1
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_log WHERE operation='delete' AND result='ok' AND game_id=1 AND vndb_id='v2'"
        ),
        1
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE status=1 AND user_rating=6.7
        AND notes='private note' AND user_review='personal' AND vndb_notes='old' AND vndb_id='v2'"
        ),
        1
    );
    assert_eq!(settings, fs::read(root.join("settings.json")).unwrap());
}

#[test]
fn failed_removal_commit_does_not_unpause_an_uncertain_entry() {
    let (d, sql, db, _) = setup();
    let pending = sync::ListRemoval::begin(d.path(), "u52", 1, "v2").unwrap();
    sql.execute_batch(
        "CREATE TRIGGER stop_delete BEFORE INSERT ON vndb_sync_log
        BEGIN SELECT RAISE(ABORT,'storage failed'); END;",
    )
    .unwrap();
    assert!(pending.confirmed().is_err());
    assert_eq!(db.vn_sync_summary(1, "v2").unwrap()["unconfirmed"], true);
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 1);
}

#[test]
fn list_removal_rejects_stale_links_duplicate_games_and_unverified_owners() {
    let (d, sql, mut db, _) = setup();
    let root = d.path();
    for (user, game, vn) in [
        ("u41", 1, "v2"),
        ("u52", 2, "v2"),
        ("u52", 1, "v3"),
        ("u52", 1, "v2/other"),
    ] {
        assert!(sync::ListRemoval::begin(root, user, game, vn).is_err());
    }
    let other = db.add_game("Second", r"Z:\Next", "other.exe").unwrap();
    sql.execute("UPDATE games SET vndb_id='v2' WHERE id=?1", [other])
        .unwrap();
    assert!(sync::ListRemoval::begin(root, "u52", 1, "v2").is_err());
    db.unlink_vn(other, "v2").unwrap();
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 0);
    let pending = sync::ListRemoval::begin(root, "u52", 1, "v2").unwrap();
    db.unlink_vn(1, "v2").unwrap();
    assert!(pending.confirmed().is_err());
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 0);
    sql.execute("UPDATE games SET vndb_id='v2' WHERE id=1", [])
        .unwrap();
    account::checked(root, None).unwrap();
    assert!(sync::ListRemoval::begin(root, "u52", 1, "v2").is_err());
}

#[test]
fn recheck_clears_only_known_fields_of_the_active_binding() {
    let (d, sql, mut db, _) = setup();
    let other = db.add_game("Second", r"Z:\Next", "other.exe").unwrap();
    sql.execute("UPDATE games SET vndb_id='v4' WHERE id=?1", [other])
        .unwrap();
    sql.execute_batch(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,pending)
         VALUES(1,'status','v2','1',0),(1,'vote','v2','67',1),
               (1,'notes','v3','not this binding',0),(1,'future','v2','keep',0),
               (2,'vote','v4','70',1);",
    )
    .unwrap();
    let settings = fs::read(d.path().join("settings.json")).unwrap();
    assert!(db.reset_vn_sync(1, "v3", SyncReset::Recheck).is_err());
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Resume).is_err());
    assert!(db.reset_vn_sync(2, "v2", SyncReset::Recheck).is_err());
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 5);
    db.reset_vn_sync(1, "v2", SyncReset::Recheck).unwrap();
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Recheck).is_err());
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 3);
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state
      WHERE game_id=2 OR field='future' OR vndb_id='v3'"
        ),
        3
    );
    assert_eq!(db.vn_notes(1, "v2").unwrap(), "old");
    assert_eq!(db.sync_queue().unwrap()[0].game, other);
    assert_eq!(settings, fs::read(d.path().join("settings.json")).unwrap());
}

#[test]
fn resuming_a_removed_game_discards_only_its_obsolete_sync_baseline() {
    let (d, sql, mut db, server) = setup();
    sql.execute_batch(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,pending)
         VALUES(1,'entry','v2','removed',0),(1,'vote','v2','67',1),
               (1,'notes','v2','old',0),(1,'future','v2','keep',0);
         CREATE TRIGGER fail_reset BEFORE DELETE ON vndb_sync_state
         WHEN OLD.field='vote' BEGIN SELECT RAISE(ABORT,'test rollback'); END;",
    )
    .unwrap();
    let settings = fs::read(d.path().join("settings.json")).unwrap();
    let stale = db.compare_list("u52", &server, false).unwrap();
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Recheck).is_err());
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Resume).is_err());
    sql.execute_batch("DROP TRIGGER fail_reset").unwrap();
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Recheck).is_err());
    assert!(db.reset_vn_sync(1, "v3", SyncReset::Resume).is_err());
    assert!(db.reset_vn_sync(2, "v2", SyncReset::Resume).is_err());
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 4);
    db.reset_vn_sync(1, "v2", SyncReset::Resume).unwrap();
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Resume).is_err());
    assert!(stale.apply(d.path(), &[]).is_err());
    assert_eq!(
        db.compare_list("u52", &server, false).unwrap().items.len(),
        3
    );
    assert!(db.sync_queue().unwrap().is_empty());
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state WHERE field='future'"
        ),
        1
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE status=1 AND user_rating=6.7
        AND notes='private note' AND user_review='personal' AND vndb_notes='old'"
        ),
        1
    );
    assert_eq!(settings, fs::read(d.path().join("settings.json")).unwrap());
}

#[test]
fn removed_entries_stay_out_of_review_and_invalidate_a_stale_plan() {
    let (d, sql, db, server) = setup();
    let before = db.compare_list("u52", &server, false).unwrap();
    assert_eq!(before.items.len(), 3);
    sql.execute_batch(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,pending)
         VALUES(1,'entry','v2','removed',0),(1,'vote','v2','67',1);",
    )
    .unwrap();
    let removed = db.compare_list("u52", &server, false).unwrap();
    assert!(removed.items.is_empty());
    assert_eq!(
        (removed.matched, removed.equal, removed.remote_only),
        (0, 0, 0)
    );
    assert!(db.sync_queue().unwrap().is_empty());
    assert!(before.apply(d.path(), &[Choice::Local; 3]).is_err());
    removed.apply(d.path(), &[]).unwrap();
    assert_eq!(count(&sql, "SELECT COUNT(*) FROM vndb_sync_state"), 2);
    assert_eq!(
        count(
            &sql,
            "SELECT pending FROM vndb_sync_state WHERE field='vote'"
        ),
        1
    );
    assert_eq!(count(&sql, "SELECT status FROM games"), 1);
    assert!(
        db.compare_list("u52", &sync::List::default(), false)
            .unwrap()
            .items
            .is_empty()
    );
}

#[test]
fn confirmation_saves_each_field_independently_and_takes_a_prechange_backup() {
    let (d, sql, _db, server) = setup();
    let root = d.path();
    let plan = Library::inspect(root)
        .unwrap()
        .compare_list("u52", &server, false)
        .unwrap();
    assert_eq!(plan.items.len(), 3);
    let summary = plan
        .apply(root, &[Choice::Server, Choice::Local, Choice::Later])
        .unwrap();
    assert_eq!((summary.imported, summary.queued, summary.held), (1, 1, 1));
    assert_eq!(count(&sql, "SELECT status FROM games"), 3);
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE vndb_notes='old' AND notes='private note' AND user_review='personal' AND user_rating=6.7"
        ),
        1
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state WHERE pending=1 AND field='vote' AND local_value='67' AND server_value='87'"
        ),
        1
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state WHERE field='notes' AND conflict_value='new' AND conflict_kind IS NOT NULL"
        ),
        1
    );
    assert_eq!(account::status(root).unwrap()["initial"], true);
    let copies = fs::read_dir(root.join("Backups"))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(copies.len(), 1);
    let before = Connection::open(copies[0].path()).unwrap();
    assert_eq!(count(&before, "SELECT status FROM games"), 1);
    assert_eq!(count(&before, "SELECT count(*) FROM vndb_sync_state"), 0);
    let mut reopened = Library::open(root).unwrap();
    let queue = reopened.sync_queue().unwrap();
    assert_eq!(queue.len(), 2);
    assert!(queue.iter().any(|i| i.field == Field::Vote && i.pending));
    let next = reopened
        .compare_list(
            "u52",
            &remote("Text\n\n[Fluo] Игровое время в лаунчере: 17 мин", 87),
            false,
        )
        .unwrap();
    next.apply(root, &[Choice::Local, Choice::Server]).unwrap();
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE vndb_notes='Text' AND notes='private note'"
        ),
        1
    );
    let mut settings = Settings::load(root).unwrap();
    assert!(!settings.sync_playtime(root));
    settings.set_sync_playtime(root, true).unwrap();
    assert!(Settings::load(root).unwrap().sync_playtime(root));
    assert!(
        reopened
            .edit_vn_notes(1, "v2", "Text", "another")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE vndb_notes='another' AND notes='private note'"
        ),
        1
    );
    assert!(reopened.edit_vn_notes(1, "v3", "another", "bad").is_err());
    let saved = root.join("example.fluobackup");
    fluo_core::backup::create(root, &saved, false).unwrap();
    let stage = fluo_core::backup::stage(&saved, root).unwrap();
    assert!(
        !Settings::load(stage.path())
            .unwrap()
            .sync_playtime(stage.path())
    );
    account::disconnect(root, false).unwrap();
    assert!(!Settings::load(root).unwrap().sync_playtime(root));
}

#[test]
fn stale_or_invalid_choices_cannot_apply_and_a_failed_backup_stops_the_write() {
    let (d, sql, db, server) = setup();
    let root = d.path();
    let p = db.compare_list("u52", &server, false).unwrap();
    let yes = [Choice::Server; 3];
    assert!(p.apply(root, &[]).is_err());
    assert!(
        db.compare_list("u53", &server, false)
            .unwrap()
            .apply(root, &yes)
            .is_err()
    );
    sql.execute("UPDATE games SET user_rating=8.1", []).unwrap();
    assert!(p.apply(root, &yes).is_err());
    let current = db.compare_list("u52", &server, false).unwrap();
    fs::write(root.join("Backups"), b"occupied").unwrap();
    assert!(current.apply(root, &yes).is_err());
    assert_eq!(count(&sql, "SELECT status FROM games"), 1);
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 0);
    assert_eq!(account::status(root).unwrap()["initial"], false);
}

#[test]
fn duplicated_links_cannot_be_queued_as_competing_writes() {
    let (d, sql, mut db, server) = setup();
    db.add_game("Second", r"Z:\Other", "second.exe").unwrap();
    sql.execute("UPDATE games SET vndb_id='v2'", []).unwrap();
    let plan = db.compare_list("u52", &server, false).unwrap();
    assert!(
        plan.apply(d.path(), &vec![Choice::Local; plan.items.len()])
            .is_err()
    );
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 0);
}
#[test]
fn unlink_clears_queued_writes_and_preserves_personal_notes() {
    let (d, sql, mut db, server) = setup();
    db.compare_list("u52", &server, false)
        .unwrap()
        .apply(d.path(), &[Choice::Local; 3])
        .unwrap();
    assert_eq!(db.sync_queue().unwrap().len(), 3);
    assert!(db.unlink_vn(1, "v3").is_err());
    assert_eq!(db.sync_queue().unwrap().len(), 3);
    db.unlink_vn(1, "v2").unwrap();
    assert_eq!(count(&sql, "SELECT count(*) FROM vndb_sync_state"), 0);
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM games WHERE notes='private note'"
        ),
        1
    );
}
fn response(notes: &str, vote: i32) -> serde_json::Value {
    json!({"more":false,"results":[{"id":"v2","labels":[{"id":2},{"id":11}],"vote":vote,"notes":notes}]})
}
#[test]
fn retry_rechecks_the_server_and_only_patches_approved_fields() {
    let (d, sql, db, server) = setup();
    let r = d.path();
    let p = db.compare_list("u52", &server, false).unwrap();
    p.apply(r, &[Choice::Local; 3]).unwrap();
    let queue = db.sync_queue().unwrap();
    let report = sync::dispatch(
        r,
        "u52",
        &queue,
        |_| Ok(response("new", 87)),
        |vn, body| {
            sync::check_patch(r, "u52", &queue, vn, body).unwrap();
            assert!(
                sync::check_patch(r, "u52", &queue, vn, &json!({"notes":"unexpected"})).is_err()
            );
            Err(fluo_core::Error::Invalid("offline"))
        },
        || false,
    )
    .unwrap();
    assert_eq!(report.failed, 3);
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state WHERE pending AND last_error IS NOT NULL"
        ),
        3
    );
    let queue = Library::inspect(r).unwrap().sync_queue().unwrap();
    let report = sync::dispatch(
        r,
        "u52",
        &queue,
        |b| {
            assert_eq!(b["filters"], json!(["id", "=", "v2"]));
            Ok(response("server edit", 87))
        },
        |id, body| {
            assert_eq!(id, "v2");
            assert_eq!(
                body,
                &json!({"labels_set":[1],"labels_unset":[2],"vote":67})
            );
            Ok(())
        },
        || false,
    )
    .unwrap();
    assert_eq!((report.sent, report.conflicts), (2, 1));
    let recent = db.vn_sync_activity(1, "v2").unwrap();
    assert_eq!(recent[0]["action"], "patch");
    assert_eq!(recent[0]["ok"], true);
    assert_eq!(recent[1]["action"], "patch");
    assert_eq!(recent[1]["ok"], false);
    assert_eq!(recent[2]["action"], "resolve");
    assert_eq!(recent[2]["field"], "notes");
    let after = db.sync_queue().unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].remote, "server edit");
    assert_eq!(after[0].conflict.as_deref(), Some("conflict"));
    assert_eq!(
        count(
            &sql,
            "SELECT count(*) FROM vndb_sync_state WHERE synced_utc IS NOT NULL AND pending=0 AND attempts=0"
        ),
        2
    );
    assert!(sync::dispatch(r, "u52", &queue, |_| panic!(), |_, _| panic!(), || false).is_err());
}
#[test]
fn no_send_after_revoke_cancellation_late_edit_or_an_already_matching_remote() {
    let (d, sql, db, server) = setup();
    let r = d.path();
    Settings::load(r)
        .unwrap()
        .set_sync_playtime(r, true)
        .unwrap();
    db.compare_list("u52", &server, true)
        .unwrap()
        .apply(r, &[Choice::Local; 3])
        .unwrap();
    let queue = db.sync_queue().unwrap();
    assert!(sync::dispatch(r, "u10", &queue, |_| panic!(), |_, _| panic!(), || false).is_err());
    let cancelled =
        sync::dispatch(r, "u52", &queue, |_| panic!(), |_, _| panic!(), || true).unwrap();
    assert!(cancelled.cancelled);
    Settings::load(r)
        .unwrap()
        .set_sync_playtime(r, false)
        .unwrap();
    let report = sync::dispatch(
        r,
        "u52",
        &queue,
        |_| {
            sql.execute("UPDATE games SET status=3", []).unwrap();
            Ok(response("new", 67))
        },
        |_, _| panic!("stale or already equal"),
        || false,
    )
    .unwrap();
    assert_eq!((report.sent, report.skipped, report.matched), (0, 2, 1));
    assert_eq!(
        count(&sql, "SELECT count(*) FROM vndb_sync_state WHERE pending=1"),
        2
    );
}
#[test]
fn clearing_local_values_uses_null_and_only_removes_status_labels() {
    let (d, sql, db, server) = setup();
    let r = d.path();
    sql.execute(
        "UPDATE games SET status=0,user_rating=NULL,vndb_notes=NULL",
        [],
    )
    .unwrap();
    db.compare_list("u52", &server, false)
        .unwrap()
        .apply(r, &[Choice::Local; 3])
        .unwrap();
    let queue = db.sync_queue().unwrap();
    let report = sync::dispatch(
        r,
        "u52",
        &queue,
        |_| Ok(response("new", 87)),
        |_, body| {
            assert_eq!(
                body,
                &json!({"labels_unset":[1,2,3,4],"vote":null,"notes":null})
            );
            Ok(())
        },
        || false,
    )
    .unwrap();
    assert_eq!(report.sent, 3);
    assert!(db.sync_queue().unwrap().is_empty());
}
#[test]
fn playtime_is_included_only_in_a_locally_approved_and_still_current_note() {
    let (d, _, db, server) = setup();
    let r = d.path();
    Settings::load(r)
        .unwrap()
        .set_sync_playtime(r, true)
        .unwrap();
    db.compare_list("u52", &server, true)
        .unwrap()
        .apply(r, &[Choice::Later, Choice::Later, Choice::Local])
        .unwrap();
    let queue = db.sync_queue().unwrap();
    let report = sync::dispatch(
        r,
        "u52",
        &queue,
        |_| Ok(response("new", 87)),
        |vn, body| {
            assert_eq!(
                body,
                &json!({"notes":"old\n\n[Fluo] Игровое время в лаунчере: 1 ч 4 мин"})
            );
            sync::check_patch(r, "u52", &queue, vn, body).unwrap();
            Settings::load(r)
                .unwrap()
                .set_sync_playtime(r, false)
                .unwrap();
            assert!(sync::check_patch(r, "u52", &queue, vn, body).is_err());
            Err(fluo_core::Error::Invalid("revoked"))
        },
        || false,
    )
    .unwrap();
    assert_eq!((report.sent, report.failed), (0, 1));
}
