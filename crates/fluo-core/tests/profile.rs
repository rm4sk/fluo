use fluo_core::{Library, Settings, storage_path};
use rusqlite::Connection;
use serde_json::json;
use std::{fs, path::Path};
use tempfile::tempdir;

#[test]
fn does_not_create_a_missing_database_in_read_only_mode() {
    let d = tempdir().unwrap();
    assert!(Library::inspect(d.path()).is_err());
    assert!(!d.path().join("library.db").exists());
}

#[test]
fn new_library_is_compatible_and_does_not_duplicate_profiles() {
    let d = tempdir().unwrap();
    for _ in 0..2 {
        let db = Library::open(d.path()).unwrap();
        assert_eq!(db.snapshot().unwrap().profiles.len(), 3);
    }
    let db = Connection::open(d.path().join("library.db")).unwrap();
    assert_eq!(
        db.query_row("pragma user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        6
    );
}

#[test]
fn future_database_is_rejected_without_writing() {
    let d = tempdir().unwrap();
    let path = d.path().join("library.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch("pragma user_version=7;")
        .unwrap();
    let before = fs::read(&path).unwrap();
    assert!(Library::open(d.path()).is_err());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn keeps_custom_settings_and_backs_up_before_replace() {
    let d = tempdir().unwrap();
    let path = d.path().join("settings.json");
    let original=br#"{"SchemaVersion":1,"IdleTimeoutMinutes":0,"Extra":{"n":123456789012345678901},"Theme":"Iris"}"#;
    fs::write(&path, original).unwrap();
    let mut settings = Settings::load(d.path()).unwrap();
    settings.set_appearance("Peony", Some(false)).unwrap();
    settings.save(d.path()).unwrap();
    assert_eq!(
        fs::read(d.path().join("settings.json.bak")).unwrap(),
        original
    );
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(doc["Extra"]["n"].to_string(), "123456789012345678901");
    assert_eq!(doc["SchemaVersion"], 2);
    assert_eq!(doc["IdleTimeoutMinutes"], 3);
    assert_eq!(doc["CountOnlyWhenForeground"], true);
    assert_eq!(doc["Theme"], "Peony");
    assert_eq!(doc["AnimationsEnabled"], false);
}

#[test]
fn separate_preference_saves_merge_without_losing_new_or_external_keys() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut appearance = Settings::load(root).unwrap();
    let mut background = Settings::load(root).unwrap();
    fs::write(
        root.join("settings.json"),
        br#"{"SchemaVersion":2,"FutureField":{"nested":123}}"#,
    )
    .unwrap();
    appearance.set_appearance("Peony", Some(false)).unwrap();
    appearance.save(root).unwrap();
    background.set_scan_schedule(true, 27);
    background.save(root).unwrap();
    // Saving the same instance again must use its last successful state.
    background.set_scan_schedule(false, 0);
    background.save(root).unwrap();
    let after = Settings::load(root).unwrap().appearance();
    assert_eq!(after.theme, "Peony");
    assert_eq!(after.animations, Some(false));
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(doc["FutureField"]["nested"], 123);
    assert_eq!(doc["ScanOnStartup"], false);
    assert_eq!(doc["AutoScanIntervalMinutes"], 0);
}

#[test]
fn stale_same_key_update_does_not_replace_a_newer_value_or_backup() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut stale = Settings::load(root).unwrap();
    let mut current = Settings::load(root).unwrap();
    current.set_appearance("Sage", None).unwrap();
    current.save(root).unwrap();
    current.set_appearance("Peony", None).unwrap();
    current.save(root).unwrap();
    let read =
        || ["settings.json", "settings.json.bak"].map(|file| fs::read(root.join(file)).unwrap());
    let before = read();
    stale.set_appearance("Lagoon", Some(false)).unwrap();
    assert!(stale.save(root).is_err());
    assert_eq!(read(), before);
}

#[test]
fn simultaneous_writers_preserve_independent_preferences() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut p = Settings::load(root).unwrap();
            p.set_appearance("Breeze", Some(true)).unwrap();
            start.wait();
            p.save(root).unwrap();
        });
        let mut p = Settings::load(root).unwrap();
        p.set_scan_schedule(true, 18);
        start.wait();
        p.save(root).unwrap();
    });
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(doc["Theme"], "Breeze");
    assert_eq!(doc["AutoScanIntervalMinutes"], 18);
}

