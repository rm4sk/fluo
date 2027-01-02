use fluo_core::{
    Library, Settings, backup,
    vndb::account::{self, Identity},
};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn identity(id: &str) -> Identity {
    Identity::parse(
        &json!({"id":id,"username":"Example","permissions":["listread","listwrite","extra"]}),
    )
    .unwrap()
}

#[test]
fn permissions_and_account_scope_are_checked_before_writes() {
    for bad in [
        json!({"id":"u4","username":"Alice","permissions":["listread"]}),
        json!({"id":"v4","username":"Alice","permissions":["listread","listwrite"]}),
        json!({"id":"u4","username":"Alice","permissions":["listwrite"]}),
        json!({"id":"u4","username":"","permissions":["listread","listwrite"]}),
    ] {
        assert!(Identity::parse(&bad).is_err());
    }
    let d = tempdir().unwrap();
    let r = d.path();
    Library::open(r).unwrap();
    let identity_a = identity("u12");
    account::remember(r, &identity_a, b"opaque-ciphertext").unwrap();
    let account = account::status(r).unwrap();
    assert_eq!(account["id"], "u12");
    assert_eq!(account["stored"], true);
    assert!(!account.to_string().contains("opaque"));
    assert!(account::remember(r, &identity("u42"), b"second").is_err());
    assert_eq!(account::load_blob(r).unwrap(), b"opaque-ciphertext");
    account::checked(r, None).unwrap();
    assert_eq!(account::status(r).unwrap()["invalid"], true);
    assert!(account::checked(r, Some(&identity("u42"))).is_err());
    account::checked(r, Some(&identity_a)).unwrap();
    assert_eq!(account::status(r).unwrap()["invalid"], false);
    let doc = fs::read_to_string(r.join("settings.json")).unwrap();
    assert!(!doc.contains("opaque"));
    let doc: serde_json::Value = serde_json::from_str(&doc).unwrap();
    assert_eq!(doc["VndbSyncEnabled"], false);
    assert_eq!(doc["VndbPlaytimeConsent"], false);
    assert_eq!(doc["VndbPermissions"], json!(["listread", "listwrite"]));
    let out = r.join("test.fluobackup");
    backup::create(r, &out, false).unwrap();
    let stage = backup::stage(&out, r).unwrap();
    assert!(!stage.path().join("vndb_token.dat").exists());
    assert_eq!(account::status(stage.path()).unwrap()["stored"], false);
}

#[test]
fn disconnect_preserves_pending_changes_and_forget_leaves_game_data_in_place() {
    let d = tempdir().unwrap();
    let r = d.path();
    let mut db = Library::open(r).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    account::remember(r, &identity("u42"), b"opaque").unwrap();
    let sql = rusqlite::Connection::open(r.join("library.db")).unwrap();
    sql.execute(
        "INSERT INTO vndb_sync_state(game_id,field,vndb_id,pending) VALUES(?1,'vote','v1',1)",
        [game],
    )
    .unwrap();
    let count = || {
        sql.query_row("SELECT COUNT(*) FROM vndb_sync_state", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };
    account::disconnect(r, false).unwrap();
    assert_eq!(count(), 1);
    assert_eq!(account::status(r).unwrap()["id"], "u42");
    assert!(!r.join("vndb_token.dat").exists());
    account::remember(r, &identity("u42"), b"opaque").unwrap();
    assert_eq!(count(), 1);
    account::disconnect(r, true).unwrap();
    assert_eq!(count(), 0);
    assert_eq!(account::status(r).unwrap()["id"], serde_json::Value::Null);
    assert!(!r.join("vndb_token.dat").exists());
    assert_eq!(db.snapshot().unwrap().games[0].title, "Demo");
    account::remember(r, &identity("u43"), b"new").unwrap();
    Settings::load(r).unwrap();
}

#[test]
fn failed_account_change_preserves_the_original_profile_and_protected_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let who = identity("u42");
    account::remember(root, &who, b"old-content").unwrap();
    let previous = fs::read(root.join("settings.json")).unwrap();
    let sql = rusqlite::Connection::open(root.join("library.db")).unwrap();
    sql.execute_batch(
        "CREATE TRIGGER stop_account_save BEFORE INSERT ON vndb_sync_log
         BEGIN SELECT RAISE(ABORT, 'simulate failed log insert'); END;",
    )
    .unwrap();

    assert!(account::remember(root, &who, b"new-content").is_err());
    for forget in [false, true] {
        assert!(account::disconnect(root, forget).is_err());
        assert_eq!(account::load_blob(root).unwrap(), b"old-content");
        assert_eq!(fs::read(root.join("settings.json")).unwrap(), previous);
        assert_eq!(account::status(root).unwrap()["id"], "u42");
    }
}

#[test]
fn an_unreadable_existing_file_is_not_treated_as_an_absent_file_on_reconnect() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let who = identity("u42");
    account::remember(root, &who, b"first").unwrap();
    let unexpected = vec![0x42; 65_537];
    fs::write(root.join("vndb_token.dat"), &unexpected).unwrap();
    let previous = fs::read(root.join("settings.json")).unwrap();
    assert!(account::remember(root, &who, b"replacement").is_err());
    assert_eq!(fs::read(root.join("vndb_token.dat")).unwrap(), unexpected);
    assert_eq!(fs::read(root.join("settings.json")).unwrap(), previous);
}

#[cfg(windows)]
#[test]
fn a_locked_protected_file_blocks_account_changes_until_it_is_available() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempdir().unwrap();
    let root = dir.path();
    let who = identity("u42");
    account::remember(root, &who, b"old-content").unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(root.join("vndb_token.dat"))
        .unwrap();
    assert!(account::remember(root, &who, b"new-content").is_err());
    assert!(account::disconnect(root, true).is_err());
    assert!(!root.join("settings.pending.json").exists());
    drop(locked);
    assert_eq!(account::load_blob(root).unwrap(), b"old-content");
    account::remember(root, &who, b"new-content").unwrap();
    assert_eq!(account::load_blob(root).unwrap(), b"new-content");
    assert!(!root.join("vndb_token.rollback.dat").exists());
}

#[cfg(windows)]
#[test]
fn replacing_a_read_only_protected_file_cannot_strand_a_committed_journal() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let who = identity("u42");
    account::remember(root, &who, b"old-content").unwrap();
    let path = root.join("vndb_token.dat");
    let original = fs::metadata(&path).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    fs::set_permissions(&path, locked).unwrap();
    let result = account::remember(root, &who, b"new-content");
    for name in ["vndb_token.dat", "vndb_token.rollback.dat"] {
        let file = root.join(name);
        if file.is_file() {
            fs::set_permissions(file, original.clone()).unwrap();
        }
    }
    assert!(result.is_err());
    assert_eq!(account::load_blob(root).unwrap(), b"old-content");
    assert!(!root.join("settings.pending.json").exists());
    assert!(!root.join("vndb_token.rollback.dat").exists());
}
