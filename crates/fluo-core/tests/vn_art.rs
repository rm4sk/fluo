use fluo_core::{ArtKind, Library, Settings, backup, vndb};
use serde_json::json;
use tempfile::tempdir;
const SAMPLE: &[u8] = include_bytes!("../../../Fluo.App/Assets/fluo.png");
fn meta(url: &str) -> serde_json::Value {
    vndb::metadata(
        "v27",
        &json!({"results":[{
            "id":"v27","title":"Winter","image":{"url":url,"sexual":0},
            "screenshots":[
                {"url":"https://t.vndb.org/sf/12/12312.jpg","sexual":0.5,"violence":0},
                {"url":"https://t.vndb.org/sf/13/12313.jpg","sexual":0,"violence":1.0},
                {"url":"https://t.vndb.org/sf/14/12314.jpg","sexual":0.2,"violence":0.2}
            ]
        }]}),
        None,
    )
    .unwrap()
}
fn frames() -> serde_json::Value {
    let mut cache = meta("https://t.vndb.org/cv/15/12315.jpg");
    cache["Screenshots"].as_array_mut().unwrap().extend([
        json!({"Url":"https://t.vndb.org/sf/14/12314.jpg","Sexual":0,"Violence":0}),
        json!({"Url":"https://t.vndb.org/sf/10/110.jpg","Sexual":0}),
        json!({"Url":"https://t.vndb.org/sf/11/111.jpg","Sexual":-1,"Violence":0}),
        json!({"Url":"https://t.vndb.org/cv/13/113.jpg","Sexual":0,"Violence":0}),
        json!({"Url":"https://host.invalid/sf/15/115.jpg","Sexual":0,"Violence":0}),
        json!({"Url":"https://t.vndb.org/sf/16/116.png","Sexual":0,"Violence":0}),
    ]);
    cache
}

#[test]
fn selected_frame_is_pinned_even_when_pixels_match_the_default() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    db.link_vn(game, None, "v27", "keep", Some(frames()))
        .unwrap();
    let kind = ArtKind::Banner;
    let default = db.vn_art(game, "v27", kind).unwrap().unwrap();
    db.save_vn_art(root, &default, SAMPLE).unwrap();
    let before = db.art_state(game, kind).unwrap();
    let choices = db.banner_choices(game, "v27", &before).unwrap();
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].url(), default.url());
    assert_eq!(choices[1].url(), "https://t.vndb.org/sf/16/116.png");
    assert!(db.banner_choices(game, "v28", &before).is_err());
    db.save_vn_art(root, &choices[1], SAMPLE).unwrap();
    let pinned = db.art_state(game, kind).unwrap();
    assert!(pinned.custom);
    assert!(db.vn_art(game, "v27", kind).unwrap().is_none());
    assert!(db.banner_choices(game, "v27", &before).is_err());
    assert!(db.save_vn_art(root, &choices[0], SAMPLE).is_err());
    let reset = db
        .replacement_art(game, "v27", kind, &pinned)
        .unwrap()
        .unwrap();
    db.save_vn_art(root, &reset, SAMPLE).unwrap();
    assert!(!db.art_state(game, kind).unwrap().custom);
}

#[test]
fn selection_rechecks_the_exact_link_and_ratings_before_publishing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    db.link_vn(game, None, "v27", "keep", Some(frames()))
        .unwrap();
    let before = db.art_state(game, ArtKind::Banner).unwrap();
    let choices = db.banner_choices(game, "v27", &before).unwrap();
    let mut cache = frames();
    cache["Screenshots"][8]["Sexual"] = json!(0.5);
    db.link_vn(game, Some("v27"), "v27", "keep", Some(cache))
        .unwrap();
    assert!(db.save_vn_art(root, &choices[1], SAMPLE).is_err());
    db.unlink_vn(game, "v27").unwrap();
    assert!(db.save_vn_art(root, &choices[0], SAMPLE).is_err());
    assert_eq!(db.art_state(game, ArtKind::Banner).unwrap(), before);
    assert!(!root.join("Banners").exists());
}

