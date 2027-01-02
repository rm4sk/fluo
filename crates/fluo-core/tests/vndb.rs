use fluo_core::{Library, vndb::*};
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::tempdir;

#[test]
fn cached_details_preserve_the_first_twelve_distinct_aliases_and_exclude_hidden_data() {
    let mut doc = metadata("v42", &response(), None).unwrap();
    doc["Aliases"] = json!(["Sun", " Sun ", "Natsu", "夏", "Summer", null, 42, ""]);
    doc["ImageUrl"] = json!("https://example.invalid/private");
    doc["Characters"] = json!([{"Description":"Hidden"}]);
    let details = novel_details(&doc);
    assert_eq!(details["alternates"], json!(["Summer", "Лето", "Sun"]));
    assert_eq!(details["originalLanguages"], json!(["ja"]));
    assert_eq!(details["platforms"], json!(["win"]));
    assert_eq!(details["votes"], 15);
    assert_eq!(details["lengthCategory"], 3);
    assert_eq!(details["length"], 330);
    assert_eq!(details["rating"], 88.5);
    for bad in ["Hidden", "example.invalid", "секрет"] {
        assert!(!details.to_string().contains(bad));
    }
    doc["Aliases"] = json!((0..30).map(|id| format!("other-{id}")).collect::<Vec<_>>());
    let details = novel_details(&doc);
    assert_eq!(details["alternates"].as_array().unwrap().len(), 12);
    assert_eq!(details["alternates"][11], "other-9");
}

#[test]
fn sparse_or_broken_old_novel_metadata_does_not_invent_zeroes() {
    let details = novel_details(
        &json!({"Title":"Lina","Rating":150,"VoteCount":-1,"LengthMinutes":0,
        "LengthCategory":6,"AgeRating":0,"Languages":[null,"ja","ja"," en "]}),
    );
    assert_eq!(details["languages"], json!(["ja", "en"]));
    assert_eq!(details["age"], 0);
    for key in ["rating", "votes", "length", "lengthCategory", "fetched"] {
        assert!(details[key].is_null());
    }
    for key in ["alternates", "platforms", "originalLanguages"] {
        assert_eq!(details[key], json!([]));
    }
}

fn response() -> Value {
    json!({"results":[{
        "id":"v42","title":"Natsu","alttitle":"夏","released":"2020-07-14","votecount":15,
        "rating":88.5,"description":"[i]Лето[/i] [url=https://example.invalid]旅[/url]\r\n[spoiler]секрет[/spoiler]",
        "titles":[{"title":"Summer","lang":"en","main":true},{"title":"Лето","lang":"ru"}],
        "aliases":["Sun"],"developers":[{"name":"Sample Studio"}],
        "length_minutes":330,"length":3,"languages":["ja","en"],"olang":"ja","platforms":["win"],
        "tags":[
            {"id":"g96","name":"Romance","category":"cont","rating":1.5,"spoiler":0},
            {"id":"g104","name":"Comedy","category":"cont","rating":2.4,"spoiler":0},
            {"id":"g147","name":"Hidden","category":"cont","rating":2.7,"spoiler":1},
            {"id":"g789","name":"Low","category":"cont","rating":0.9,"spoiler":0}
        ]
    }]})
}
#[test]
fn accepts_ids_links_and_search_titles_but_never_local_paths() {
    for s in [
        "42",
        "V42",
        "https://vndb.org/v42",
        "vndb.org/v42/",
        "  v42  ",
    ] {
        assert_eq!(
            search_query(s).unwrap()["filters"],
            json!(["id", "=", "v42"])
        );
    }
    let body = search_query("Moon v2 edition").unwrap();
    assert_eq!(body["filters"], json!(["search", "=", "Moon v2 edition"]));
    assert_eq!(body["sort"], "searchrank");
    for s in [
        " ",
        r"C:\folder\game.exe",
        r"\\server\g",
        "https://other.invalid/v42",
        "v0",
    ] {
        assert!(search_query(s).is_err());
    }
    let list = candidates(&response()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "v42");
    assert_eq!(list[0].title, "Natsu");
    assert!(candidates(&json!({"error":"bad"})).is_err());
    assert!(metadata("v43", &response(), None).is_err());
    assert!(metadata("v42", &json!({"results":[]}), None).is_err());
}

