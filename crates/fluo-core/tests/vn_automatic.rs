use fluo_core::{
    Error, Library,
    vndb::{
        account::{self, Identity},
        sync::{
            self, Field, SyncReset,
            automatic::{self, Prefs, Trigger},
        },
    },
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::fs;

fn removed_profile(enabled: bool) -> (tempfile::TempDir, Connection) {
    let (dir, sql) = profile(enabled);
    sql.execute_batch(
        "UPDATE games SET user_rating=8.5,vndb_notes='private local note';
         INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,server_known)
         VALUES(1,'entry','v2','removed',1);",
    )
    .unwrap();
    assert!(
        automatic::plan(dir.path(), Trigger::Tick)
            .unwrap()
            .is_none()
    );
    Library::open(dir.path())
        .unwrap()
        .reset_vn_sync(1, "v2", SyncReset::Resume)
        .unwrap();
    (dir, sql)
}

#[test]
fn losing_the_removal_reply_cannot_recreate_the_remote_entry_after_restart() {
    let (dir, sql) = profile(true);
    let root = dir.path();
    sql.execute("UPDATE games SET user_rating=9", []).unwrap();
    let job = automatic::plan(root, Trigger::Tick).unwrap().unwrap();
    drop(sync::ListRemoval::begin(root, "u52", 1, "v2").unwrap());
    job.run(
        root,
        |_| Ok(remote(67)),
        |_, _, _| panic!("uncertain deletion"),
        || false,
    )
    .unwrap();
    assert!(automatic::plan(root, Trigger::Startup).unwrap().is_none());
    let mut db = Library::open(root).unwrap();
    assert_eq!(db.vn_sync_summary(1, "v2").unwrap()["unconfirmed"], true);
    assert!(db.reset_vn_sync(1, "v2", SyncReset::Recheck).is_err());
    db.reset_vn_sync(1, "v2", SyncReset::Resume).unwrap();
    assert!(automatic::plan(root, Trigger::Tick).unwrap().is_some());
}

#[test]
fn recheck_cancels_the_old_pending_write_and_uses_a_fresh_comparison() {
    let (dir, sql) = profile(true);
    let root = dir.path();
    sql.execute("UPDATE games SET user_rating=9", []).unwrap();
    let old = automatic::plan(root, Trigger::Tick).unwrap().unwrap();
    let mut db = Library::open(root).unwrap();
    assert!(db.sync_queue().unwrap()[0].pending);
    db.reset_vn_sync(1, "v2", SyncReset::Recheck).unwrap();
    old.run(
        root,
        |_| Ok(remote(67)),
        |_, _, _| panic!("stale comparison"),
        || false,
    )
    .unwrap();
    assert!(db.sync_queue().unwrap().is_empty());
    let job = automatic::plan(root, Trigger::Tick).unwrap().unwrap();
    let report = job
        .run(
            root,
            |_| Ok(remote(67)),
            |_, _, _| panic!("needs review"),
            || false,
        )
        .unwrap();
    assert_eq!(report.sent, 0);
    assert_eq!(report.conflicts, 1);
    let queue = db.sync_queue().unwrap();
    assert_eq!(queue[0].local, "90");
    assert_eq!(queue[0].remote, "67");
}

#[test]
fn resuming_without_auto_sync_consent_never_schedules_a_write() {
    let (dir, _sql) = removed_profile(false);
    let root = dir.path();
    for trigger in [Trigger::Startup, Trigger::Tick, Trigger::Exit] {
        assert!(automatic::plan(root, trigger).unwrap().is_none());
    }
    assert!(
        Library::inspect(root)
            .unwrap()
            .sync_queue()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn resuming_a_missing_remote_entry_only_sends_enabled_fields_after_comparison() {
    let (dir, _sql) = removed_profile(true);
    let root = dir.path();
    let job = automatic::plan(root, Trigger::Tick).unwrap().unwrap();
    let mut sent = vec![];
    let report = job
        .run(
            root,
            |query| {
                assert_eq!(query["filters"], json!(["id", "=", "v2"]));
                assert!(!query.to_string().contains("private"));
                Ok(json!({"more":false,"results":[]}))
            },
            |vn, body, _| {
                assert_eq!(vn, "v2");
                sent.push(body.clone());
                Ok(())
            },
            || false,
        )
        .unwrap();
    assert_eq!(
        sent,
        [json!({"labels_set":[2],"labels_unset":[1,3,4],"vote":85})]
    );
    assert_eq!(report.sent, 2);
    assert!(
        Library::inspect(root)
            .unwrap()
            .sync_queue()
            .unwrap()
            .is_empty()
    );
    assert!(automatic::plan(root, Trigger::Tick).unwrap().is_none());
}

#[test]
fn resuming_an_existing_entry_requires_review_when_the_site_disagrees() {
    let (dir, _sql) = removed_profile(true);
    let root = dir.path();
    let job = automatic::plan(root, Trigger::Tick).unwrap().unwrap();
    let report = job
        .run(
            root,
            |_| Ok(remote(98)),
            |_, _, _| panic!("unreviewed vote"),
            || false,
        )
        .unwrap();
    assert_eq!(report.sent, 0);
    assert_eq!(report.conflicts, 1);
    let queue = Library::inspect(root).unwrap().sync_queue().unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].field, Field::Vote);
    assert_eq!(queue[0].local, "85");
    assert_eq!(queue[0].remote, "98");
    assert!(queue[0].conflict.is_some());
}

