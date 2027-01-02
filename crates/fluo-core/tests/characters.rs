use fluo_core::{
    Library,
    vndb::{
        self,
        characters::{fetch, view},
    },
};
use serde_json::{Value, json};
use std::cell::Cell;
use tempfile::tempdir;

fn page() -> Value {
    json!({"more":false,"results":[
      {"id":"c12","name":"Secret","vns":[{"id":"v4","role":"main","spoiler":2}]},
      {"id":"c3","name":"No match","vns":[{"id":"v56","role":"primary"}]},
      {"id":"c17","name":"Lina","original":"リナ","aliases":["Lin"],"age":23,"birthday":[8,12],
      "description":"[i]Guide[/i] [spoiler]Plot [spoiler]nested[/spoiler][/spoiler]",
      "vns":[{"id":"v4","role":"side","spoiler":0},{"id":"v4","role":"main","spoiler":1},{"id":"v4","role":"main","spoiler":0}],
      "image":{"url":"https://example.invalid/a","sexual":0,"violence":0},
      "sex":["f","m"],"traits":[{"id":"i4","name":"Calm","group_name":"Personality","spoiler":0},
      {"id":"i5","name":"Hidden","group_name":"Role","spoiler":1},{"id":"i6","name":"Restricted","group_name":"Sexual","spoiler":0}]},
      {"id":"c2","name":"Al","vns":[{"id":"v4","role":"main","spoiler":0}]}
    ]})
}
fn actors() -> Value {
    let va = json!({"character":{"id":"c17"},"staff":{"id":"s2","name":"Demo Actor","original":"テスト"},"note":"Demo"});
    json!({"results":[{"va":[va,va,{"character":{"id":"c456"},"staff":{"name":"Not linked","id":"s33"}}]}]})
}
#[test]
fn characters_match_only_the_requested_vn_preserve_spoilers_in_cache_and_sort_by_role() {
    let mut routes = vec![];
    let list = fetch(
        "v4",
        |route, b| {
            routes.push(route);
            if route == "character" {
                assert_eq!(b["filters"], json!(["vn", "=", ["id", "=", "v4"]]));
                assert_eq!(b["results"], 100);
                let mut rows = page();
                rows["more"] = json!(b["page"] == 1);
                Ok(rows)
            } else {
                assert_eq!(b["filters"], json!(["id", "=", "v4"]));
                Ok(actors())
            }
        },
        || false,
    )
    .unwrap();
    assert_eq!(routes, vec!["character", "character", "vn"]);
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["Id"], "c2");
    assert_eq!(list[1]["Id"], "c17");
    assert_eq!(list[1]["Role"], "main");
    assert_eq!(list[1]["VoiceActors"].as_array().unwrap().len(), 1);
    assert_eq!(list[1]["VoiceActors"][0]["Name"], "Demo Actor");
    assert_eq!(list[1]["SexSpoiler"], "m");
    assert_eq!(list[1]["Birthday"], json!([8, 12]));
    let doc = json!({"Characters":list,"CharactersVersion":2,"Tags":[
        {"Name":"Plot twist","Category":"cont","Spoiler":1,"Rating":2},
        {"Name":"Restricted","Category":"ero","Spoiler":0,"Rating":2},
        {"Name":"Friendship","Category":"cont","Spoiler":0,"Rating":1.5}]});
    let safe = view(&doc, false, false);
    assert_eq!(safe["people"].as_array().unwrap().len(), 2);
    assert_eq!(safe["people"][1]["description"], "Guide");
    assert_eq!(safe["people"][1]["sex"], "f");
    assert_eq!(safe["hidden"], 1);
    assert_eq!(safe["tags"][0]["name"], "Friendship");
    for absent in [
        "Plot",
        "Secret",
        "Restricted",
        "Hidden",
        "example.invalid",
        "[spoiler]",
    ] {
        assert!(!safe.to_string().contains(absent), "{absent}");
    }
    let full = view(&doc, true, true);
    assert_eq!(full["people"][1]["description"], "Guide Plot nested");
    assert_eq!(full["people"][1]["sex"], "m");
    assert_eq!(full["people"][2]["name"], "Secret");
    assert!(full.to_string().contains("Restricted"));
    assert!(!full.to_string().contains("example.invalid"));
}

