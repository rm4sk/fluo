use fluo_core::{Library, Settings, StatsChange, StatsOptions};
use rusqlite::Connection;
use serde_json::json;
use tempfile::tempdir;

#[test]
fn session_summary_matches_local_days_and_skips_orphans_and_hidden_games() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    db.add_game("One", r"C:\One", "1.exe").unwrap();
    db.add_game("Two", r"C:\Two", "2.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer.execute_batch(
        "PRAGMA foreign_keys=OFF;
         UPDATE games SET hidden=1 WHERE title='Two';
         INSERT INTO sessions(game_id,start_utc,duration_seconds,last_heartbeat_utc,chars_read,lines_read)
         VALUES
         (1,strftime('%Y-%m-%dT%H:%M:%S.9999999Z','2025-12-31 23:59:59','utc'),29,'',100,3),
         (1,strftime('%Y-%m-%dT%H:%M:%SZ','2026-01-05 12:00:00','utc'),151,'',0,3),
         (2,strftime('%Y-%m-%dT%H:%M:%SZ','2026-01-04 12:00:00','utc'),121,'',50,3),
         (9000,'2026-01-01T10:00:00Z',300,'',800,99);",
    ).unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap().stats_options();
    let report = |prefs: &StatsOptions| json!(db.statistics(prefs).unwrap())["activity"].clone();
    let visible = report(&prefs);
    assert_eq!(visible["count"], 2);
    assert_eq!(visible["average_seconds"], 120);
    assert_eq!(visible["lines"], 6);
    assert_eq!(visible["speed"], 0);
    assert_eq!(visible["weekdays"], json!([151, 0, 29, 0, 0, 0, 0]));
    prefs.include_hidden = true;
    let all = report(&prefs);
    assert_eq!(all["count"], 3);
    assert_eq!(all["chars"], 150);
    assert_eq!(all["speed"], 3600);
    assert_eq!(all["weekdays"], json!([151, 0, 29, 0, 0, 0, 121]));
    assert_eq!(all["months"].as_array().unwrap().len(), 12);
}

#[test]
fn large_history_is_bounded_by_chart_size_and_bad_dates_do_not_hide_totals() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    db.add_game("One", r"C:\One", "1.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<50000)
         INSERT INTO sessions(game_id,start_utc,duration_seconds,last_heartbeat_utc,chars_read,lines_read)
         SELECT 1,CASE i WHEN 1 THEN 'invalid' ELSE '2026-01-05T05:10:01.1234567+03:00' END,
                30,'',42,3 FROM n;",
    ).unwrap();
    let prefs = Settings::load(dir.path()).unwrap().stats_options();
    let summary = json!(db.statistics(&prefs).unwrap());
    let activity = &summary["activity"];
    assert_eq!(activity["count"], 50000);
    assert_eq!(activity["average_seconds"], 30);
    assert_eq!(activity["chars"], 2100000);
    assert_eq!(activity["lines"], 150000);
    assert_eq!(activity["speed"], 5040);
    let seconds: u64 = activity["weekdays"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_u64().unwrap())
        .sum();
    assert_eq!(seconds, 49999 * 30);
    assert!(serde_json::to_vec(&summary).unwrap().len() < 1024);
}

#[test]
fn separate_statistics_settings_preserve_legacy_values_until_explicitly_edited() {
    let dir = tempdir().unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap();
    assert_eq!(
        prefs.stats_options(),
        StatsOptions {
            include_hidden: false,
            months: 12,
            top_genres: 10
        }
    );
    let path = dir.path().join("settings.json");
    std::fs::write(
        &path,
        r#"{"StatsTopGenres":47,"StatsMonths":58,"ShowHiddenGames":true,"Extra":"東京"}"#,
    )
    .unwrap();
    prefs = Settings::load(dir.path()).unwrap();
    assert!(!prefs.stats_options().include_hidden);
    assert_eq!(prefs.stats_options().months, 58);
    assert_eq!(prefs.stats_options().top_genres, 47);
    prefs.change_stats(StatsChange::IncludeHidden(true));
    prefs.save(dir.path()).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({"StatsIncludeHidden":true,"StatsTopGenres":47,"StatsMonths":58,"ShowHiddenGames":true,"Extra":"東京"})
    );
    prefs.change_stats(StatsChange::Months(0));
    prefs.change_stats(StatsChange::TopGenres(51));
    assert_eq!(
        prefs.stats_options(),
        StatsOptions {
            include_hidden: true,
            months: 3,
            top_genres: 30
        }
    );
    prefs.change_stats(StatsChange::Months(67));
    prefs.change_stats(StatsChange::TopGenres(-4));
    assert_eq!(
        prefs.stats_options(),
        StatsOptions {
            include_hidden: true,
            months: 36,
            top_genres: 3
        }
    );
}