#[test]
fn removal_while_loading_a_list_leaves_saved_fields_untouched() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    let job = automatic::plan(r, Trigger::Startup).unwrap().unwrap();
    sql.execute(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value)
         SELECT id,'entry',vndb_id,'removed' FROM games",
        [],
    )
    .unwrap();
    let result = job
        .run(
            r,
            |_| Ok(remote(98)),
            |_, _, _| panic!("removed game"),
            || false,
        )
        .unwrap();
    assert_eq!(result.sent, 0);
    let conflicts: i64 = sql
        .query_row(
            "SELECT count(*) FROM vndb_sync_state WHERE conflict_kind IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(conflicts, 0);
    assert!(
        Library::inspect(r)
            .unwrap()
            .sync_queue()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn relinking_during_download_must_not_reconcile_a_different_game() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    let job = automatic::plan(r, Trigger::Startup).unwrap().unwrap();
    let mut db = Library::open(r).unwrap();
    let new_id = db.add_game("Second", r"Z:\Next", "two.exe").unwrap();
    sql.execute("UPDATE games SET vndb_id=NULL", []).unwrap();
    sql.execute(
        "UPDATE games SET vndb_id='v2',user_rating=8.7 WHERE id=?1",
        [new_id],
    )
    .unwrap();
    sql.execute("INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,server_value,server_known,pending) VALUES(?1,'vote','v2','87','67',1,1)",[new_id]).unwrap();
    let result = job
        .run(
            r,
            |_| Ok(remote(67)),
            |_, _, _| panic!("different game"),
            || false,
        )
        .unwrap();
    assert_eq!(result.sent, 0);
    assert_eq!(db.sync_queue().unwrap()[0].game, new_id);
}
#[test]
fn disabling_a_field_keeps_its_manual_queue_untouched() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    sql.execute("UPDATE games SET user_rating=9,status=1", [])
        .unwrap();
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_some());
    automatic::save(
        r,
        "u52",
        &Prefs {
            vote: false,
            ..prefs()
        },
    )
    .unwrap();
    let job = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
    job.run(
        r,
        |_| Ok(remote(80)),
        |_, body, _| {
            assert!(body.get("vote").is_none());
            Ok(())
        },
        || false,
    )
    .unwrap();
    let queue = Library::inspect(r).unwrap().sync_queue().unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].remote, "67");
    assert!(queue[0].pending);
}

fn remote(vote: u8) -> Value {
    json!({"more":false,"results":[{"id":"v2","labels":[{"id":2},{"id":11}],"vote":vote,"notes":"web"}]})
}
fn profile(initial: bool) -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let mut db = Library::open(r).unwrap();
    db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
    let who = Identity::parse(
        &json!({"id":"u52","username":"Sample","permissions":["listread","listwrite"]}),
    )
    .unwrap();
    account::remember(r, &who, b"opaque").unwrap();
    let sql = Connection::open(r.join("library.db")).unwrap();
    sql.execute("UPDATE games SET vndb_id='v2',status=3,user_rating=6.7,notes='private note',vndb_notes='web'",[]).unwrap();
    if initial {
        let list = sync::fetch("u52", None, |_| Ok(remote(67))).unwrap();
        db.compare_list("u52", &list, false)
            .unwrap()
            .apply(r, &[])
            .unwrap();
        automatic::save(r, "u52", &prefs()).unwrap();
    }
    (dir, sql)
}
fn prefs() -> Prefs {
    Prefs {
        enabled: true,
        status: true,
        vote: true,
        notes: false,
        startup: true,
        exit: true,
        minutes: 30,
    }
}

