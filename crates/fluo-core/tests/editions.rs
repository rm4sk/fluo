use fluo_core::{
    Library,
    editions::{fetch, page_query, parse},
    vndb::metadata,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::tempdir;

fn response() -> Value {
    json!({"results":[{
        "id":"r56","title":"Лето","released":"2026-07-14","official":false,"minage":15,"patch":true,"freeware":true,
        "languages":[{"lang":"en","mtl":false},{"lang":"ru","mtl":true},{"lang":"en","mtl":false}],
        "platforms":["win"],"vns":[{"id":"v555","rtype":"trial"},{"id":"v42","rtype":"complete"}],
        "producers":[{"publisher":true,"name":"Studio"},{"publisher":true,"name":"Studio"},{"developer":true,"name":"Team"}]
    },{"id":"r58","title":"Trial","vns":[{"id":"v42","rtype":"trial"}]}],"more":true})
}

#[test]
fn parses_official_patch_flags_language_platform_and_relation() {
    let (rows, more) = parse("v42", &response()).unwrap();
    assert!(more);
    assert_eq!(rows.len(), 2);
    let rel = &rows[0];
    assert_eq!(rel.id, "r56");
    assert_eq!(rel.languages, ["en", "ru"]);
    assert_eq!(rel.platforms, ["win"]);
    assert!(rel.patch && rel.mtl && !rel.official && rel.freeware);
    assert_eq!(rel.publishers, ["Studio"]);
    assert_eq!(rel.developers, ["Team"]);
    assert_eq!(rel.rtype.as_deref(), Some("complete"));
    assert!(rows[1].official);
    assert!(parse("v42", &json!({"message":"retry"})).is_err());
    assert!(
        parse("v42", &json!({"results":[{"id":"r4","vns":[{"id":"v9"}]}]}))
            .unwrap()
            .0
            .is_empty()
    );
}

#[test]
fn loads_at_most_three_pages_ignores_duplicates_and_supports_cancellation() {
    assert!(page_query("v42", 4).is_err());
    assert!(page_query("other", 1).is_err());
    let mut calls = 0;
    let rows = fetch(
        "v42",
        |body| {
            calls += 1;
            assert_eq!(body["filters"], json!(["vn", "=", ["id", "=", "v42"]]));
            assert_eq!(body["page"], calls);
            assert_eq!(body["results"], 100);
            Ok(response())
        },
        || false,
    )
    .unwrap();
    assert_eq!(calls, 3);
    assert_eq!(rows.len(), 2);
    assert!(fetch("v42", |_| panic!("cancelled"), || true).is_err());
}

#[test]
fn chosen_release_round_trips_without_overriding_manual_translator() {
    let tmp = tempdir().unwrap();
    let mut db = Library::open(tmp.path()).unwrap();
    let id = db.add_game("Custom", r"Z:\Fake", "Story.exe").unwrap();
    let meta = metadata(
        "v42",
        &json!({"results":[{"id":"v42","title":"Summer"}]}),
        None,
    )
    .unwrap();
    db.link_vn(id, None, "v42", "keep", Some(meta)).unwrap();
    let rel = parse("v42", &response()).unwrap().0.remove(0);
    assert!(db.set_edition(id, "v7", Some(&rel)).is_err());
    db.set_edition(id, "v42", Some(&rel)).unwrap();
    let loaded = db.edition(id, "v42").unwrap().unwrap();
    assert_eq!(loaded, rel);
    assert_eq!(
        db.edition_link(id, "v42", &rel.id).unwrap(),
        format!("https://vndb.org/{}", rel.id)
    );
    for bad in [
        "r0",
        "r99999999",
        "v42",
        "r42?x",
        "https://example.invalid",
        "r1/../r2",
    ] {
        assert!(db.edition_link(id, "v42", bad).is_err());
    }
    assert!(db.edition_link(id, "v1", &rel.id).is_err());
    let json = serde_json::to_value(loaded).unwrap();
    assert_eq!(json["Rtype"], "complete");
    assert_eq!(json["Mtl"], true);
    assert_eq!(json["MinAge"], 15);
    assert_eq!(
        db.snapshot().unwrap().games[0].metadata.translators,
        ["Studio"]
    );
    let conn = Connection::open(tmp.path().join("library.db")).unwrap();
    conn.execute_batch("UPDATE games SET translator='Hand'")
        .unwrap();
    assert_eq!(
        db.snapshot().unwrap().games[0].metadata.translators,
        ["Hand"]
    );
    db.set_edition(id, "v42", None).unwrap();
    assert!(db.edition(id, "v42").unwrap().is_none());
    assert!(db.edition_link(id, "v42", &rel.id).is_err());
    assert_eq!(
        db.snapshot().unwrap().games[0].metadata.translators,
        ["Hand"]
    );
}
