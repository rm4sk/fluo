use fluo_core::{ArtKind, ArtState, Library};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
const PNG: &[u8] = include_bytes!("../../../Fluo.App/Assets/fluo.png");

fn game() -> (TempDir, Library, i64) {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let id = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    let meta = fluo_core::vndb::metadata(
        "v42",
        &json!({"results":[{"id":"v42","title":"Demo"}]}),
        None,
    )
    .unwrap();
    db.link_vn(id, None, "v42", "keep", Some(meta)).unwrap();
    (dir, db, id)
}
fn art(n: i32) -> Value {
    json!({"url":format!("https://t.vndb.org/rl/01/{n}.jpg"),"type":"pkgfront","dims":[300,400],"sexual":0,"violence":0,"vn":null})
}
fn release() -> Value {
    let mut foreign = art(301);
    foreign["vn"] = json!("v7");
    let mut wide = art(401);
    wide["type"] = json!("pkgcontent");
    wide["dims"] = json!([900, 480]);
    let mut alt = art(501);
    alt["url"] = json!("https://t.vndb.org/cv/01/501.jpg");
    alt["type"] = json!("dig");
    alt["vn"] = json!("v42");
    json!({"results":[
        {"id":"r1","vns":[{"id":"v8"}],"images":[art(101)]},
        {"id":"r2","title":"夏","languages":[{"lang":"ja"},{"lang":"en"}],"vns":[{"id":"v42"},{"id":"v7"}],
        "images":[art(201),foreign,wide,alt,art(201)]}
    ]})
}
#[test]
fn filters_shape_type_and_vn_in_bundles_and_never_sends_urls_to_the_webview() {
    let (_dir, db, id) = game();
    for kind in [ArtKind::Cover, ArtKind::Banner] {
        let expected = db.art_state(id, kind).unwrap();
        let list = db
            .edition_art(id, "v42", kind, &expected, |body| {
                assert_eq!(body["filters"], json!(["vn", "=", ["id", "=", "v42"]]));
                assert_eq!(body["results"], 100);
                assert!(!body.to_string().contains("Demo"));
                Ok(release())
            })
            .unwrap();
        let payload = serde_json::to_value(&list).unwrap();
        assert_eq!(payload[0]["id"], "r2");
        assert_eq!(payload[0]["title"], "夏");
        assert_eq!(payload[0]["languages"], json!(["ja", "en"]));
        assert!(!payload.to_string().contains("https"));
        if kind == ArtKind::Cover {
            assert_eq!(list.len(), 2);
            assert!(list[1].art.url().ends_with("/501.jpg"));
        } else {
            assert_eq!(list.len(), 1);
            assert!(list[0].art.url().ends_with("/401.jpg"));
        }
    }
}

#[test]
fn unsafe_missing_or_malformed_fields_are_rejected_before_fetching_media() {
    let (_dir, db, id) = game();
    let expected = db.art_state(id, ArtKind::Cover).unwrap();
    for (field, bad) in [
        ("type", json!("pkgback")),
        ("sexual", json!(0.5)),
        ("violence", json!(1.0)),
        ("sexual", Value::Null),
        ("dims", json!([0, 5])),
        ("dims", json!([10000, 11000])),
        ("dims", json!([-1, 90])),
        (
            "url",
            json!("https://t.vndb.org@host.invalid/rl/01/201.jpg"),
        ),
        ("url", json!("https://t.vndb.org/rl/xx/1.jpg")),
        ("url", json!("https://t.vndb.org/rl/01/201.png?extra")),
        ("url", json!("https://t.vndb.org/sf/01/201.jpg")),
    ] {
        let mut row = art(201);
        row[field] = bad;
        let mut data = release();
        data["results"][1]["images"] = json!([row]);
        assert!(
            db.edition_art(id, "v42", ArtKind::Cover, &expected, |_| Ok(data))
                .unwrap()
                .is_empty(),
            "{field}"
        );
    }
}
#[test]
fn selected_release_art_pins_only_the_requested_game_and_slot_until_it_changes() {
    let (dir, mut db, id) = game();
    let root = dir.path();
    let kind = ArtKind::Cover;
    let expected = db.art_state(id, kind).unwrap();
    let stale = ArtState {
        path: None,
        custom: true,
    };
    assert!(
        db.edition_art(id, "v42", kind, &stale, |_| panic!("stale art"))
            .is_err()
    );
    assert!(
        db.edition_art(id, "v7", kind, &expected, |_| panic!("wrong game"))
            .is_err()
    );
    let list = db
        .edition_art(id, "v42", kind, &expected, |_| Ok(release()))
        .unwrap();
    assert!(db.save_vn_art(root, &list[0].art, b"broken").is_err());
    db.save_vn_art(root, &list[1].art, PNG).unwrap();
    assert!(db.art_state(id, kind).unwrap().custom);
    assert_eq!(db.art_bytes(root, id, kind).unwrap(), PNG);
    assert_eq!(db.art_state(id, ArtKind::Banner).unwrap(), expected);
    assert!(db.save_vn_art(root, &list[0].art, PNG).is_err());
    let list = db
        .edition_art(id, "v42", kind, &db.art_state(id, kind).unwrap(), |_| {
            Ok(release())
        })
        .unwrap();
    db.unlink_vn(id, "v42").unwrap();
    assert!(db.save_vn_art(root, &list[0].art, PNG).is_err());
}
