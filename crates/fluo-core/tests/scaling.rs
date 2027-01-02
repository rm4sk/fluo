use fluo_core::{Library, Settings, scaling::Destination};
use rusqlite::Connection;
use serde_json::{Value, json};

#[test]
fn shared_copy_and_local_override_keep_csharp_extensions_and_are_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let first = db.add_game("First", r"Z:\Fake", "test.exe").unwrap();
    let second = db.add_game("Second", r"Z:\Other", "test.exe").unwrap();
    let mut settings = Settings::load(root).unwrap();
    let sql = Connection::open(root.join("library.db")).unwrap();
    sql.execute("UPDATE upscale_profiles SET json=json_set(json,'$.OverlayScale',1.25,'$.Extra',42) WHERE id=1",[]).unwrap();
    let all = db.scaling(&settings, None).unwrap();
    assert_eq!(all.active, 1);
    assert_eq!(all.items.len(), 3);
    let mut options = db.game_scaling(&settings, first).unwrap();
    assert_eq!(options.algorithm, "fsr");
    assert!(!options.auto_start);
    options.algorithm = "anime4k_l".into();
    options.auto_start = true;
    let shared = db
        .save_scaling(
            1,
            &options,
            Destination::Copy {
                name: "Общий".into(),
            },
        )
        .unwrap();
    db.set_default_scaling(&mut settings, root, Some(shared))
        .unwrap();
    let mut settings = Settings::load(root).unwrap();
    assert_eq!(db.game_scaling(&settings, second).unwrap(), options);
    options.v_sync = false;
    let own = db
        .save_scaling(shared, &options, Destination::Individual { game: first })
        .unwrap();
    let read = |id| {
        let raw: String = sql
            .query_row("SELECT json FROM upscale_profiles WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        serde_json::from_str::<Value>(&raw).unwrap()
    };
    assert_eq!(read(own)["VSync"], false);
    assert_eq!(read(own)["OverlayScale"], json!(1.25));
    assert_eq!(read(own)["Extra"], 42);
    assert_eq!(read(own)["Hotkeys"], read(1)["Hotkeys"]);
    assert_eq!(read(shared)["VSync"], true);
    assert!(db.assign_scaling(second, Some(own)).is_err());
    assert!(
        db.set_default_scaling(&mut settings, root, Some(own))
            .is_err()
    );
    assert!(
        !db.scaling(&settings, Some(second))
            .unwrap()
            .items
            .iter()
            .any(|p| p.id == own)
    );
    db.assign_scaling(first, Some(2)).unwrap();
    assert_eq!(db.scaling(&settings, Some(first)).unwrap().active, 2);
    db.assign_scaling(first, None).unwrap();
    assert_eq!(db.scaling(&settings, Some(first)).unwrap().active, own);
    db.assign_scaling(second, Some(shared)).unwrap();
    db.delete_scaling(&mut settings, root, shared).unwrap();
    let after = db
        .scaling(&Settings::load(root).unwrap(), Some(second))
        .unwrap();
    assert_eq!((after.active, after.assigned), (1, None));
    assert!(db.delete_scaling(&mut settings, root, 1).is_err());
    db.delete_scaling(&mut settings, root, own).unwrap();
    assert_eq!(db.scaling(&settings, Some(first)).unwrap().active, 1);
}

#[test]
fn invalid_options_never_change_a_profile_or_create_an_orphan() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let settings = Settings::load(dir.path()).unwrap();
    let mut bad = db.scaling(&settings, None).unwrap().items[0]
        .options
        .clone();
    bad.target_width = 1440;
    assert!(db.save_scaling(1, &bad, Destination::Edit).is_err());
    bad.target_height = 900;
    assert!(
        db.save_scaling(1, &bad, Destination::Individual { game: 1234 })
            .is_err()
    );
    bad.algorithm = "unknown".into();
    assert!(db.save_scaling(1, &bad, Destination::Edit).is_err());
    let after = db.scaling(&settings, None).unwrap();
    assert_eq!(after.items.len(), 3);
    assert!(after.items.iter().all(|p| p.options.target_width == 0));
}

#[test]
fn the_legacy_global_switch_is_not_a_profile_override() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    let path = root.join("settings.json");
    let defaults = Settings::load(root).unwrap();
    assert!(db.scaling(&defaults, None).unwrap().enabled);
    std::fs::write(&path, br#"{"UpscalerEnabled":false,"Keep":{"Private":5}}"#).unwrap();
    let mut settings = Settings::load(root).unwrap();
    let original = db.scaling(&settings, Some(game)).unwrap();
    assert!(!original.enabled);
    let mut options = db.game_scaling(&settings, game).unwrap();
    options.auto_start = true;
    db.save_scaling(original.active, &options, Destination::Individual { game })
        .unwrap();
    assert!(!db.scaling(&settings, None).unwrap().enabled);
    assert!(db.game_scaling(&settings, game).unwrap().auto_start);
    settings.save_upscaler_enabled(root, true).unwrap();
    let read = Settings::load(root).unwrap();
    assert!(db.scaling(&read, Some(game)).unwrap().enabled);
    assert!(db.game_scaling(&read, game).unwrap().auto_start);
    let doc: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(doc["Keep"]["Private"], 5);
    assert_eq!(doc["UpscalerEnabled"], true);
}
