use fluo_core::{ArtKind, Library, steamgrid as grid};
use serde_json::json;
use tempfile::tempdir;
const SAMPLE: &[u8] = include_bytes!("../../../Fluo.App/Assets/fluo.png");

#[test]
fn steam_library_navigation_accepts_only_the_games_own_positive_app_id() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("A", r"C:\a", "a.exe").unwrap();
    assert!(db.steam_library_link(game).is_err());
    let writer = rusqlite::Connection::open(root.join("library.db")).unwrap();
    for id in ["0", "-1", "4294967296", "42/run", "steam://run/42"] {
        writer
            .execute("UPDATE games SET steam_app_id=?1", [id])
            .unwrap();
        assert!(db.steam_library_link(game).is_err());
    }
    writer
        .execute("UPDATE games SET steam_app_id=42", [])
        .unwrap();
    assert_eq!(
        db.steam_library_link(game).unwrap(),
        "steam://nav/games/details/42"
    );
    assert!(db.steam_library_link(game + 1).is_err());
}

#[test]
fn scoped_blob_only_contains_opaque_bytes_and_absence_is_explicit() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    assert!(grid::load(root).is_err());
    assert!(grid::store(root, Some(&[])).is_err());
    grid::store(root, Some(b"opaque")).unwrap();
    assert_eq!(grid::load(root).unwrap(), b"opaque");
    assert!(grid::store(root, Some(&vec![1; 65537])).is_err());
    assert_eq!(grid::load(root).unwrap(), b"opaque");
    grid::store(root, None).unwrap();
    assert!(grid::load(root).is_err());
    assert!(!root.join("sgdb_key.dat").exists());
}

#[test]
fn steam_and_title_results_are_distinct_and_urls_never_cross_ipc() {
    let results = grid::games(&json!({"success":true,"data":[
        {"id":5,"name":"Summer","release_date":1704067200},
        {"id":5,"name":"Again"},{"id":-1,"name":"Invalid"},{"id":6,"name":"   "}
    ]}))
    .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, 5);
    assert_eq!(serde_json::to_value(&results).unwrap()[0]["year"], 2024);
    let game = grid::games(&json!({"success":true,"data":{"id":50,"name":"夏"}})).unwrap();
    assert_eq!(game[0].id, 50);
    assert!(grid::games(&json!({"success":false})).is_err());
}

#[test]
fn artwork_filters_slot_origin_content_type_and_ratings() {
    let url = "https://cdn2.steamgriddb.com/grid/0123456789abcdef0123456789abcdef.png";
    let good = json!({"id":8,"width":600,"height":900,"nsfw":false,"url":url,"author":{"name":"A"},"style":"alternate"});
    let mut list = vec![good.clone(), good.clone()];
    for (field, val) in [
        ("nsfw", json!(true)),
        ("nsfw", json!(null)),
        ("humor", json!(true)),
        ("animated", json!(true)),
        (
            "url",
            json!(url.replace("cdn2.", "cdn2.steamgriddb.com@bad.")),
        ),
        ("url", json!(url.replace("grid/", "grid/../"))),
        ("url", json!(url.replace("png", "svg"))),
        ("url", json!(url.replace("https:", "http:"))),
        ("url", json!(format!("{url}?leak"))),
        ("url", json!(url.replace("/grid/", "/hero/"))),
    ] {
        let mut bad = good.clone();
        bad[field] = val;
        if field != "url" {
            bad["url"] = json!(url.replace("01234", "abcde"));
        }
        list.push(bad);
    }
    let body = json!({"success":true,"data":list});
    let options = grid::images(&body, ArtKind::Cover).unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].url(), url);
    assert!(!serde_json::to_string(&options).unwrap().contains("https"));
    assert!(grid::images(&body, ArtKind::Banner).unwrap().is_empty());
    let hero = json!({"success":true,"data":[{"url":url.replace("/grid/","/hero/"),"width":1920,"height":620,"nsfw":false}]});
    assert_eq!(grid::images(&hero, ArtKind::Banner).unwrap().len(), 1);
}

#[test]
fn confirmed_original_is_checked_again_and_cannot_replace_a_newer_cover() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    let slot = ArtKind::Cover;
    let before = db.art_state(game, slot).unwrap();
    assert!(
        db.import_art_bytes(root, game, slot, b"bad", &before)
            .is_err()
    );
    assert!(
        fluo_core::art_thumbnail(SAMPLE)
            .unwrap()
            .starts_with(b"\x89PNG")
    );
    db.import_art_bytes(root, game, slot, SAMPLE, &before)
        .unwrap();
    assert!(db.art_state(game, slot).unwrap().custom);
    assert!(
        db.import_art_bytes(root, game, slot, SAMPLE, &before)
            .is_err()
    );
    assert_eq!(db.art_bytes(root, game, slot).unwrap(), SAMPLE);
}