#[test]
fn v171_fields_are_mapped_and_spoilers_stay_hidden() {
    let releases = json!({"results":[{"official":true,"minage":15,"producers":[{"publisher":true,"name":"A"}]},
        {"official":false,"minage":18,"producers":[{"publisher":true,"name":"A"},{"publisher":false,"name":"B"}]}]});
    let meta = metadata("v42", &response(), Some(&releases)).unwrap();
    assert_eq!(meta["VndbId"], "v42");
    assert_eq!(meta["Genres"], json!(["Комедия", "Романтика"]));
    assert_eq!(meta["Publishers"], json!(["A"]));
    assert_eq!(meta["AgeRating"], 15);
    assert_eq!(meta["OriginalLanguages"], json!(["ja"]));
    assert_eq!(meta["Description"], "Лето 旅");
    for (lang, title) in [
        ("romaji", "Natsu"),
        ("en", "Summer"),
        ("original", "夏"),
        ("ru", "Лето"),
    ] {
        assert_eq!(pick_title(&meta, lang).unwrap(), title);
    }
    let mut en = meta.clone();
    en["Titles"].as_array_mut().unwrap().pop();
    assert_eq!(pick_title(&en, "ru").unwrap(), "Summer");
    assert_eq!(
        plain_text("A[spoiler]B[SPOILER]C[/spoiler]D[/spoiler]E"),
        "AE"
    );
    assert_eq!(plain_text("A[spoiler]B"), "A");
}

#[test]
fn linking_is_atomic_and_preserves_manual_fields_and_other_cached_sections() {
    let tmp = tempdir().unwrap();
    let mut db = Library::open(tmp.path()).unwrap();
    let id = db.add_game("Custom", r"Z:\Fake", "Story.exe").unwrap();
    let c = Connection::open(tmp.path().join("library.db")).unwrap();
    c.execute_batch(
        "UPDATE games SET notes='note',translator='local',custom_cover=1,release_info='{}'",
    )
    .unwrap();
    let meta = metadata("v42", &response(), None).unwrap();
    assert!(db.link_vn(id, None, "v42", "keep", None).is_err());
    db.link_vn(id, None, "v42", "keep", Some(meta.clone()))
        .unwrap();
    let game = &db.snapshot().unwrap().games[0];
    assert_eq!(game.title, "Custom");
    assert_eq!(game.identify_state, 1);
    assert!(game.custom_cover);
    assert_eq!(game.notes.as_deref(), Some("note"));
    assert_eq!(game.metadata.translators, ["local"]);
    assert_eq!(game.metadata.tags, ["Comedy", "Romance"]);
    assert_eq!(game.metadata.genres, ["Комедия", "Романтика"]);
    let mut stored = meta.clone();
    stored["Characters"] = json!([{"Id":"c1"}]);
    stored["CharactersVersion"] = json!(2);
    stored["Future"] = json!(true);
    stored["Publishers"] = json!(["Keep"]);
    c.execute("UPDATE vn_meta SET json=?1", [stored.to_string()])
        .unwrap();
    c.execute_batch("UPDATE games SET release_info='{}'")
        .unwrap();
    assert!(
        db.link_vn(id, None, "v42", "ru", Some(meta.clone()))
            .is_err()
    );
    db.link_vn(id, Some("v42"), "v42", "ru", Some(meta))
        .unwrap();
    let json = db.cached_vn("v42").unwrap().unwrap();
    assert_eq!(json["Characters"], stored["Characters"]);
    assert_eq!(json["Future"], true);
    assert_eq!(json["Publishers"], stored["Publishers"]);
    let state = || {
        c.query_row("SELECT title,release_info FROM games", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .unwrap()
    };
    assert_eq!(state(), ("Лето".into(), Some("{}".into())));
    assert!(db.unlink_vn(id, "v999").is_err());
    db.unlink_vn(id, "v42").unwrap();
    assert_eq!(state(), ("Лето".into(), None));
    assert_eq!(db.snapshot().unwrap().games[0].identify_state, 4);
    for term in ["42", "Natsu", "SUMMER", "Лето", "夏", "sun"] {
        let local = db.search_cached(term).unwrap();
        assert_eq!(local.len(), 1);
        assert!(local[0].cached);
    }
    assert!(db.search_cached("not present").unwrap().is_empty());
    db.link_vn(id, None, "v42", "original", None).unwrap();
    assert_eq!(state().0, "夏");
}