#[test]
fn explicit_vndb_reset_is_checked_and_preserves_a_custom_image_if_fetch_fails() {
    let d = tempdir().unwrap();
    let root = d.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    db.link_vn(
        id,
        None,
        "v27",
        "keep",
        Some(meta("https://t.vndb.org/cv/15/12315.jpg")),
    )
    .unwrap();
    let local = root.join("original.png");
    std::fs::write(&local, SAMPLE).unwrap();
    for kind in [ArtKind::Cover, ArtKind::Banner] {
        db.import_art(root, id, kind, &local).unwrap();
        let before = db.art_state(id, kind).unwrap();
        assert!(before.custom);
        assert!(db.vn_art(id, "v27", kind).unwrap().is_none());
        let reset = db
            .replacement_art(id, "v27", kind, &before)
            .unwrap()
            .unwrap();
        assert!(db.save_vn_art(root, &reset, b"bad response").is_err());
        assert_eq!(db.art_state(id, kind).unwrap(), before);
        db.import_art(root, id, kind, &local).unwrap();
        assert!(db.save_vn_art(root, &reset, SAMPLE).is_err());
        assert!(db.replacement_art(id, "v27", kind, &before).is_err());
        let latest = db.art_state(id, kind).unwrap();
        let reset = db
            .replacement_art(id, "v27", kind, &latest)
            .unwrap()
            .unwrap();
        db.save_vn_art(root, &reset, SAMPLE).unwrap();
        let result = db.art_state(id, kind).unwrap();
        assert!(!result.custom);
        assert_ne!(latest.path, result.path);
        assert!(db.vn_art(id, "v27", kind).unwrap().is_some());
        assert_eq!(db.art_bytes(root, id, kind).unwrap(), SAMPLE);
        assert!(db.save_vn_art(root, &reset, SAMPLE).is_err());
    }
    assert_eq!(std::fs::read(local).unwrap(), SAMPLE);
}

#[test]
fn validated_art_is_portable_and_cannot_replace_a_later_manual_choice() {
    let d = tempdir().unwrap();
    let root = d.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    let url = "https://t.vndb.org/cv/15/12315.jpg";
    db.link_vn(game, None, "v27", "keep", Some(meta(url)))
        .unwrap();
    let cover = db.vn_art(game, "v27", ArtKind::Cover).unwrap().unwrap();
    let banner = db.vn_art(game, "v27", ArtKind::Banner).unwrap().unwrap();
    assert_eq!(cover.url(), url);
    assert_eq!(banner.url(), "https://t.vndb.org/sf/14/12314.jpg");
    assert!(
        db.save_vn_art(root, &cover, b"<html>not an image</html>")
            .is_err()
    );
    assert!(db.snapshot().unwrap().games[0].cover.is_none());
    db.save_vn_art(root, &cover, SAMPLE).unwrap();
    db.save_vn_art(root, &banner, SAMPLE).unwrap();
    let game_row = &db.snapshot().unwrap().games[0];
    assert!(!game_row.custom_cover);
    assert!(game_row.cover.as_ref().unwrap().ends_with(".png"));
    let mut settings = Settings::load(root).unwrap();
    let mut p = settings.vndb_prefs();
    p.identify = false;
    p.refresh = false;
    p.images = true;
    settings.save_vndb(root, &p).unwrap();
    assert!(settings.local_vndb(root).unwrap().images);
    let backup = d.path().join("art.fluobackup");
    backup::create(root, &backup, false).unwrap();
    let copy = backup::stage(&backup, root).unwrap();
    assert!(
        Settings::load(copy.path())
            .unwrap()
            .local_vndb(copy.path())
            .is_none()
    );
    let restored = Library::inspect(copy.path()).unwrap();
    for kind in [ArtKind::Cover, ArtKind::Banner] {
        assert_eq!(restored.art_bytes(copy.path(), game, kind).unwrap(), SAMPLE);
    }
    let next = db.vn_art(game, "v27", ArtKind::Cover).unwrap().unwrap();
    db.save_vn_art(root, &next, SAMPLE).unwrap();
    assert_eq!(db.snapshot().unwrap().games[0].cover, game_row.cover);
    let file = root.join("local.png");
    std::fs::write(&file, SAMPLE).unwrap();
    db.import_art(root, game, ArtKind::Cover, &file).unwrap();
    assert!(db.vn_art(game, "v27", ArtKind::Cover).unwrap().is_none());
    assert!(db.save_vn_art(root, &next, SAMPLE).is_err());
    assert!(db.snapshot().unwrap().games[0].custom_cover);
    let old = db.vn_art(game, "v27", ArtKind::Banner).unwrap().unwrap();
    db.unlink_vn(game, "v27").unwrap();
    assert!(db.save_vn_art(root, &old, SAMPLE).is_err());
}
#[test]
fn a_restored_metadata_record_cannot_choose_arbitrary_servers_or_unrelated_paths() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    let mut previous = None;
    for url in [
        "https://t.vndb.org.evil.invalid/cv/11/11.png",
        "https://t.vndb.org@host.invalid/cv/11/11.jpg",
        "https://t.vndb.org/cv/11/11.jpg?token=private",
        "http://t.vndb.org/cv/11/11.jpg",
        "https://t.vndb.org/cv/11/../11.jpg",
        "file:///test.png",
        "https://127.0.0.1/cv/11/11.jpg",
        "https://t.vndb.org/cv/11/11.svg",
        "https://t.vndb.org/sf/11/11.jpg",
    ] {
        db.link_vn(game, previous, "v27", "keep", Some(meta(url)))
            .unwrap();
        previous = Some("v27");
        assert!(
            db.vn_art(game, "v27", ArtKind::Cover).unwrap().is_none(),
            "{url}"
        );
    }
    let mut metadata = meta("https://t.vndb.org/cv/11/11.jpg");
    metadata["Screenshots"] = json!([{"Url":"https://t.vndb.org/sf/12/12.jpg"}]);
    db.link_vn(game, previous, "v27", "keep", Some(metadata))
        .unwrap();
    assert!(db.vn_art(game, "v27", ArtKind::Banner).unwrap().is_none());
}