#[test]
fn statistics_ignore_hidden_games_and_count_portable_gallery_records_and_content_tags() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let mut options = Settings::load(dir.path()).unwrap().stats_options();
    let empty = db.statistics(&options).unwrap();
    assert_eq!(empty.games, 0);
    assert_eq!(empty.average_rating, None);
    assert!(empty.top_games.is_empty());
    let first = db.add_game("Лето", r"C:\Games\Summer", "1.exe").unwrap();
    db.add_game("Winter", r"C:\Games\Winter", "2.exe").unwrap();
    db.add_game("Hidden", r"C:\Games\Hidden", "3.exe").unwrap();
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer.execute_batch(r#"UPDATE games SET status=3,total_seconds=7,user_rating=8.7,vndb_id='v1',custom_genres='["драма","Лето"]' WHERE title='Лето';
        UPDATE games SET user_rating=10,custom_genres='["Драма"]',vndb_id='v2' WHERE title='Winter';
        UPDATE games SET hidden=1,total_seconds=1200,vndb_id='v1' WHERE title='Hidden';
        INSERT INTO vn_meta VALUES('v1','{"Released":"2018-02-01","Developers":["Studio"],"Genres":["Драма"],
        "Tags":[{"Name":"School","Rating":1.5},{"Name":"Weak","Rating":1.49},{"Name":"Plot","Rating":3,"Spoiler":1},{"Name":"Flag","Category":"ero","Rating":2},{"Name":"Mouse","Category":"tech","Rating":2}]}','2026');
        INSERT INTO vn_meta VALUES('v2','broken','2026');
        INSERT INTO screenshots(game_id,file_path,created_utc,added_utc) SELECT id,title,'2026','2026' FROM games;"#).unwrap();
    let summary = db.statistics(&options).unwrap();
    assert_eq!(
        (summary.games, summary.linked, summary.screenshots),
        (2, 2, 2)
    );
    assert_eq!((summary.played, summary.seconds), (1, 7));
    assert_eq!(summary.by_status, [1, 0, 0, 1, 0, 0]);
    assert_eq!(summary.ratings, [0, 0, 0, 0, 0, 0, 0, 1, 0, 1]);
    assert_eq!(summary.average_rating, Some(9.4));
    assert_eq!(
        summary.genres,
        vec![("Драма".into(), 2), ("Лето".into(), 1)]
    );
    assert_eq!(
        summary.genre_seconds,
        vec![("Драма".into(), 7), ("Лето".into(), 7)]
    );
    assert_eq!(summary.tags, vec![("School".into(), 1)]);
    assert_eq!(summary.developers, vec![("Studio".into(), 1)]);
    assert_eq!(summary.years.get(&2018), Some(&1));
    assert_eq!(summary.top_games, vec![(first, 7)]);
    options.include_hidden = true;
    let all = db.statistics(&options).unwrap();
    assert_eq!((all.games, all.played, all.screenshots), (3, 2, 3));
    assert_eq!(all.seconds, 1207);
    assert_eq!(all.tags, vec![("School".into(), 2)]);
    assert_eq!(all.top_games[0].1, 1200);
}

#[test]
fn chart_limits_and_ties_are_stable_and_legacy_months_are_safe() {
    let dir = tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{"StatsMonths":100,"StatsTopGenres":0}"#,
    )
    .unwrap();
    let options = Settings::load(dir.path()).unwrap().stats_options();
    assert_eq!((options.months, options.top_genres), (60, 3));
    let mut db = Library::open(dir.path()).unwrap();
    for i in 0..15 {
        db.add_game(&format!("Game {i:02}"), &format!(r"C:\Games\{i}"), "g.exe")
            .unwrap();
    }
    let writer = Connection::open(dir.path().join("library.db")).unwrap();
    writer
        .execute_batch(r#"UPDATE games SET total_seconds=10,custom_genres='["B","C","A","D"]';"#)
        .unwrap();
    let summary = db.statistics(&options).unwrap();
    assert_eq!(summary.top_games.len(), 10);
    assert_eq!(summary.top_games[0], (1, 10));
    assert_eq!(
        summary.genres,
        vec![("A".into(), 15), ("B".into(), 15), ("C".into(), 15)]
    );
    assert_eq!(summary.genre_seconds[2], ("C".into(), 150));
}
