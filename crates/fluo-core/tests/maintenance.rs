use fluo_core::{
    Library, Settings,
    vndb::{
        self,
        maintenance::{Decision, Scope, recognize},
    },
};
use serde_json::json;
use tempfile::tempdir;
use time::{Duration, OffsetDateTime};

#[test]
fn jobs_require_a_local_grant_and_a_live_non_private_game() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let mut settings = Settings::load(dir).unwrap();
    let mut prefs = settings.vndb_prefs();
    assert_eq!(prefs.threshold, 92);
    assert_eq!(prefs.days, 30);
    assert!(settings.local_vndb(dir).is_none());
    settings.save_vndb(dir, &prefs).unwrap();
    assert_eq!(settings.local_vndb(dir).unwrap(), prefs);
    let restored = tempdir().unwrap();
    settings.save(restored.path()).unwrap();
    assert!(
        Settings::load(restored.path())
            .unwrap()
            .local_vndb(restored.path())
            .is_none()
    );
    prefs.days = 0;
    assert!(settings.save_vndb(dir, &prefs).is_err());
    prefs.days = 30;
    prefs.threshold = 59;
    assert!(settings.save_vndb(dir, &prefs).is_err());
    prefs.threshold = 92;
    let mut db = Library::open(dir).unwrap();
    let id = db.add_game("Demo", r"Z:\Fake\Demo", "sample.exe").unwrap();
    let manual = db
        .add_game("Manual", r"Z:\Fake\Manual", "game.exe")
        .unwrap();
    let con = rusqlite::Connection::open(dir.join("library.db")).unwrap();
    con.execute("UPDATE games SET identify_state=4 WHERE id=?1", [manual])
        .unwrap();
    let now = OffsetDateTime::now_utc();
    assert_eq!(
        db.vn_jobs(Scope::Maintenance, &prefs, now).unwrap().len(),
        1
    );
    let jobs = db.vn_jobs(Scope::Identify, &prefs, now).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, id);
    con.execute("UPDATE games SET hidden=1 WHERE id=?1", [id])
        .unwrap();
    assert!(!db.vn_current(&jobs[0]).unwrap());
    assert!(db.vn_jobs(Scope::Identify, &prefs, now).unwrap().is_empty());
    assert!(
        !db.apply_vn_job(&jobs[0], &prefs, Decision::Pending, None)
            .unwrap()
    );
    con.execute("UPDATE games SET hidden=0,is_missing=1 WHERE id=?1", [id])
        .unwrap();
    assert!(
        db.vn_jobs(Scope::Maintenance, &prefs, now)
            .unwrap()
            .is_empty()
    );
    con.execute("UPDATE games SET is_missing=0 WHERE id=?1", [id])
        .unwrap();
    let meta = vndb::metadata(
        "v23",
        &json!({"results":[{"id":"v23","title":"Formal"}]}),
        None,
    )
    .unwrap();
    assert!(
        db.apply_vn_job(
            &jobs[0],
            &prefs,
            Decision::Link("v23".into()),
            Some(meta.clone())
        )
        .unwrap()
    );
    assert_eq!(
        db.snapshot()
            .unwrap()
            .games
            .iter()
            .find(|g| g.id == id)
            .unwrap()
            .title,
        "Formal"
    );
    assert!(
        db.vn_jobs(Scope::Maintenance, &prefs, now)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.vn_jobs(Scope::Maintenance, &prefs, now + Duration::days(31))
            .unwrap()
            .len(),
        1
    );
    let update = db
        .vn_jobs(Scope::Refresh, &prefs, now)
        .unwrap()
        .pop()
        .unwrap();
    con.execute("UPDATE games SET title='Моё название' WHERE id=?1", [id])
        .unwrap();
    assert!(
        !db.apply_vn_job(
            &update,
            &prefs,
            Decision::Link("v23".into()),
            Some(meta.clone())
        )
        .unwrap()
    );
    let latest = db
        .vn_jobs(Scope::Refresh, &prefs, now)
        .unwrap()
        .pop()
        .unwrap();
    assert!(
        db.apply_vn_job(&latest, &prefs, Decision::Link("v23".into()), Some(meta))
            .unwrap()
    );
    db.unlink_vn(id, "v23").unwrap();
    assert_eq!(
        db.snapshot()
            .unwrap()
            .games
            .iter()
            .find(|g| g.id == id)
            .unwrap()
            .title,
        "Моё название"
    );
    assert!(
        db.vn_jobs(Scope::Maintenance, &prefs, now)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn matching_sends_only_folder_leaf_uses_aliases_and_keeps_ambiguity_for_the_user() {
    let d = tempdir().unwrap();
    let mut p = Settings::load(d.path()).unwrap().vndb_prefs();
    let mut db = Library::open(d.path()).unwrap();
    db.add_game("Secret title", r"Z:\Private\Summer_Trip [ENG]", "game.exe")
        .unwrap();
    let job = db
        .vn_jobs(Scope::Identify, &p, OffsetDateTime::now_utc())
        .unwrap()
        .pop()
        .unwrap();
    let search = |votes: i32| {
        json!({"results":[{"id":"v13","title":"Summer Trip","votecount":votes},
        {"id":"v14","title":"Natsu","titles":[{"latin":"Summer Trip"}],"votecount":5}]})
    };
    assert_eq!(
        recognize(
            &job,
            &p,
            |route, body| {
                assert_eq!(route, "vn");
                assert_eq!(body["filters"], json!(["search", "=", "Summer Trip"]));
                assert_eq!(body["results"], 10);
                Ok(search(12))
            },
            || false
        )
        .unwrap(),
        Decision::Pending
    );
    assert_eq!(
        recognize(&job, &p, |_, _| Ok(search(25)), || false).unwrap(),
        Decision::Link("v13".into())
    );
    let alias = json!({"results":[{"id":"v13","title":"Natsu","aliases":["Summer Trip"]}]});
    assert_eq!(
        recognize(&job, &p, |_, _| Ok(alias.clone()), || false).unwrap(),
        Decision::Link("v13".into())
    );
    p.threshold = 95;
    assert_eq!(
        recognize(&job, &p, |_, _| Ok(alias.clone()), || false).unwrap(),
        Decision::Pending
    );
    p.link = false;
    assert_eq!(
        recognize(&job, &p, |_, _| Ok(search(30)), || false).unwrap(),
        Decision::Pending
    );
    assert_eq!(
        recognize(&job, &p, |_, _| Ok(json!({"results":[]})), || false).unwrap(),
        Decision::NotFound
    );
    assert!(recognize(&job, &p, |_, _| panic!(), || true).is_err());
    assert!(
        recognize(
            &job,
            &p,
            |_, _| Ok(json!({"results":[{"id":null}]})),
            || false
        )
        .is_err()
    );
    assert!(db.apply_vn_job(&job, &p, Decision::Pending, None).unwrap());
    assert_eq!(db.snapshot().unwrap().games[0].identify_state, 2);
    assert!(
        db.vn_jobs(Scope::Maintenance, &p, OffsetDateTime::now_utc())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn exact_steam_link_precedes_search_and_fallback_uses_shorter_queries() {
    let d = tempdir().unwrap();
    let p = Settings::load(d.path()).unwrap().vndb_prefs();
    let mut db = Library::open(d.path()).unwrap();
    db.add_game("New", r"Z:\Demo\Summer Trip ~ Special Extra", "game.exe")
        .unwrap();
    let con = rusqlite::Connection::open(d.path().join("library.db")).unwrap();
    con.execute("UPDATE games SET steam_app_id=42", []).unwrap();
    let job = db
        .vn_jobs(Scope::Identify, &p, OffsetDateTime::now_utc())
        .unwrap()
        .pop()
        .unwrap();
    let exact=recognize(&job,&p,|route,b|{
        assert_eq!(route,"release");
        assert_eq!(b["filters"],json!(["extlink","=",["steam",42]]));
        Ok(json!({"more":false,"results":[{"vns":[{"id":"v3"}],"extlinks":[{"id":42,"name":"steam"}]}]}))
    },||false).unwrap();
    assert_eq!(exact, Decision::Link("v3".into()));
    let mut terms = vec![];
    let result = recognize(
        &job,
        &p,
        |route, b| {
            if route == "vn" {
                terms.push(b["filters"][2].as_str().unwrap().to_owned());
            }
            Ok(json!({"results":[],"more":false}))
        },
        || false,
    )
    .unwrap();
    assert_eq!(result, Decision::NotFound);
    assert_eq!(
        terms,
        vec![
            "Summer Trip ~ Special Extra",
            "Summer Trip",
            "Summer Trip ~"
        ]
    );
    assert!(db.apply_vn_job(&job, &p, result, None).unwrap());
    assert_eq!(db.snapshot().unwrap().games[0].identify_state, 3);
}