fn refreshed() -> serde_json::Value {
    json!({"results":[{
        "id":"v27", "title":"New title", "image":{"url":"https://t.vndb.org/cv/51/151.jpg","sexual":1.5},
        "screenshots":[
            {"url":"https://t.vndb.org/sf/50/150.jpg","sexual":1.3,"violence":0},
            {"url":"https://t.vndb.org/sf/51/151.jpg","sexual":0,"violence":0.2}
        ]
    }]})
}

#[test]
fn fresh_defaults_replace_only_the_confirmed_slot_and_its_media_metadata() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db
        .add_game("Personal title", r"Z:\Test", "game.exe")
        .unwrap();
    let mut original = frames();
    original["ExtensionData"] = json!({"Keep":42});
    db.link_vn(game, None, "v27", "keep", Some(original.clone()))
        .unwrap();
    let file = root.join("mine.png");
    std::fs::write(&file, SAMPLE).unwrap();
    for kind in [ArtKind::Cover, ArtKind::Banner] {
        db.import_art(root, game, kind, &file).unwrap();
    }
    for (kind, other, segment) in [
        (ArtKind::Cover, ArtKind::Banner, "cv"),
        (ArtKind::Banner, ArtKind::Cover, "sf"),
    ] {
        let before = db.art_state(game, kind).unwrap();
        let other_state = db.art_state(game, other).unwrap();
        let old_cache = db.cached_vn("v27").unwrap().unwrap();
        let plan = db.plan_art_reset(game, "v27", kind, &before).unwrap();
        let query = plan.query().unwrap();
        assert_eq!(query["filters"], json!(["id", "=", "v27"]));
        assert!(!query.to_string().contains("Personal"));
        let reset = plan.resolve(&refreshed()).unwrap().unwrap();
        assert_eq!(
            reset.image().url(),
            format!("https://t.vndb.org/{segment}/51/151.jpg")
        );
        assert!(db.save_art_reset(root, &reset, b"bad").is_err());
        assert_eq!(db.art_state(game, kind).unwrap(), before);
        assert_eq!(db.cached_vn("v27").unwrap().unwrap(), old_cache);
        db.save_art_reset(root, &reset, SAMPLE).unwrap();
        assert_eq!(db.art_state(game, other).unwrap(), other_state);
        let after = db.art_state(game, kind).unwrap();
        assert!(!after.custom);
        assert_ne!(before.path, after.path);
        assert!(
            fluo_core::storage_path(root, before.path.as_ref().unwrap())
                .unwrap()
                .exists()
        );
        assert_eq!(
            db.vn_art(game, "v27", kind).unwrap().unwrap().url(),
            reset.image().url()
        );
        let meta = db.cached_vn("v27").unwrap().unwrap();
        for field in ["Title", "FetchedUtc", "ExtensionData"] {
            assert_eq!(meta[field], original[field]);
        }
        let untouched = if kind == ArtKind::Cover {
            "Screenshots"
        } else {
            "ImageUrl"
        };
        assert_eq!(meta[untouched], old_cache[untouched]);
        assert_eq!(meta["ImageSexual"], 1.5);
        assert!(db.save_art_reset(root, &reset, SAMPLE).is_err());
    }
}

