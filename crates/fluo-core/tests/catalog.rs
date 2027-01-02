use fluo_core::{GameEdit, Library, Settings, SortKey};
use rusqlite::Connection;
use tempfile::tempdir;

#[test]
fn compact_catalog_omits_only_entirely_empty_metadata() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let id = db.add_game("One", r"C:\One", "1.exe").unwrap();
    let mut game = db.snapshot().unwrap().games.remove(0);
    let wire = serde_json::to_value(&game).unwrap();
    assert_eq!(wire["id"], id);
    assert!(wire.get("metadata").is_none());
    game.metadata.sensitive = true;
    let sensitive = serde_json::to_value(&game).unwrap();
    assert_eq!(sensitive["metadata"]["sensitive"], true);
    assert_eq!(sensitive["metadata"]["search"], serde_json::json!([]));
    game.metadata.sensitive = false;
    game.metadata.custom_genres.push("旅".into());
    assert_eq!(
        serde_json::to_value(&game).unwrap()["metadata"]["custom_genres"][0],
        "旅"
    );
}

#[test]
fn card_saves_review_hidden_and_decimal_rating_together() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let id = db.add_game("Game", r"C:\Game", "title.exe").unwrap();
    let mut edit = GameEdit {
        status: 1,
        hidden: true,
        favorite: true,
        notes: "Hi".into(),
        rating: Some(8.25),
        review: "  Текст  ".into(),
        ..GameEdit::default()
    };
    db.edit_game(id, &edit).unwrap();
    edit.rating = Some(11.);
    edit.status = 4;
    assert!(db.edit_game(id, &edit).is_err());
    let saved = Library::inspect(dir.path()).unwrap().snapshot().unwrap();
    let game = &saved.games[0];
    assert!(game.hidden && game.favorite);
    assert_eq!(game.status, 1);
    assert_eq!(game.rating, Some(8.3));
    assert_eq!(game.review.as_deref(), Some("Текст"));
    assert!(!game.added.is_empty());
    edit.rating = None;
    edit.review.clear();
    db.edit_game(id, &edit).unwrap();
    let s = db.snapshot().unwrap();
    assert!(s.games[0].rating.is_none() && s.games[0].review.is_none());
}

#[test]
fn cached_search_fields_and_release_fallback_survive_metadata_errors() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    db.add_game("Novel", r"C:\Novel", "v.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer.execute_batch(r#"UPDATE games SET vndb_id='v1', steam_app_id=35, release_info='{"Publishers":["Перевод"]}';
      INSERT INTO vn_meta VALUES('v1','{"Title":"Summer","AltTitle":"夏","Aliases":["Natsu"],"Titles":[{"Latin":"Leto","Title":"Лето"}],"Developers":["Studio"],"Released":"2021-10","Rating":84.5}', '2022');"#).unwrap();
    let snap = db.snapshot().unwrap();
    let g = &snap.games[0];
    assert_eq!(g.steam_id, Some(35));
    assert_eq!(g.metadata.released.as_deref(), Some("2021-10"));
    assert_eq!(g.metadata.rating, Some(84.5));
    for term in ["Summer", "夏", "Natsu", "Leto", "Лето", "Studio", "Перевод"] {
        assert!(g.metadata.search.iter().any(|value| value == term));
    }
    writer
        .execute_batch(
            "UPDATE vn_meta SET json='obsolete'; UPDATE games SET translator='One, Two;Three'",
        )
        .unwrap();
    let snap = db.snapshot().unwrap();
    assert_eq!(snap.games[0].metadata.search, ["One", "Two", "Three"]);
}

#[test]
fn library_preferences_keep_the_original_settings_contract() {
    let d = tempdir().unwrap();
    let dir = d.path();
    std::fs::write(
        dir.join("settings.json"),
        r#"{"ShowHiddenGames":true,"SortBy":"Year","CompactTopNav":true,"Unknown":5}"#,
    )
    .unwrap();
    let mut s = Settings::load(dir).unwrap();
    let mut options = s.library_options();
    assert!(options.show_hidden && options.compact);
    assert_eq!(options.sort, SortKey::Year);
    options.sort = SortKey::Playtime;
    options.descending = true;
    s.set_library_options(&options);
    s.save(dir).unwrap();
    let data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(data["SortBy"], "Playtime");
    assert_eq!(data["SortDescending"], true);
    assert_eq!(data["Unknown"], 5);
}

