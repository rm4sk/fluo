use fluo_core::{
    Library, Settings,
    tracking::{Clock, Mode, Tracking, TrackingChange},
};
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn resuming_keeps_saved_counters_and_only_new_idle_time_can_be_discarded() {
    let tmp = tempdir().unwrap();
    let mut tracking = Settings::load(tmp.path()).unwrap().tracking();
    tracking.idle_minutes = 1;
    tracking.foreground = false;
    let mut clock = Clock::new(tracking, Some(11));
    clock.restore(275, 48, 9);
    for now in 1..60 {
        clock.tick(Duration::from_secs(now), true, true, Some(11));
    }
    assert_eq!(clock.seconds(), 334);
    clock.tick(Duration::from_secs(60), true, true, Some(11));
    assert_eq!((clock.seconds(), clock.totals()), (275, (48, 9)));
}

#[test]
fn interrupted_rows_include_only_live_sessions_and_the_last_persisted_sample() {
    let tmp = tempdir().unwrap();
    let mut db = Library::open(tmp.path()).unwrap();
    let game = db
        .add_game("Clock", tmp.path().to_str().unwrap(), "game.exe")
        .unwrap();
    let done = db.start_session(game, "finished.exe").unwrap();
    db.finish_session(done, 30, 4, 1, false).unwrap();
    let id = db.start_session(game, "game.exe").unwrap();
    db.heartbeat(id, 20, 6, 2).unwrap();
    let pending = db.interrupted_sessions().unwrap();
    assert_eq!(pending.len(), 1);
    let row = &pending[0];
    assert_eq!(
        (row.id, row.game, row.exe.as_deref()),
        (id, game, Some("game.exe"))
    );
    assert_eq!((row.seconds, row.chars, row.lines), (20, 6, 2));
    assert!(row.heartbeat >= row.start);
    db.finish_session(id, 20, 6, 2, true).unwrap();
    assert!(db.interrupted_sessions().unwrap().is_empty());
}