#[test]
fn reset_refuses_stale_cache_wrong_vn_and_foreign_hosts_before_writing() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Old", r"Z:\Test", "game.exe").unwrap();
    db.link_vn(game, None, "v27", "keep", Some(frames()))
        .unwrap();
    let kind = ArtKind::Cover;
    let before = db.art_state(game, kind).unwrap();
    assert!(db.plan_art_reset(game, "v42", kind, &before).is_err());
    let mut bad = refreshed();
    bad["results"][0]["image"]["url"] = json!("https://example.invalid/cv/04/104.jpg");
    assert!(
        db.plan_art_reset(game, "v27", kind, &before)
            .unwrap()
            .resolve(&bad)
            .unwrap()
            .is_none()
    );
    bad["results"][0]["id"] = json!("v42");
    assert!(
        db.plan_art_reset(game, "v27", kind, &before)
            .unwrap()
            .resolve(&bad)
            .is_err()
    );
    let prepared = || {
        db.plan_art_reset(game, "v27", kind, &before)
            .unwrap()
            .resolve(&refreshed())
            .unwrap()
            .unwrap()
    };
    let reset = prepared();
    let changed = meta("https://t.vndb.org/cv/11/111.jpg");
    db.link_vn(game, Some("v27"), "v27", "keep", Some(changed.clone()))
        .unwrap();
    assert!(db.save_art_reset(root, &reset, SAMPLE).is_err());
    assert_eq!(
        db.cached_vn("v27").unwrap().unwrap()["ImageUrl"],
        changed["ImageUrl"]
    );
    assert_eq!(db.art_state(game, kind).unwrap(), before);
    let next = db
        .plan_art_reset(game, "v27", kind, &before)
        .unwrap()
        .resolve(&refreshed())
        .unwrap()
        .unwrap();
    db.unlink_vn(game, "v27").unwrap();
    assert!(db.save_art_reset(root, &next, SAMPLE).is_err());
    assert_eq!(db.art_state(game, kind).unwrap(), before);
}

#[test]
fn reset_can_rebuild_missing_legacy_metadata_or_refresh_an_unchanged_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("Legacy", r"Z:\Test", "game.exe").unwrap();
    db.link_vn(game, None, "v27", "keep", Some(frames()))
        .unwrap();
    let raw = rusqlite::Connection::open(root.join("library.db")).unwrap();
    raw.execute("DELETE FROM vn_meta WHERE vndb_id='v27'", [])
        .unwrap();
    let kind = ArtKind::Cover;
    let before = db.art_state(game, kind).unwrap();
    let plan = db.plan_art_reset(game, "v27", kind, &before).unwrap();
    assert_eq!(plan.query().unwrap(), vndb::details_query("v27").unwrap());
    let reset = plan.resolve(&refreshed()).unwrap().unwrap();
    db.save_art_reset(root, &reset, SAMPLE).unwrap();
    let state = db.art_state(game, kind).unwrap();
    assert!(state.path.is_some());
    assert_eq!(db.cached_vn("v27").unwrap().unwrap()["Title"], "New title");
    let mut updated = refreshed();
    updated["results"][0]["image"]["url"] = json!("https://t.vndb.org/cv/19/119.jpg");
    let reset = db
        .plan_art_reset(game, "v27", kind, &state)
        .unwrap()
        .resolve(&updated)
        .unwrap()
        .unwrap();
    db.save_art_reset(root, &reset, SAMPLE).unwrap();
    assert_eq!(db.art_state(game, kind).unwrap(), state);
    assert_eq!(
        db.cached_vn("v27").unwrap().unwrap()["ImageUrl"],
        "https://t.vndb.org/cv/19/119.jpg"
    );
    assert_eq!(std::fs::read_dir(root.join("Covers")).unwrap().count(), 1);
}
