use fluo_core::{Library, Settings, scanner::ScanOptions};
use std::{fs, path::Path};

fn install(root: &Path, id: u32, name: &str) {
    let dir = root.join("steamapps");
    let game = dir.join("common").join(name);
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join("game.exe"), b"dummy").unwrap();
    fs::write(
        dir.join(format!("appmanifest_{id}.acf")),
        format!(
            r#""AppState" {{
        "appid" "{id}"
        "name" "Title {id}"
        "installdir" "{name}"
    }}"#
        ),
    )
    .unwrap();
}

fn opts(root: &Path) -> ScanOptions {
    ScanOptions {
        roots: vec![root.into()],
        excluded: vec![],
        depth: 3,
    }
}

#[test]
fn steam_libraries_without_vndb_matches_are_never_imported_as_generic_games() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let db = Library::open(root).unwrap();
    let games = root.join("Games");
    let steam = games.join("SteamLibrary");
    install(&steam, 1001, "Example");
    for dir in [
        games,
        steam.clone(),
        steam.join("steamapps"),
        steam.join("steamapps/common"),
    ] {
        let plan = db.preview_scan(&opts(&dir), || false).unwrap();
        assert!(plan.rows.is_empty(), "{dir:?} unexpectedly imported");
    }
}

#[test]
fn filters_by_steam_link_prefers_single_novel_and_reuses_both_cache_types() {
    use serde_json::json;
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    let steam = root.join("Steam");
    install(&steam, 1001, "夏");
    install(&steam, 1002, "Other");
    let mut settings = Settings::load(root).unwrap();
    let mut pages = 0;
    let mut query = |body: &serde_json::Value| {
        pages += 1;
        assert_eq!(
            body["filters"],
            json!([
                "or",
                ["extlink", "=", ["steam", 1001]],
                ["extlink", "=", ["steam", 1002]]
            ])
        );
        assert_eq!(body["page"], pages);
        if pages == 1 {
            Ok(
                json!({"more":true,"results":[{"vns":[{"id":"v2"},{"id":"v4"}],"extlinks":[{"name":"steam","id":1001}]}]}),
            )
        } else {
            Ok(
                json!({"more":false,"results":[{"vns":[{"id":"v1"}],"extlinks":[{"name":"steam","id":"1001"},{"name":"steam","id":3000},{"name":"other","id":1002}]}]}),
            )
        }
    };
    let plan = db
        .preview_scan_with(&opts(&steam), &settings, Some(&mut query), || false)
        .unwrap();
    assert_eq!(pages, 2);
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.rows[0].title, "Title 1001");
    assert_eq!(plan.rows[0].steam_id, Some(1001));
    assert_eq!(plan.steam.skipped, 1);
    settings.remember_steam(&plan).unwrap();
    settings.save(root).unwrap();
    let settings = Settings::load(root).unwrap();
    let stored: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(stored["SteamVnCache"]["1001"], "v1");
    assert!(stored["SteamNonVnChecked"]["1002"].is_string());
    let saved = db
        .preview_scan_with(
            &opts(&steam),
            &settings,
            Some(&mut |_| panic!("Unexpected lookup")),
            || false,
        )
        .unwrap();
    assert_eq!(saved.rows.len(), 1);
    db.apply_scan(
        &saved,
        &[fluo_core::scanner::Selection {
            row: 0,
            exe: Some(0),
        }],
    )
    .unwrap();
    assert_eq!(db.snapshot().unwrap().games[0].steam_id, Some(1001));
}

#[test]
fn failed_lookup_does_not_cache_a_miss_or_block_local_games() {
    use serde_json::json;
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let db = Library::open(root).unwrap();
    let games = root.join("Games");
    let steam = games.join("Steam");
    install(&steam, 1001, "Summer");
    fs::create_dir_all(games.join("Local")).unwrap();
    fs::write(games.join("Local/game.exe"), b"dummy").unwrap();
    let mut settings = Settings::load(root).unwrap();
    let plan = db
        .preview_scan_with(
            &opts(&games),
            &settings,
            Some(&mut |b| {
                assert_eq!(b["filters"], json!(["extlink", "=", ["steam", 1001]]));
                Err(fluo_core::Error::Invalid("offline"))
            }),
            || false,
        )
        .unwrap();
    assert_eq!(plan.steam.unverified, 1);
    assert!(plan.steam.failed);
    assert_eq!(plan.rows[0].title, "Local");
    assert_eq!(plan.rows.len(), 1);
    settings.remember_steam(&plan).unwrap();
    let again = db
        .preview_scan_with(&opts(&games), &settings, None, || false)
        .unwrap();
    assert_eq!(again.steam.unverified, 1);
}