#[test]
fn local_permission_requires_review_matching_account_and_exact_fields() {
    let (fresh, _) = profile(false);
    assert!(automatic::save(fresh.path(), "u52", &prefs()).is_err());
    let (dir, _) = profile(true);
    let r = dir.path();
    assert!(automatic::load(r).unwrap().enabled);
    assert!(automatic::save(r, "u99", &prefs()).is_err());
    assert!(
        automatic::save(
            r,
            "u52",
            &Prefs {
                minutes: 1441,
                ..prefs()
            }
        )
        .is_err()
    );
    assert!(
        automatic::save(
            r,
            "u52",
            &Prefs {
                vote: false,
                status: false,
                ..prefs()
            }
        )
        .is_err()
    );
    let file = r.join("settings.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(v["VndbCheckIntervalMinutes"], 30);
    v["VndbSyncNotes"] = json!(true);
    fs::write(file, v.to_string()).unwrap();
    assert!(!automatic::load(r).unwrap().enabled);
    assert!(automatic::plan(r, Trigger::Startup).unwrap().is_none());
    automatic::save(r, "u52", &prefs()).unwrap();
    account::disconnect(r, false).unwrap();
    assert!(!automatic::load(r).unwrap().enabled);
}

#[test]
fn schedule_honours_startup_interval_exit_and_copied_profile() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    assert!(automatic::plan(r, Trigger::Startup).unwrap().is_some());
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_none());
    let mut disabled = Prefs {
        startup: false,
        exit: false,
        minutes: 0,
        ..prefs()
    };
    automatic::save(r, "u52", &disabled).unwrap();
    sql.execute("UPDATE games SET vndb_notes='edited'", [])
        .unwrap();
    assert!(automatic::plan(r, Trigger::Startup).unwrap().is_none());
    sql.execute("UPDATE games SET status=1", []).unwrap();
    assert!(automatic::plan(r, Trigger::Exit).unwrap().is_none());
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_some());
    disabled.enabled = false;
    automatic::save(r, "u52", &disabled).unwrap();
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_none());
    automatic::save(r, "u52", &prefs()).unwrap();
    fs::remove_file(r.join("sync-local.json")).unwrap();
    assert!(automatic::plan(r, Trigger::Exit).unwrap().is_none());
}
#[test]
fn only_changed_allowed_fields_go_out_and_site_edits_wait_for_review() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    sql.execute("UPDATE games SET status=1,vndb_notes='local'", [])
        .unwrap();
    let job = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
    let mut sent = vec![];
    let result = job
        .run(
            r,
            |body| {
                assert_eq!(body["filters"], json!(["id", "=", "v2"]));
                assert!(!body.to_string().contains("private"));
                Ok(remote(80))
            },
            |vn, body, _| {
                assert_eq!(vn, "v2");
                sent.push(body.clone());
                Ok(())
            },
            || false,
        )
        .unwrap();
    assert_eq!(sent, [json!({"labels_set":[1],"labels_unset":[2]})]);
    assert_eq!(result.sent, 1);
    let queue = Library::inspect(r).unwrap().sync_queue().unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].field, Field::Vote);
    assert_eq!(queue[0].conflict.as_deref(), Some("incoming"));
    assert_eq!(queue[0].remote, "80");
    assert_eq!(queue[0].local, "67");
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_none());
}

#[test]
fn concurrent_edits_and_revocation_cannot_forward_an_old_payload() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    sql.execute("UPDATE games SET user_rating=9", []).unwrap();
    let job = automatic::plan(r, Trigger::Exit).unwrap().unwrap();
    let report = job
        .run(
            r,
            |_| Ok(remote(78)),
            |_, _, _| panic!("conflict"),
            || false,
        )
        .unwrap();
    assert_eq!(report.sent, 0);
    let db = Library::inspect(r).unwrap();
    assert_eq!(
        db.sync_queue().unwrap()[0].conflict.as_deref(),
        Some("conflict")
    );
    sql.execute("UPDATE games SET status=1", []).unwrap();
    let job = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
    let result = job.run(
        r,
        |_| {
            automatic::save(
                r,
                "u52",
                &Prefs {
                    enabled: false,
                    ..prefs()
                },
            )?;
            Ok(remote(67))
        },
        |_, _, _| panic!("revoked"),
        || false,
    );
    assert!(result.is_err());
}

#[test]
fn automatic_retry_stops_at_three_and_a_new_edit_reopens_it() {
    let (dir, sql) = profile(true);
    let r = dir.path();
    sql.execute("UPDATE games SET user_rating=9", []).unwrap();
    for _ in 0..3 {
        let job = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
        let report = job
            .run(
                r,
                |_| Ok(remote(67)),
                |_, _, _| Err(Error::Invalid("failed")),
                || false,
            )
            .unwrap();
        assert_eq!(report.failed, 1);
    }
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_none());
    sql.execute("UPDATE games SET user_rating=8", []).unwrap();
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_some());
    sql.execute("UPDATE games SET user_rating=6.7", []).unwrap();
    assert!(automatic::plan(r, Trigger::Tick).unwrap().is_none());
    assert!(
        Library::inspect(r)
            .unwrap()
            .sync_queue()
            .unwrap()
            .is_empty()
    );
}