#[test]
fn invalid_settings_never_silently_reset() {
    let d = tempdir().unwrap();
    for bad in ["{", "null", r#"{"SchemaVersion":3}"#] {
        let p = d.path().join("settings.json");
        fs::write(&p, bad).unwrap();
        assert!(Settings::load(d.path()).is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), bad);
    }
}

#[test]
fn font_change_merges_with_a_concurrent_theme_edit_and_rejects_unknown_names() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut font = Settings::load(root).unwrap();
    let mut theme = Settings::load(root).unwrap();
    theme.set_appearance("Peony", Some(true)).unwrap();
    theme.save(root).unwrap();
    for choice in ["GoogleSans", "System"] {
        font.set_font(choice).unwrap();
        assert!(font.set_font("unknown").is_err());
        font.save(root).unwrap();
        font = Settings::load(root).unwrap();
        let prefs = font.appearance();
        assert_eq!(prefs.font, choice);
        assert_eq!(prefs.theme, "Peony");
        assert_eq!(prefs.animations, Some(true));
    }
}

#[test]
fn relocates_media_and_rejects_escape() {
    let root = Path::new("Data");
    assert_eq!(
        storage_path(root, r"@Covers\旅.jpg").unwrap(),
        root.join("Covers").join("旅.jpg")
    );
    for file in [r"@..\file", "@C:/file", "@/share", "@Covers/x:alt"] {
        assert!(storage_path(root, file).is_err());
    }
}

#[test]
fn opens_original_game_and_reading_session() {
    let d = tempdir().unwrap();
    let db = Library::open(d.path()).unwrap();
    drop(db);
    Connection::open(d.path().join("library.db")).unwrap().execute_batch(
        "INSERT INTO games(id,title,folder_path,folder_key,date_added_utc,total_seconds,total_chars_read)
         VALUES(9,'Лето 旅','Z:\\夏','z:\\夏','2026-03-30T12:00:00Z',123,42);
         INSERT INTO sessions(game_id,start_utc,last_heartbeat_utc,duration_seconds,chars_read,lines_read)
         VALUES(9,'2026-03-30T12:00:00Z','2026-03-30T12:02:03Z',123,42,3);").unwrap();
    let view = Library::inspect(d.path()).unwrap().snapshot().unwrap();
    assert_eq!(view.games[0].title, "Лето 旅");
    assert_eq!(view.games[0].total_seconds, 123);
    assert_eq!(view.sessions[0].lines_read, 3);
}

#[test]
fn default_theme_and_system_motion() {
    let d = tempdir().unwrap();
    let s = Settings::load(d.path()).unwrap();
    assert_eq!(
        json!(s.appearance()),
        json!({"theme":"Dark","animations":null,"language":"ru","font":"System"})
    );
}

#[test]
fn legacy_font_is_case_insensitive_but_other_appearance_changes_preserve_unknown_fonts() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("settings.json");
    for (font, resolved) in [("GOOGLESANS", "GoogleSans"), ("Future", "System")] {
        fs::write(
            &path,
            json!({"AppFont":font,"FutureSetting":31}).to_string(),
        )
        .unwrap();
        let mut settings = Settings::load(root).unwrap();
        assert_eq!(json!(settings.appearance())["font"], resolved);
        settings.set_appearance("Breeze", Some(false)).unwrap();
        settings.save(root).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["AppFont"], font);
        assert_eq!(saved["FutureSetting"], 31);
    }
}
