use super::*;
use crate::{Library, Settings};
use std::fs;

const OLD: &[u8] = br#"{"SchemaVersion":2,"Theme":"Sage","Extra":9007199254740993}"#;
const NEW: &[u8] = br#"{"SchemaVersion":2,"Theme":"Peony"}"#;

#[test]
fn failed_commit_reverts_settings_before_returning() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    fs::write(root.join("settings.json"), OLD).unwrap();
    let mut prefs = Settings::load(root).unwrap();
    prefs.set_appearance("Peony", Some(true)).unwrap();
    let tx = db.0.transaction().unwrap();
    tx.execute_batch("PRAGMA defer_foreign_keys=ON; INSERT INTO collection_games(collection_id,game_id) VALUES(3,5);").unwrap();
    assert!(prefs.commit_with(root, tx).is_err());
    assert_eq!(fs::read(root.join("settings.json")).unwrap(), OLD);
    assert!(!root.join(PENDING).exists());
    assert!(
        !db.0
            .prepare("SELECT 1 FROM collection_games")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn interrupted_writes_resolve_from_the_committed_database_marker() {
    for (has_file, wrote_json, committed) in [
        (true, false, false),
        (true, true, false),
        (true, true, true),
        (false, true, false),
        (false, true, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut db = Library::open(root).unwrap();
        if has_file {
            fs::write(root.join("settings.json"), OLD).unwrap();
        }
        let tx = db.0.transaction().unwrap();
        stage(root, &tx, has_file.then_some(OLD), NEW, None).unwrap();
        if wrote_json {
            fs::write(root.join("settings.json"), NEW).unwrap();
        }
        if committed {
            tx.commit().unwrap();
        } else {
            drop(tx);
        }
        drop(db);
        for _ in 0..2 {
            let prefs = Settings::load(root).unwrap();
            assert_eq!(
                prefs.appearance().theme,
                if committed {
                    "Peony"
                } else if has_file {
                    "Sage"
                } else {
                    "Dark"
                }
            );
            assert!(!root.join(PENDING).exists());
            assert_eq!(
                fs::read(root.join("settings.json")).ok().as_deref(),
                if committed {
                    Some(NEW)
                } else {
                    has_file.then_some(OLD)
                }
            );
        }
    }
}

#[test]
fn uncertain_recovery_does_not_replace_an_unrelated_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    fs::write(root.join("settings.json"), OLD).unwrap();
    let tx = db.0.transaction().unwrap();
    stage(root, &tx, Some(OLD), NEW, None).unwrap();
    drop(tx);
    let external = br#"{"Theme":"Lagoon"}"#;
    fs::write(root.join("settings.json"), external).unwrap();
    assert!(Settings::load(root).is_err());
    assert_eq!(fs::read(root.join("settings.json")).unwrap(), external);
    assert!(root.join(PENDING).is_file());
}

#[test]
fn protected_file_and_settings_recover_together_after_writer_exit() {
    use std::process::{Command, exit};

    const POINT: &str = "FLUO_TEST_STOP_ACCOUNT_WRITER";
    const PROFILE: &str = "test-account-write";
    const PRIOR: &[u8] = b"old-opaque-fixture";
    const NEXT: &[u8] = b"new-opaque-fixture";

    if let Ok(phase) = std::env::var(POINT) {
        // Only write into a directory that this child exclusively created.
        let root = Path::new(PROFILE);
        fs::create_dir(root).unwrap();
        let mut db = Library::open(root).unwrap();
        fs::write(root.join("settings.json"), OLD).unwrap();
        if phase != "first" {
            fs::write(root.join(TOKEN), PRIOR).unwrap();
        }
        let tx = db.0.transaction().unwrap();
        let update = if phase.starts_with("disconnect") {
            TokenUpdate::Remove
        } else {
            TokenUpdate::Store(NEXT)
        };
        let token = TokenChange::prepare(root, update).unwrap().unwrap();
        stage(root, &tx, Some(OLD), NEW, Some(token)).unwrap();
        // These exits skip the destructors of both the transaction and the connection.
        if phase == "prepared" {
            exit(73);
        }
        if phase == "between" {
            fs::rename(root.join(TOKEN), root.join(ROLLBACK)).unwrap();
            exit(73);
        }
        token.apply(root, update).unwrap();
        if phase == "replaced" {
            exit(73);
        }
        replace(root, "settings.json", NEW).unwrap();
        if phase.ends_with("committed") {
            tx.commit().unwrap();
        }
        exit(73);
    }

    for phase in [
        "prepared",
        "between",
        "first",
        "replaced",
        "pending",
        "committed",
        "disconnect",
        "disconnect-committed",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "settings::transaction::tests::protected_file_and_settings_recover_together_after_writer_exit"])
            .current_dir(dir.path())
            .env(POINT, phase)
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(73), "{phase}: {child:?}");
        let root = dir.path().join(PROFILE);
        let journal = fs::read_to_string(root.join(PENDING)).unwrap();
        assert!(!journal.contains("opaque-fixture"));
        let expected = match phase {
            "first" | "disconnect-committed" => None,
            "committed" => Some(NEXT),
            _ => Some(PRIOR),
        };
        assert_eq!(
            read_vndb_token(&root).unwrap().as_deref(),
            expected,
            "{phase}"
        );
        let committed = phase.ends_with("committed");
        let prefs = Settings::load(&root).unwrap();
        assert_eq!(
            prefs.appearance().theme,
            if committed { "Peony" } else { "Sage" }
        );
        assert!(!root.join(PENDING).exists());
        assert!(!root.join(ROLLBACK).exists());
    }
}

#[test]
fn deferred_commit_failure_restores_old_protected_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    fs::write(root.join("settings.json"), OLD).unwrap();
    fs::write(root.join(TOKEN), b"previous").unwrap();
    for update in [TokenUpdate::Store(b"next"), TokenUpdate::Remove] {
        let tx = db.0.transaction().unwrap();
        tx.execute_batch("PRAGMA defer_foreign_keys=ON; INSERT INTO collection_games(collection_id,game_id) VALUES(3,5);").unwrap();
        assert!(write(root, tx, Some(OLD), NEW, update).is_err());
        assert_eq!(fs::read(root.join(TOKEN)).unwrap(), b"previous");
        assert_eq!(fs::read(root.join("settings.json")).unwrap(), OLD);
        assert!(!root.join(PENDING).exists());
        assert!(!root.join(ROLLBACK).exists());
    }
}

#[test]
fn token_recovery_never_overwrites_an_unrecognized_file() {
    for changed in [TOKEN, ROLLBACK] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut db = Library::open(root).unwrap();
        fs::write(root.join("settings.json"), OLD).unwrap();
        fs::write(root.join(TOKEN), b"previous").unwrap();
        let tx = db.0.transaction().unwrap();
        let update = TokenUpdate::Store(b"next");
        let token = TokenChange::prepare(root, update).unwrap().unwrap();
        stage(root, &tx, Some(OLD), NEW, Some(token)).unwrap();
        token.apply(root, update).unwrap();
        replace(root, "settings.json", NEW).unwrap();
        drop(tx);
        fs::write(root.join(changed), b"independent").unwrap();
        assert!(read_vndb_token(root).is_err());
        assert!(Settings::load(root).is_err());
        assert_eq!(fs::read(root.join(changed)).unwrap(), b"independent");
        assert_eq!(fs::read(root.join("settings.json")).unwrap(), NEW);
        assert!(root.join(PENDING).is_file());
    }
}
