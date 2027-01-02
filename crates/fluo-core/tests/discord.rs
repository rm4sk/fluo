use fluo_core::{
    Library, Settings, backup,
    discord::{self, Play},
};
use serde_json::json;
use tempfile::tempdir;
#[test]
fn enabled_requires_a_local_grant_and_a_valid_application_id() {
    let d = tempdir().unwrap();
    let r = d.path();
    Library::open(r).unwrap();
    let mut settings = Settings::load(r).unwrap();
    let mut p = settings.discord_prefs(r);
    assert!(!p.enabled);
    assert_eq!(p.application(), "1586829481941925930");
    assert_eq!(p.mode, "InGame");
    assert!(p.hide_sensitive);
    p.enabled = true;
    p.application_id = "not valid".into();
    assert!(settings.save_discord(r, &p).is_err());
    p.application_id = "123456789012345678".into();
    p.mode = "All".into();
    settings.save_discord(r, &p).unwrap();
    assert_eq!(Settings::load(r).unwrap().discord_prefs(r), p);
    let menu = discord::activity(&p, None, None, 120).unwrap();
    assert_eq!(menu["details"], "В библиотеке");
    assert!(menu.get("buttons").is_none());
    let file = r.join("backup.fluobackup");
    backup::create(r, &file, false).unwrap();
    let copy = backup::stage(&file, r).unwrap();
    let restored = Settings::load(copy.path())
        .unwrap()
        .discord_prefs(copy.path());
    assert!(!restored.enabled);
    assert_eq!(restored.application(), p.application());
    assert!(!copy.path().join("discord-local.json").exists());
    p.enabled = false;
    settings.save_discord(r, &p).unwrap();
    assert!(!settings.discord_prefs(r).enabled);
}

#[test]
fn minimize_disclosure_for_hidden_sensitive_anonymous_and_untrusted_games() {
    let d = tempdir().unwrap();
    let mut db = Library::open(d.path()).unwrap();
    let id = db.add_game("Secret novel", r"Z:\Fake", "test.exe").unwrap();
    let sql = rusqlite::Connection::open(d.path().join("library.db")).unwrap();
    let mut p = Settings::load(d.path()).unwrap().discord_prefs(d.path());
    p.enabled = true;
    let play = Play {
        game: id,
        seconds: 80,
        chars: 3600,
        paused: false,
    };
    let mut meta =
        json!({"VndbId":"v17","ImageUrl":"https://t.vndb.org/cv/18/718.jpg","AgeRating":15});
    sql.execute(
        "INSERT INTO vn_meta(vndb_id,json,fetched_utc) VALUES('v17',?1,'2026-01-01')",
        [meta.to_string()],
    )
    .unwrap();
    sql.execute("UPDATE games SET vndb_id='v17',notes='private note'", [])
        .unwrap();
    let game = db.discord_game(id).unwrap();
    let result = discord::activity(&p, Some(&play), Some(&game), 180).unwrap();
    assert_eq!(result["details"], "Secret novel");
    assert_eq!(result["timestamps"]["start"], 100);
    assert_eq!(result["buttons"][0]["url"], "https://vndb.org/v17");
    assert_eq!(result["assets"]["large_image"], meta["ImageUrl"]);
    assert!(!result.to_string().contains("private note"));
    for (field, value) in [
        ("AgeRating", json!(18)),
        ("ImageSexual", json!(1.)),
        ("Tags", json!([{"Category":"ero","Rating":2.}])),
    ] {
        let mut sensitive = meta.clone();
        sensitive[field] = value;
        sql.execute("UPDATE vn_meta SET json=?1", [sensitive.to_string()])
            .unwrap();
        let private = db.discord_game(id).unwrap();
        assert!(private.sensitive);
        let activity = discord::activity(&p, Some(&play), Some(&private), 180).unwrap();
        assert_eq!(activity["details"], "Визуальная новелла");
        assert!(!activity.to_string().contains("Secret"));
        assert!(!activity.to_string().contains("vndb.org"));
    }
    meta["ImageUrl"] = json!("https://example.invalid/leak.jpg");
    sql.execute("UPDATE vn_meta SET json=?1", [meta.to_string()])
        .unwrap();
    let safe =
        discord::activity(&p, Some(&play), Some(&db.discord_game(id).unwrap()), 200).unwrap();
    assert!(!safe.to_string().contains("example.invalid"));
    sql.execute(
        "UPDATE games SET release_info=?1",
        [json!({"MinAge":18}).to_string()],
    )
    .unwrap();
    assert!(db.discord_game(id).unwrap().sensitive);
    p.title = false;
    let hidden = discord::activity(&p, Some(&play), Some(&game), 180).unwrap();
    assert!(!hidden.to_string().contains("vndb.org"));
    sql.execute("UPDATE games SET hidden=1", []).unwrap();
    assert!(discord::activity(&p, Some(&play), Some(&db.discord_game(id).unwrap()), 180).is_none());
    p.enabled = false;
    assert!(discord::activity(&p, Some(&play), Some(&game), 180).is_none());
}