#[test]
fn legacy_settings_are_read_with_windows_limits_without_changing_other_fields() {
    let dir = tempdir().unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap();
    let defaults = prefs.tracking();
    assert!(defaults.foreground && defaults.minimize && defaults.restore && defaults.set_playing);
    assert_eq!(
        (defaults.idle_minutes, defaults.min_seconds, defaults.grace),
        (3, 10, 6)
    );
    let path = dir.path().join("settings.json");
    std::fs::write(&path,r#"{"CountOnlyWhenForeground":false,"ProcessGraceSeconds":1,"IdleTimeoutMinutes":90,"MinSessionSeconds":-1,"PlaytimeTrackingMode":"Reading","Other":12}"#).unwrap();
    prefs = Settings::load(dir.path()).unwrap();
    let loaded = prefs.tracking();
    assert!(!loaded.foreground);
    assert_eq!(
        (loaded.idle_minutes, loaded.min_seconds, loaded.grace),
        (60, 0, 2)
    );
    prefs.change_tracking(TrackingChange::Grace(1000));
    prefs.change_tracking(TrackingChange::MinSeconds(999));
    prefs.change_tracking(TrackingChange::IdleMinutes(0));
    prefs.change_tracking(TrackingChange::SetPlaying(false));
    prefs.save(dir.path()).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(data["MinSessionSeconds"], 600);
    assert_eq!(data["IdleTimeoutMinutes"], 0);
    assert_eq!(data["ProcessGraceSeconds"], 120);
    assert_eq!(data["SetPlayingStatusOnFirstLaunch"], false);
    assert_eq!(data["Other"], 12);
    assert_eq!(data["PlaytimeTrackingMode"], "Reading");
}

fn options() -> Tracking {
    let dir = tempdir().unwrap();
    Settings::load(dir.path()).unwrap().tracking()
}

#[test]
fn foreground_sleep_grace_and_return_do_not_inflate_playtime() {
    let mut clock = Clock::new(options(), Some(7));
    let sec = Duration::from_secs;
    assert_eq!(clock.tick(sec(1), true, false, Some(8)), Mode::Background);
    assert_eq!(clock.tick(sec(3), true, true, Some(8)), Mode::Playing);
    clock.tick(sec(50), true, true, Some(8));
    assert_eq!(clock.seconds(), 2);
    assert_eq!(clock.tick(sec(56), false, false, None), Mode::Waiting);
    assert_eq!(clock.tick(sec(57), true, true, Some(9)), Mode::Playing);
    assert_eq!(clock.seconds(), 3);
    assert_eq!(clock.tick(sec(64), false, false, None), Mode::Finished);
    assert_eq!(clock.seconds(), 3);
}

#[test]
fn idle_retracts_only_unconfirmed_active_time_then_resumes_after_input() {
    let mut opts = options();
    opts.idle_minutes = 1;
    let mut clock = Clock::new(opts, Some(u32::MAX));
    let sec = Duration::from_secs;
    for i in 1..=5 {
        clock.tick(sec(i), true, true, Some(u32::MAX));
    }
    clock.tick(sec(6), true, true, Some(1));
    for i in 7..66 {
        clock.tick(sec(i), true, i < 51, Some(1));
    }
    assert_eq!(clock.seconds(), 50);
    assert_eq!(clock.tick(sec(66), true, true, Some(1)), Mode::Idle);
    assert_eq!(clock.seconds(), 5);
    assert_eq!(clock.tick(sec(67), true, true, Some(2)), Mode::Playing);
    assert_eq!(clock.seconds(), 6);
}

#[test]
fn disabled_filters_allow_background_sessions_and_fractions_accumulate() {
    let mut opts = options();
    opts.foreground = false;
    opts.idle_minutes = 0;
    let mut clock = Clock::new(opts, None);
    for i in 1..=251 {
        assert_eq!(
            clock.tick(Duration::from_millis(i * 250), true, false, None),
            Mode::Playing
        );
    }
    assert_eq!(clock.seconds(), 62);
}

#[test]
fn correcting_an_active_heartbeat_and_removing_a_short_session_preserves_prior_totals() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = db.add_game("Demo", r"C:\Demo", "game.exe").unwrap();
    let first = db.start_session(game, "game.exe").unwrap();
    assert!(db.mark_playing(first).unwrap());
    assert!(!db.mark_playing(first).unwrap());
    db.finish_session(first, 35, 20, 1, false).unwrap();
    let previous = db.snapshot().unwrap().games[0].last_played.clone();
    let second = db.start_session(game, "game.exe").unwrap();
    db.heartbeat(second, 20, 0, 0).unwrap();
    assert!(db.adjust_time(second, 19, 3).is_err());
    db.adjust_time(second, 20, 3).unwrap();
    assert!(!db.complete_tracked(second, 3, 0, 0, 10).unwrap());
    let saved = db.snapshot().unwrap();
    assert_eq!(saved.sessions.len(), 1);
    assert_eq!(saved.games[0].total_seconds, 35);
    assert_eq!(saved.games[0].last_played, previous);
    assert_eq!(saved.games[0].status, 1);
    assert!(db.adjust_time(first, 35, 0).is_err());
    let third = db.start_session(game, "game.exe").unwrap();
    assert!(db.complete_tracked(third, 2, 7, 1, 10).unwrap());
    let fourth = db.start_session(game, "game.exe").unwrap();
    assert!(db.complete_tracked(fourth, 10, 0, 0, 10).unwrap());
    let final_data = db.snapshot().unwrap();
    assert_eq!(final_data.games[0].total_seconds, 47);
    assert_eq!(final_data.games[0].chars_read, 27);
}

#[test]
fn force_close_confirmation_defaults_to_safe_and_roundtrips_the_legacy_field() {
    let dir = tempdir().unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap();
    assert_eq!(
        serde_json::json!(prefs.tracking())["confirm_force_kill"],
        true
    );
    for enabled in [false, true] {
        let change =
            serde_json::from_value(serde_json::json!({"confirm_force_kill":enabled})).unwrap();
        prefs.change_tracking(change);
        prefs.save(dir.path()).unwrap();
        prefs = Settings::load(dir.path()).unwrap();
        assert_eq!(
            serde_json::json!(prefs.tracking())["confirm_force_kill"],
            enabled
        );
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(doc["ConfirmForceKill"], enabled);
    }
}