#[test]
fn failures_avoid_partial_writes_and_voice_unavailability_does_not_hide_the_cast() {
    let stopped = Cell::new(false);
    assert!(
        fetch(
            "v4",
            |_, _| {
                stopped.set(true);
                Ok(page())
            },
            || stopped.get()
        )
        .is_err()
    );
    assert!(fetch("v4", |_, _| Ok(json!({"more":true,"results":[]})), || false).is_err());
    assert!(fetch("v4", |_, _| Ok(json!({"error":"bad"})), || false).is_err());
    assert!(fetch("invalid", |_, _| panic!(), || false).is_err());
    let list = fetch(
        "v4",
        |route, _| {
            if route == "vn" {
                Err(fluo_core::Error::Invalid("not supported"))
            } else {
                Ok(page())
            }
        },
        || false,
    )
    .unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[1]["VoiceActors"], json!([]));
}

#[test]
fn vndb_links_only_open_visible_entries_in_the_current_games_cache() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    let mut metadata =
        vndb::metadata("v4", &json!({"results":[{"id":"v4","title":"Test"}]}), None).unwrap();
    metadata["Tags"] = json!([
        {"Id":"g4","Name":"Friendship","Category":"cont","Rating":2},
        {"Id":"g5","Name":"Spoiler","Category":"tech","Spoiler":1,"Rating":2},
        {"Id":"g6","Name":"Filtered","Category":"ero","Rating":2},
        {"Id":"g7","Name":"Unrated","Category":"cont","Rating":0},
        {"Id":"g4/../../","Name":"Broken","Category":"tech","Rating":2},
        {"Id":"c55","Name":"Wrong type","Category":"cont","Rating":2},
        {"Name":"Old cache","Rating":1}
    ]);
    db.link_vn(game, None, "v4", "keep", Some(metadata))
        .unwrap();
    let list = fetch(
        "v4",
        |route, _| Ok(if route == "vn" { actors() } else { page() }),
        || false,
    )
    .unwrap();
    db.save_characters(game, "v4", &list).unwrap();
    let safe = db.character_view(game, "v4", false, false).unwrap();
    assert_eq!(safe["tags"][0]["id"], "g4");
    for tag in safe["tags"].as_array().unwrap().iter().skip(1) {
        assert!(tag["id"].is_null());
    }
    let link = |id, spoilers, explicit| db.cast_link(game, "v4", id, spoilers, explicit);
    assert_eq!(link("c17", false, false).unwrap(), "https://vndb.org/c17");
    assert_eq!(link("g4", false, false).unwrap(), "https://vndb.org/g4");
    for id in ["g5", "g6", "c12"] {
        assert!(link(id, false, false).is_err());
    }
    assert!(link("g6", true, false).is_err());
    assert!(link("g5", false, true).is_err());
    assert!(link("g5", true, false).is_ok());
    assert!(link("c12", true, false).is_ok());
    assert!(link("g6", false, true).is_ok());
    for id in [
        "c55",
        "g7",
        "g0",
        "g04",
        "g4/../../",
        "g+4",
        "c3",
        "v4",
        "https://example.org",
        "g4294967296",
    ] {
        assert!(link(id, true, true).is_err(), "{id}");
    }
    assert!(db.cast_link(game, "v5", "g4", true, true).is_err());
    assert!(db.cast_link(game + 1, "v4", "c17", true, true).is_err());
    db.unlink_vn(game, "v4").unwrap();
    assert!(db.cast_link(game, "v4", "c17", true, true).is_err());
}

#[test]
fn stale_binding_rejects_download_and_character_translation_uses_the_visible_text() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
    let mut metadata =
        vndb::metadata("v4", &json!({"results":[{"id":"v4","title":"Test"}]}), None).unwrap();
    metadata["Extra"] = json!("preserve");
    db.link_vn(game, None, "v4", "keep", Some(metadata))
        .unwrap();
    let list = fetch(
        "v4",
        |route, _| Ok(if route == "vn" { actors() } else { page() }),
        || false,
    )
    .unwrap();
    db.save_characters(game, "v4", &list).unwrap();
    assert_eq!(
        db.character_description(game, "v4", "c17", false).unwrap(),
        "Guide"
    );
    assert_eq!(
        db.character_description(game, "v4", "c17", true).unwrap(),
        "Guide Plot nested"
    );
    assert!(db.character_description(game, "v4", "c12", false).is_err());
    let cached = db.cached_vn("v4").unwrap().unwrap();
    assert_eq!(cached["CharactersVersion"], 2);
    assert_eq!(cached["Extra"], "preserve");
    db.unlink_vn(game, "v4").unwrap();
    assert!(db.save_characters(game, "v4", &[]).is_err());
    assert!(db.character_description(game, "v4", "c17", false).is_err());
    assert_eq!(db.cached_vn("v4").unwrap().unwrap(), cached);
}
