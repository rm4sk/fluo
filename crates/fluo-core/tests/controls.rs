use fluo_core::{
    Library, Settings,
    controls::{Action, Chord, Controls},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::fs;

#[test]
fn shortcuts_keep_the_csharp_layout_and_reject_duplicates_without_overwriting_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let file = r.join("settings.json");
    fs::write(&file,json!({"Theme":"Iris","Hotkeys":{"Future":true,"Screenshot":{"Future":5,"Modifiers":2,"Key":117,"Enabled":true}}}).to_string()).unwrap();
    let mut s = Settings::load(r).unwrap();
    let mut controls = s.controls();
    assert!(controls.enabled);
    assert_eq!(controls.chord(Action::Screenshot).key, 117);
    assert_eq!(
        controls.chord(Action::MinimizeGame),
        Chord {
            key: 77,
            modifiers: 3,
            enabled: true
        }
    );
    controls
        .keys
        .insert(Action::RestoreGame, controls.chord(Action::MinimizeGame));
    assert!(s.save_controls(r, &controls).is_err());
    controls.keys.get_mut(&Action::RestoreGame).unwrap().enabled = false;
    s.save_controls(r, &controls).unwrap();
    assert_eq!(controls, Settings::load(r).unwrap().controls());
    let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["Hotkeys"]["Future"], true);
    assert_eq!(saved["Hotkeys"]["Screenshot"]["Future"], 5);
    assert_eq!(saved["Hotkeys"]["RestoreGame"]["Enabled"], false);
    assert_eq!(saved["Theme"], "Iris");
}
#[test]
fn invalid_shortcuts_and_partial_payloads_never_replace_a_working_set() {
    let mut prefs = Controls::default();
    assert!(prefs.validate().is_ok());
    for key in [16, 17, 18, 91, 92, 256] {
        prefs.keys.get_mut(&Action::Screenshot).unwrap().key = key;
        assert!(prefs.validate().is_err());
    }
    let chord = prefs.keys.get_mut(&Action::Screenshot).unwrap();
    chord.key = 0;
    chord.modifiers = 0;
    assert!(prefs.validate().is_ok());
    prefs.keys.remove(&Action::ToggleOverlay);
    assert!(prefs.validate().is_err());
}
#[test]
fn local_and_assigned_profiles_override_the_default_without_bypassing_global_disable() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let mut db = Library::open(r).unwrap();
    let game = db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
    let sql = Connection::open(r.join("library.db")).unwrap();
    for (id, key, owner) in [(901, 65, None), (902, 66, Some(game)), (903, 67, None)] {
        let doc = json!({"UseCustomHotkeys":true,"Hotkeys":{"Screenshot":{"Key":key,"Modifiers":3,"Enabled":true}}});
        sql.execute(
            "INSERT INTO upscale_profiles(id,name,game_id,json) VALUES(?1,'Test',?2,?3)",
            rusqlite::params![id, owner, doc.to_string()],
        )
        .unwrap();
    }
    fs::write(r.join("settings.json"), r#"{"DefaultProfileId":901}"#).unwrap();
    let s = Settings::load(r).unwrap();
    let current = || {
        db.game_controls(&s, game)
            .unwrap()
            .chord(Action::Screenshot)
            .key
    };
    assert_eq!(current(), 66);
    sql.execute("UPDATE games SET upscale_profile_id=903", [])
        .unwrap();
    assert_eq!(current(), 67);
    sql.execute("UPDATE games SET upscale_profile_id=NULL", [])
        .unwrap();
    sql.execute("DELETE FROM upscale_profiles WHERE id=902", [])
        .unwrap();
    assert_eq!(current(), 65);
    fs::write(
        r.join("settings.json"),
        r#"{"DefaultProfileId":901,"HotkeysEnabled":false}"#,
    )
    .unwrap();
    assert!(
        !db.game_controls(&Settings::load(r).unwrap(), game)
            .unwrap()
            .enabled
    );
}
