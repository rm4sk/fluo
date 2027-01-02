use super::*;
use serde_json::json;
use tempfile::tempdir;
const SAMPLE: &[u8] = include_bytes!("../../../../Fluo.App/Assets/fluo.png");

#[test]
fn profile_key_round_trip_never_touches_settings_or_outgoing_media_requests() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let test = "sample-only-secret";
    set_key(root, Some(test)).unwrap();
    assert_eq!(&**key(root).unwrap(), test);
    assert!(
        !grid::load(root)
            .unwrap()
            .windows(test.len())
            .any(|p| p == test.as_bytes())
    );
    assert!(!root.join("settings.json").exists());
    assert!(set_key(root, Some("bad\nkey")).is_err());
    let client = client().unwrap();
    let req = api_request(&client, root, Route::Search("夏 / ?#")).unwrap();
    assert_eq!(req.url().host_str(), Some("www.steamgriddb.com"));
    assert!(
        req.url()
            .as_str()
            .ends_with("/autocomplete/%E5%A4%8F%20%2F%20%3F%23")
    );
    assert_eq!(req.headers()["authorization"], "Bearer sample-only-secret");
    assert!(!format!("{req:?}").contains(test));
    let image = one_image();
    let cdn = media_request(&client, &image).unwrap();
    assert!(cdn.headers().get("authorization").is_none());
    assert!(api_request(&client, root, Route::Search("..")).is_err());
    let by_id = api_request(&client, root, Route::Steam(120)).unwrap();
    assert_eq!(by_id.url().path(), "/api/v2/games/steam/120");
    for (kind, path) in [(ArtKind::Cover, "grids"), (ArtKind::Banner, "heroes")] {
        let req = api_request(&client, root, Route::Art(20, kind)).unwrap();
        assert_eq!(req.url().path(), format!("/api/v2/{path}/game/20"));
    }
    set_key(root, None).unwrap();
    assert!(key(root).is_err());
}
fn one_image() -> grid::Image {
    grid::images(&json!({"success":true,"data":[{"url":"https://cdn2.steamgriddb.com/grid/0123456789abcdef0123456789abcdef.png","width":600,"height":900,"nsfw":false}]}),ArtKind::Cover).unwrap().remove(0)
}

#[test]
fn late_search_or_download_never_replaces_the_active_pick() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    let expected = db.art_state(game, ArtKind::Cover).unwrap();
    let session = Session::default();
    let begin = |id: &str| {
        session
            .start(id, game, ArtKind::Cover, expected.clone())
            .unwrap()
    };
    let old = begin("old");
    let ticket = begin("pick");
    assert!(session.commit(&old, |_| Ok(())).is_err());
    session.close("old").unwrap();
    let games = grid::games(&json!({"success":true,"data":[{"id":7,"name":"Summer"}]})).unwrap();
    session
        .commit(&ticket, |s| {
            s.games = games;
            Ok(())
        })
        .unwrap();
    assert!(session.art_route("pick", 2).is_err());
    let (pick, route) = session.art_route("pick", 0).unwrap();
    assert!(matches!(route, Route::Art(7, ArtKind::Cover)));
    session
        .commit(&pick, |s| {
            s.images = vec![one_image()];
            Ok(())
        })
        .unwrap();
    assert!(session.image("pick", 2).is_err());
    let (view, _) = session.image("pick", 0).unwrap();
    session.close("pick").unwrap();
    assert!(session.stage(&view, SAMPLE.to_vec()).is_err());
    assert!(session.save(root, "pick").is_err());
    let current = begin("selected");
    assert!(session.stage(&current, b"broken".to_vec()).is_err());
    session.stage(&current, SAMPLE.to_vec()).unwrap();
    assert!(session.save(root, "old").is_err());
    session.save(root, "selected").unwrap();
    assert!(session.save(root, "selected").is_err());
    assert_eq!(db.art_bytes(root, game, ArtKind::Cover).unwrap(), SAMPLE);
}
