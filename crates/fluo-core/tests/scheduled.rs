use fluo_core::{
    Library, Settings,
    backup::{
        self,
        schedule::{self, Plan},
    },
};
use serde_json::{Value, json};
use std::fs;
use time::{Duration, OffsetDateTime};

fn fixture() -> (tempfile::TempDir, std::path::PathBuf, OffsetDateTime) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("PreviewData");
    fs::create_dir(&root).unwrap();
    Library::open(&root)
        .unwrap()
        .add_game("Demo", r"Z:\Fake", "test.exe")
        .unwrap();
    fs::create_dir_all(root.join("Screenshots/1")).unwrap();
    fs::write(root.join("Screenshots/1/demo.png"), b"fake").unwrap();
    fs::write(
        root.join("settings.json"),
        r#"{"SchemaVersion":2,"Unknown":123}"#,
    )
    .unwrap();
    (
        dir,
        root,
        OffsetDateTime::from_unix_timestamp(1798493738).unwrap(),
    )
}
fn plan() -> Plan {
    Plan {
        enabled: true,
        days: 2,
        keep: 2,
        screenshots: false,
    }
}

#[test]
fn periodic_backup_matches_csharp_schedule_and_never_activates_from_a_restore() {
    let (dir, root, now) = fixture();
    assert!(!schedule::state(&root).unwrap().plan.enabled);
    assert!(schedule::run_if_due(&root, now).unwrap().is_none());
    schedule::configure(&root, plan()).unwrap();
    let first = schedule::run_if_due(&root, now).unwrap().unwrap();
    assert_eq!(backup::verify(&first.path).unwrap().screenshots, 0);
    assert!(
        schedule::run_if_due(&root, now + Duration::hours(47))
            .unwrap()
            .is_none()
    );
    assert!(
        schedule::run_if_due(&root, now + Duration::days(2))
            .unwrap()
            .is_some()
    );
    let json: Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(json["Unknown"], 123);
    assert_eq!(json["AutoBackupIntervalDays"], 2);
    assert_eq!(json["AutoBackupKeep"], 2);
    assert_eq!(json["BackupIncludeScreenshots"], false);
    assert!(json["LastAutoBackupUtc"].is_string());
    let copy = backup::stage(&first.path, dir.path()).unwrap();
    let info = schedule::state(copy.path()).unwrap();
    assert!(info.needs_confirmation && !info.plan.enabled);
    assert!(
        schedule::run_if_due(copy.path(), now + Duration::days(8))
            .unwrap()
            .is_none()
    );
}

#[test]
fn pruning_only_retires_unchanged_owned_archives_and_preserves_similar_names() {
    let (dir, root, now) = fixture();
    let dest = dir.path().join("Копии");
    fs::create_dir(&dest).unwrap();
    schedule::choose_folder(&root, Some(&dest)).unwrap();
    schedule::configure(&root, plan()).unwrap();
    let manual = dest.join("Fluo-auto-20200101-0000.fluobackup");
    backup::create(&root, &manual, true).unwrap();
    let run = |n: i64| {
        schedule::run_if_due(&root, now + Duration::days(n * 2))
            .unwrap()
            .unwrap()
            .path
    };
    let a = run(0);
    assert_eq!(a.parent().unwrap(), dest);
    let b = run(1);
    fs::write(&a, b"replaced").unwrap();
    let c = run(2);
    let d = run(3);
    assert!(c.exists() && d.exists() && !b.exists());
    assert_eq!(fs::read(a).unwrap(), b"replaced");
    assert_eq!(backup::verify(&manual).unwrap().screenshots, 1);
    let restored = backup::stage(&d, dir.path()).unwrap();
    assert_ne!(schedule::state(restored.path()).unwrap().folder, dest);
    schedule::configure(
        &root,
        Plan {
            enabled: false,
            ..plan()
        },
    )
    .unwrap();
    assert!(
        schedule::run_if_due(&root, now + Duration::days(20))
            .unwrap()
            .is_none()
    );
}

#[test]
fn rejected_inputs_and_failed_writes_do_not_advance_the_schedule() {
    let (dir, root, now) = fixture();
    for pref in [
        Plan { days: 0, ..plan() },
        Plan {
            days: 366,
            ..plan()
        },
        Plan { keep: 0, ..plan() },
        Plan {
            keep: 101,
            ..plan()
        },
    ] {
        assert!(schedule::configure(&root, pref).is_err());
    }
    assert!(schedule::choose_folder(&root, Some(&root.join("Screenshots"))).is_err());
    let out = dir.path().join("elsewhere");
    fs::create_dir(&out).unwrap();
    schedule::choose_folder(&root, Some(&out)).unwrap();
    schedule::configure(&root, plan()).unwrap();
    fs::remove_dir(&out).unwrap();
    assert!(schedule::run_if_due(&root, now).is_err());
    assert!(schedule::state(&root).unwrap().last.is_none());
    assert!(!dir.path().join("PreviewBackups").exists());
    schedule::choose_folder(&root, None).unwrap();
    schedule::configure(&root, plan()).unwrap();
    assert!(schedule::run_if_due(&root, now).unwrap().is_some());
}

#[test]
fn edited_foreign_settings_do_not_authorize_an_external_location_or_history() {
    let (dir, root, now) = fixture();
    schedule::configure(&root, plan()).unwrap();
    let path = root.join("settings.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["AutoBackupFolder"] = json!(dir.path());
    fs::write(path, doc.to_string()).unwrap();
    assert!(schedule::state(&root).unwrap().needs_confirmation);
    assert!(schedule::run_if_due(&root, now).unwrap().is_none());
    Settings::load(&root).unwrap();
}