#[test]
fn filters_use_custom_genres_and_omit_spoilers_and_low_votes() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    db.add_game("Novel", r"C:\Novel", "v.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer.execute_batch(r#"UPDATE games SET vndb_id='v3', custom_genres='["драма","Лето"]',
        translator='Team; Перевод', release_info='{"Publishers":["Other"]}';
        INSERT INTO vn_meta VALUES('v3','{"Developers":["Studio"],"Genres":["Драма"],
        "Tags":[{"Name":"School","Rating":1,"Spoiler":0},{"Name":"Weak","Rating":0.99},
        {"Name":"Plot","Rating":3,"Spoiler":1},{"Name":"Restricted","Category":"ero","Rating":2}]}','2026');"#).unwrap();
    let snap = db.snapshot().unwrap();
    let meta = &snap.games[0].metadata;
    assert_eq!(meta.tags, ["School"]);
    assert_eq!(meta.genres, ["Драма", "Лето"]);
    assert_eq!(meta.developers, ["Studio"]);
    assert_eq!(meta.translators, ["Team", "Перевод"]);
    let mut prefs = Settings::load(dir.path()).unwrap();
    let mut options = prefs.library_options();
    assert!(options.split_filters && !options.show_ero_tags);
    options.split_filters = false;
    options.show_ero_tags = true;
    prefs.set_library_options(&options);
    prefs.save(dir.path()).unwrap();
    let saved = Settings::load(dir.path()).unwrap().library_options();
    assert!(!saved.split_filters && saved.show_ero_tags);
    let snap = db.snapshot_with_tags(saved.show_ero_tags).unwrap();
    assert_eq!(snap.games[0].metadata.tags, ["School", "Restricted"]);
    writer
        .execute_batch("UPDATE games SET custom_genres='broken',translator=NULL")
        .unwrap();
    let snap = db.snapshot().unwrap();
    assert_eq!(snap.games[0].metadata.genres, ["Драма"]);
    assert_eq!(snap.games[0].metadata.translators, ["Other"]);
}

#[test]
fn quick_actions_leave_text_and_rating_untouched() {
    use fluo_core::QuickChange;
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let id = db.add_game("A", r"C:\A", "a.exe").unwrap();
    db.edit_game(
        id,
        &GameEdit {
            notes: "note".into(),
            review: "review".into(),
            rating: Some(8.5),
            ..GameEdit::default()
        },
    )
    .unwrap();
    db.change_game(id, QuickChange::Favorite(true)).unwrap();
    db.change_game(id, QuickChange::Hidden(true)).unwrap();
    db.change_game(id, serde_json::from_str(r#"{"status":2}"#).unwrap())
        .unwrap();
    assert!(db.change_game(id, QuickChange::Status(9)).is_err());
    let snapshot = db.snapshot().unwrap();
    let g = &snapshot.games[0];
    assert!(g.favorite && g.hidden && g.status == 2);
    assert_eq!(g.notes.as_deref(), Some("note"));
    assert_eq!(g.review.as_deref(), Some("review"));
    assert_eq!(g.rating, Some(8.5));
}

#[test]
fn remove_entry_guards_sessions_unlinks_collection_and_keeps_files() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let folder = dir.path().join("Sample");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("game.exe"), "untouched").unwrap();
    let id = db
        .add_game("Sample", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    let other = db.add_game("B", r"C:\Other", "b.exe").unwrap();
    assert!(db.create_collection_for("rollback", Some(500)).is_err());
    let col = db.create_collection_for("Collection", Some(id)).unwrap();
    db.set_member(col, other, true).unwrap();
    let session = db.start_session(id, "game.exe").unwrap();
    assert!(db.remove_entry(id).is_err());
    db.finish_session(session, 10, 5, 1, false).unwrap();
    assert_eq!(db.remove_entry(id).unwrap(), folder.to_str().unwrap());
    assert!(db.remove_entry(id).is_err());
    let data = db.snapshot().unwrap();
    assert_eq!(data.games.len(), 1);
    assert!(data.sessions.is_empty());
    assert_eq!(data.collections.len(), 1);
    assert_eq!(data.collections[0].games, [other]);
    assert_eq!(
        std::fs::read_to_string(folder.join("game.exe")).unwrap(),
        "untouched"
    );
}

#[test]
fn category_visibility_matches_the_pinned_and_hidden_settings_in_171() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(
        &file,
        r#"{"SidebarCategoryVisibility":{"fav":false,"s4":true,"future":true},"Unexpected":"ok"}"#,
    )
    .unwrap();
    let mut settings = Settings::load(dir.path()).unwrap();
    let mut options = settings.library_options();
    assert_eq!(options.categories.get("fav"), Some(&false));
    assert_eq!(options.categories.get("s4"), Some(&true));
    options.categories.remove("s4");
    options.categories.insert("steam".into(), true);
    settings.set_library_options(&options);
    settings.save(dir.path()).unwrap();
    let actual: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(
        actual["SidebarCategoryVisibility"],
        serde_json::json!({"fav":false,"steam":true,"future":true})
    );
    assert_eq!(actual["Unexpected"], "ok");
}

