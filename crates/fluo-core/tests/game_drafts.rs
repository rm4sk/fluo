use fluo_core::{GamePatch, Library};
use rusqlite::Connection;
use serde_json::json;
use tempfile::tempdir;

fn patch(value: serde_json::Value) -> GamePatch {
    serde_json::from_value(value).unwrap()
}

#[test]
fn notes_only_save_preserves_synced_fields_and_legacy_storage() {
    let root = tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let id = db.add_game("Game", r"C:\Game", "game.exe").unwrap();
    let other = Connection::open(root.path().join("library.db")).unwrap();
    other.execute("UPDATE games SET notes=NULL,user_rating=8.25,user_review='  review  ',status=3,favorite=1,hidden=1,custom_genres='untouched',title='Synced' WHERE id=?1",[id]).unwrap();
    assert!(
        db.patch_game(id, &patch(json!({"notes":{"before":"","after":"new"}})))
            .unwrap()
    );
    let saved = db.snapshot().unwrap();
    let g = &saved.games[0];
    assert_eq!(g.notes.as_deref(), Some("new"));
    assert_eq!(g.review.as_deref(), Some("  review  "));
    assert_eq!(g.rating, Some(8.25));
    assert_eq!(g.status, 3);
    assert!(g.hidden && g.favorite);
    assert_eq!(g.title, "Synced");
    assert_eq!(
        other
            .query_row("SELECT custom_genres FROM games WHERE id=?1", [id], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
        "untouched"
    );
}

#[test]
fn a_concurrent_edit_to_the_same_field_leaves_the_whole_draft_pending() {
    let root = tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let id = db.add_game("Game", r"C:\Game", "game.exe").unwrap();
    let edit =
        patch(json!({"notes":{"before":"","after":"keep me"},"status":{"before":0,"after":3}}));
    db.change_game(id, fluo_core::QuickChange::Status(1))
        .unwrap();
    assert!(!db.patch_game(id, &edit).unwrap());
    let before = db.snapshot().unwrap();
    assert_eq!(before.games[0].status, 1);
    assert!(before.games[0].notes.as_deref().unwrap_or("").is_empty());
    let revised =
        patch(json!({"notes":{"before":"","after":"keep me"},"status":{"before":1,"after":3}}));
    assert!(db.patch_game(id, &revised).unwrap());
    assert!(db.patch_game(id, &revised).unwrap());
    assert_eq!(db.snapshot().unwrap().games[0].status, 3);
}

#[test]
fn nullable_changes_can_be_cleared_and_invalid_input_cannot_partially_save() {
    let root = tempdir().unwrap();
    let mut db = Library::open(root.path()).unwrap();
    let id = db.add_game("Game", r"C:\Game", "game.exe").unwrap();
    assert!(
        db.patch_game(
            id,
            &patch(json!({
                "title":{"before":"Game","after":" Game 2 "},
                "rating":{"before":null,"after":7.28},
                "review":{"before":"","after":" Hi "},
                "translator":{"before":"","after":"Team"},
                "genres":{"before":[],"after":["A","a","B"]}
            }))
        )
        .unwrap()
    );
    let bad =
        patch(json!({"rating":{"before":7.3,"after":11},"hidden":{"before":false,"after":true}}));
    assert!(db.patch_game(id, &bad).is_err());
    let saved = db.snapshot().unwrap();
    let g = &saved.games[0];
    assert_eq!(g.title, "Game 2");
    assert!(!g.hidden);
    assert_eq!(g.rating, Some(7.3));
    assert_eq!(g.review.as_deref(), Some("Hi"));
    assert_eq!(g.metadata.custom_genres, ["A", "B"]);
    assert!(
        db.patch_game(
            id,
            &patch(json!({
                "rating":{"before":7.3,"after":null},
                "review":{"before":"Hi","after":""},
                "translator":{"before":"Team","after":""},
                "genres":{"before":["A","B"],"after":[]}
            }))
        )
        .unwrap()
    );
    let saved = db.snapshot().unwrap();
    let g = &saved.games[0];
    assert!(g.review.is_none() && g.rating.is_none() && g.metadata.manual_translator.is_none());
    assert!(g.metadata.custom_genres.is_empty());
    assert!(db.patch_game(id + 1, &patch(json!({}))).is_err());
}