#[test]
fn rejects_parent_paths_and_ignores_excluded_or_duplicate_manifests() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let db = Library::open(root).unwrap();
    let steam = root.join("Steam");
    install(&steam, 12, "Ignore");
    install(&steam, 13, "Real");
    fs::write(
        steam.join("steamapps/appmanifest_123.acf"),
        r#""appid" "123" "installdir" "..\..\Real""#,
    )
    .unwrap();
    let mut options = opts(&steam);
    options.roots.push(steam.join("steamapps/common"));
    options.excluded.push(steam.join("steamapps/common/Ignore"));
    let plan = db.preview_scan(&options, || false).unwrap();
    assert_eq!(plan.steam.unverified, 1);
}

#[test]
fn disabled_steam_detection_scans_regular_folders_without_cache_or_vndb() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let db = Library::open(root).unwrap();
    let steam = root.join("SteamLibrary");
    install(&steam, 1001, "Cached");
    install(&steam, 1002, "Unverified");
    fs::write(
        root.join("settings.json"),
        r#"{"SteamDetectVn":false,"SteamVnCache":{"1001":"v1"}}"#,
    )
    .unwrap();
    let prefs = Settings::load(root).unwrap();
    let common = steam.join("steamapps").join("common");
    let mut options = opts(&common);
    options.excluded.push(common.join("Cached"));
    let plan = db
        .preview_scan_with(
            &options,
            &prefs,
            Some(&mut |_| panic!("Unexpected VNDB lookup")),
            || false,
        )
        .unwrap();
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.rows[0].title, "Unverified");
    assert_eq!(plan.rows[0].steam_id, None);
    assert!(!plan.steam.has_updates());
    assert_eq!(plan.steam.unverified, 0);
    assert!(db.snapshot().unwrap().games.is_empty());
}

#[test]
fn existing_steam_games_need_a_confirmed_miss_and_respect_explicit_keep_choices() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    let steam = root.join("SteamLibrary");
    let common = steam.join("steamapps").join("common");
    install(&steam, 1001, "Kept");
    install(&steam, 1002, "Unverified");
    install(&steam, 1003, "Hidden");
    let mut add = |title: &str| {
        db.add_game(title, common.join(title).to_str().unwrap(), "game.exe")
            .unwrap()
    };
    let kept = add("Kept");
    let game = add("Unverified");
    let hidden = add("Hidden");
    let bogus = db
        .add_game("Old library", common.to_str().unwrap(), "unused.exe")
        .unwrap();
    rusqlite::Connection::open(root.join("library.db"))
        .unwrap()
        .execute("UPDATE games SET hidden=1 WHERE id=?1", [hidden])
        .unwrap();
    let file = root.join("settings.json");
    fs::write(
        &file,
        serde_json::json!({"SteamNonVnKept":[kept]}).to_string(),
    )
    .unwrap();
    let prefs = Settings::load(root).unwrap();
    let list = |plan: &fluo_core::scanner::ScanPlan| {
        let v = serde_json::to_value(plan).unwrap();
        v["steam"]["review"]
            .as_array()
            .expect("Steam review list")
            .iter()
            .map(|r| r["game"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    let offline = db
        .preview_scan_with(&opts(&steam), &prefs, None, || false)
        .unwrap();
    assert_eq!(list(&offline), [bogus]);
    let plan = db
        .preview_scan_with(
            &opts(&steam),
            &prefs,
            Some(&mut |_| Ok(serde_json::json!({"more":false,"results":[]}))),
            || false,
        )
        .unwrap();
    assert_eq!(list(&plan), [game, bogus]);
    assert!(plan.rows.is_empty());
    assert_eq!(db.snapshot().unwrap().games.len(), 4);
    let mut prefs = prefs;
    prefs.remember_steam(&plan).unwrap();
    assert!(prefs.keep_steam_game(&db, &plan, hidden).is_err());
    for _ in 0..2 {
        prefs.keep_steam_game(&db, &plan, game).unwrap();
    }
    prefs.save(root).unwrap();
    let raw: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(raw["SteamNonVnKept"], serde_json::json!([kept, game]));
    let saved = Settings::load(root).unwrap();
    let next = db
        .preview_scan_with(&opts(&steam), &saved, None, || false)
        .unwrap();
    assert_eq!(list(&next), [bogus]);
    db.remove_entry(bogus).unwrap();
    assert!(prefs.keep_steam_game(&db, &plan, bogus).is_err());
    assert!(common.join("Unverified/game.exe").is_file());
}