#[test]
fn legacy_collections_use_name_for_tied_positions_and_keep_members_in_id_order() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let first = db.add_game("A", r"C:\A", "a.exe").unwrap();
    let second = db.add_game("B", r"C:\B", "b.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer
        .execute_batch(
            "INSERT INTO collections(id,name,sort_order) VALUES
                (7,'Коллекция 2',0),(9,'Коллекция 10',0),(1,'А',8),
                (11,'Коллекция 1',0),(12,'Коллекция 2',0);",
        )
        .unwrap();
    writer
        .execute(
            "INSERT INTO collection_games(collection_id,game_id) VALUES (9,?2),(9,?1),(1,?2),(7,?1)",
            [first, second],
        )
        .unwrap();
    let groups = db.snapshot().unwrap().collections;
    let ids = groups.iter().map(|g| g.id).collect::<Vec<_>>();
    assert_eq!(ids, [11, 9, 7, 12, 1]);
    assert!(groups[0].games.is_empty());
    assert_eq!(groups[1].games, [first, second]);
    assert_eq!(groups[2].games, [first]);
    assert!(groups[3].games.is_empty());
    assert_eq!(groups[4].games, [second]);
}

#[test]
fn editing_and_removing_a_collection_never_removes_games_or_sessions() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = db.add_game("A", r"C:\A", "a.exe").unwrap();
    let session = db.start_session(game, "a.exe").unwrap();
    db.finish_session(session, 23, 0, 0, false).unwrap();
    let first = db.create_collection_for("One", Some(game)).unwrap();
    db.create_collection_for("Two", Some(game)).unwrap();
    assert!(db.rename_collection(first, "  ").is_err());
    db.rename_collection(first, "  Лето 旅 ").unwrap();
    let data = db.snapshot().unwrap();
    assert_eq!(data.collections[0].name, "Лето 旅");
    assert_eq!(data.collections[0].games, [game]);
    db.delete_collection(first).unwrap();
    assert!(db.delete_collection(first).is_err());
    assert!(db.rename_collection(first, "Gone").is_err());
    let data = db.snapshot().unwrap();
    assert_eq!(data.collections.len(), 1);
    assert_eq!(data.collections[0].games, [game]);
    assert_eq!(data.games[0].total_seconds, 23);
    assert_eq!(data.sessions.len(), 1);
}

#[test]
fn manual_fields_can_be_changed_cleared_or_left_alone_with_other_edits() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let id = db.add_game("Original", r"C:\Book", "game.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer
        .execute_batch(r#"UPDATE games SET release_info='{"Publishers":["Publisher"]}';"#)
        .unwrap();
    let mut edit = GameEdit {
        title: Some("  Новое 旅  ".into()),
        translator: Some("  Team; Team Two ".into()),
        genres: Some(vec![
            "Лето".into(),
            " лето ".into(),
            "Сказка".into(),
            " ".into(),
        ]),
        ..GameEdit::default()
    };
    db.edit_game(id, &edit).unwrap();
    db.edit_game(
        id,
        &GameEdit {
            notes: "note".into(),
            ..GameEdit::default()
        },
    )
    .unwrap();
    let snap = db.snapshot().unwrap();
    let g = &snap.games[0];
    assert_eq!(g.title, "Новое 旅");
    assert_eq!(
        g.metadata.manual_translator.as_deref(),
        Some("Team; Team Two")
    );
    assert_eq!(g.metadata.translators, ["Team", "Team Two"]);
    assert_eq!(g.metadata.custom_genres, ["Лето", "Сказка"]);
    assert_eq!(g.folder, r"C:\Book");
    edit.title = Some(" ".into());
    edit.translator = Some(String::new());
    edit.genres = Some(vec![]);
    assert!(db.edit_game(id, &edit).is_err());
    assert_eq!(
        db.snapshot().unwrap().games[0].notes.as_deref(),
        Some("note")
    );
    edit.title = None;
    db.edit_game(id, &edit).unwrap();
    let snap = db.snapshot().unwrap();
    assert_eq!(snap.games[0].metadata.manual_translator, None);
    assert_eq!(snap.games[0].metadata.translators, ["Publisher"]);
    assert!(snap.games[0].metadata.genres.is_empty());
}

#[test]
fn spoiler_and_steam_defaults_are_optional_in_legacy_profiles() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let prefs = Settings::load(dir.path()).unwrap();
    let mut options = serde_json::to_value(prefs.library_options()).unwrap();
    for field in ["hide_spoiler_tags", "detect_steam"] {
        assert_eq!(options[field], true);
    }
    std::fs::write(&path, r#"{"HideSpoilerTags":false,"SteamDetectVn":false,"SteamNonVnKept":[7],"SteamVnCache":{"1001":"v1"}}"#).unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap();
    options = serde_json::to_value(prefs.library_options()).unwrap();
    assert_eq!(options["hide_spoiler_tags"], false);
    assert_eq!(options["detect_steam"], false);
    for field in ["hide_spoiler_tags", "detect_steam"] {
        options[field] = true.into();
    }
    prefs.set_library_options(&serde_json::from_value(options).unwrap());
    prefs.save(dir.path()).unwrap();
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(raw["HideSpoilerTags"], true);
    assert_eq!(raw["SteamDetectVn"], true);
    assert_eq!(raw["SteamNonVnKept"][0], 7);
    assert_eq!(raw["SteamVnCache"]["1001"], "v1");
}
