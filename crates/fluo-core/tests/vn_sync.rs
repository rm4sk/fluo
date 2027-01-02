use fluo_core::{
    Library,
    vndb::sync::{self, Field},
};
use serde_json::{Value, json};
use tempfile::tempdir;
#[test]
fn list_batches_are_bounded_and_do_not_disclose_local_paths_or_titles() {
    let ids = (1..=81).map(|id| format!("v{id}")).collect::<Vec<_>>();
    let mut calls = Vec::new();
    let data = sync::fetch("u3", Some(&ids), |body| {
        calls.push(body.clone());
        Ok(json!({"results":[],"more":false}))
    })
    .unwrap();
    assert!(data.is_empty());
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["filters"].as_array().unwrap().len(), 81);
    assert_eq!(calls[1]["filters"], json!(["id", "=", "v81"]));
    assert_eq!(calls[0]["fields"], "id,vote,notes,labels.id,lastmod");
    assert_eq!(calls[0].as_object().unwrap().len(), 6);
    assert!(
        sync::fetch("u3", Some(&[]), |_| panic!())
            .unwrap()
            .is_empty()
    );
    assert!(sync::fetch("u3", Some(&["junk".to_string()]), |_| panic!()).is_err());
    assert!(sync::fetch("v3", None, |_| panic!()).is_err());
    for bad in [
        json!({"results":[],"more":true}),
        json!({"results":[{"id":"v4","vote":101,"labels":[]}],"more":false}),
        json!({"results":[{"id":"v4","labels":[{}]}],"more":false}),
        json!({"results":[{"id":"v4","labels":[],"notes":true}],"more":false}),
        json!({"results":[{"id":"v4","labels":[]},{"id":"v4","labels":[]}],"more":false}),
        json!({"results":[]}),
    ] {
        assert!(sync::fetch("u3", None, |_| Ok(bad.clone())).is_err());
    }
}

fn entry(id: &str, title: &str) -> Value {
    json!({"id":id,"vn":{"title":title},"labels":[{"id":7},{"id":3}],"vote":87,"notes":"VNDB\r\nline","lastmod":1})
}
#[test]
fn comparison_uses_only_vndb_notes_and_suggests_unambiguous_matches_without_writing() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let game = db.add_game("Demo", r"Z:\Fake", "demo.exe").unwrap();
    db.add_game("My Tale!", r"Z:\Tale", "demo.exe").unwrap();
    db.add_game("Same", r"Z:\Other", "demo.exe").unwrap();
    let sql = rusqlite::Connection::open(d.path().join("library.db")).unwrap();
    sql.execute("UPDATE games SET vndb_id='v1',status=4,user_rating=6.7,notes='private note',user_review='my review',vndb_notes='hello',total_seconds=3870 WHERE id=?1",[game]).unwrap();
    let server = sync::fetch("u7", None, |body| {
        assert_eq!(
            body["fields"],
            "id,vote,notes,labels.id,lastmod,vn.title,vn.alttitle"
        );
        assert!(body.get("filters").is_none());
        Ok(if body["page"] == 1 {
            json!({"results":[entry("v1","Demo"),entry("v2","My-Tale")],"more":true})
        } else {
            json!({"results":[entry("v3","Same"),entry("v4","Same")],"more":false})
        })
    })
    .unwrap();
    let plan = db.compare_list("u7", &server, false).unwrap();
    assert_eq!(
        (plan.total, plan.matched, plan.equal, plan.remote_only),
        (4, 1, 1, 3)
    );
    assert_eq!(plan.suggestions.len(), 1);
    assert_eq!(plan.suggestions[0].vn, "v2");
    assert_eq!(plan.items.len(), 2);
    let note = plan.items.iter().find(|i| i.field == Field::Notes).unwrap();
    assert_eq!(note.local, "hello");
    assert_eq!(note.remote, "VNDB\nline");
    let vote = plan.items.iter().find(|i| i.field == Field::Vote).unwrap();
    assert_eq!((&*vote.local, &*vote.remote), ("67", "87"));
    let body = serde_json::to_string(&plan).unwrap();
    assert!(
        !body.contains("private note")
            && !body.contains("my review")
            && !body.contains("Игровое время")
    );
    let plan = db.compare_list("u7", &server, true).unwrap();
    assert!(
        plan.items
            .iter()
            .any(|i| i.local == "hello\n\n[Fluo] Игровое время в лаунчере: 1 ч 4 мин")
    );
    assert_eq!(
        db.snapshot()
            .unwrap()
            .games
            .iter()
            .find(|g| g.id == game)
            .unwrap()
            .rating,
        Some(6.7)
    );
}
#[test]
fn stalled_combines_postponed_and_paused_and_only_the_trailing_time_is_removed() {
    assert_eq!(sync::status_from_server("1,3", 4), 4);
    assert_eq!(sync::status_from_server("3", 0), 2);
    assert_eq!(sync::status_from_server("2", 1), 3);
    assert_eq!(sync::status_from_server("", 5), 0);
    assert_eq!(
        sync::strip_time("My notes\r\n\r\n[Fluo] Игровое время в лаунчере: 3 мин"),
        "My notes"
    );
    assert_eq!(
        sync::strip_time("[Fluo] Игровое время в лаунчере: 3 мин\nother"),
        "[Fluo] Игровое время в лаунчере: 3 мин\nother"
    );
}
