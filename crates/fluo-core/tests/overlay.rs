use fluo_core::{
    Library, Settings,
    overlay::{Layout, Placement, Prefs, Visibility},
};
use rusqlite::Connection;
use serde_json::json;
use std::{fs, time::Duration};

#[test]
fn overlay_fps_defaults_on_but_respects_the_legacy_switch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let prefs = Settings::load(root).unwrap().overlay();
    assert_eq!(serde_json::to_value(prefs).unwrap()["show_fps"], true);
    fs::write(
        root.join("settings.json"),
        r#"{"OverlayShowFps":false,"Future":42}"#,
    )
    .unwrap();
    let mut settings = Settings::load(root).unwrap();
    let mut value = serde_json::to_value(settings.overlay()).unwrap();
    assert_eq!(value["show_fps"], false);
    value["show_fps"] = json!(true);
    settings
        .save_overlay(root, &serde_json::from_value(value).unwrap())
        .unwrap();
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(doc["OverlayShowFps"], true);
    assert_eq!(doc["Future"], 42);
}

#[test]
fn overlay_respects_profile_and_global_settings_without_losing_unknown_data() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let mut db = Library::open(r).unwrap();
    let game = db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
    let sql = Connection::open(r.join("library.db")).unwrap();
    let style = json!({"OverlayPosition":"BottomCenter","OverlayScale":1.25,"OverlayOpacity":0.76,"Algorithm":"test"});
    sql.execute(
        "INSERT INTO upscale_profiles(name,game_id,json) VALUES('sample',?1,?2)",
        rusqlite::params![game, style.to_string()],
    )
    .unwrap();
    let mut s = Settings::load(r).unwrap();
    assert_eq!(
        s.overlay(),
        Prefs {
            enabled: true,
            hide: true,
            show_fps: true,
            seconds: 3
        }
    );
    assert!(
        s.save_overlay(
            r,
            &Prefs {
                enabled: true,
                hide: true,
                show_fps: true,
                seconds: 0
            }
        )
        .is_err()
    );
    let p = Prefs {
        enabled: false,
        hide: false,
        show_fps: false,
        seconds: 9,
    };
    s.save_overlay(r, &p).unwrap();
    assert_eq!(Settings::load(r).unwrap().overlay(), p);
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(r.join("settings.json")).unwrap()).unwrap();
    assert_eq!(doc["OverlayAutoHideSeconds"], 9);
    assert_eq!(doc["OverlayAutoHide"], false);
    assert_eq!(doc["OverlayShowFps"], false);
    let layout = db.overlay_layout(&s, game).unwrap();
    assert_eq!(layout.placement, Placement::BottomCenter);
    assert_eq!(layout.opacity, 0.76);
    assert_eq!(layout.scale, 1.25);
}
#[test]
fn visibility_tracks_focus_hover_pinning_and_toggle_when_collapsed() {
    let mut bar = Visibility::default();
    let p = Prefs {
        enabled: true,
        hide: true,
        show_fps: true,
        seconds: 3,
    };
    let mut now = Duration::ZERO;
    assert!(!bar.update(&p, now, false, false));
    assert!(bar.update(&p, now, true, false));
    now += Duration::from_secs(3);
    assert!(!bar.update(&p, now, true, false));
    bar.toggle(now);
    assert!(bar.update(&p, now, true, false));
    now += Duration::from_secs(4);
    assert!(!bar.update(&p, now, true, false));
    assert!(bar.update(&p, now, true, true));
    bar.pinned = true;
    now += Duration::from_secs(15);
    assert!(bar.update(&p, now, true, false));
    assert!(!bar.update(&p, now, false, false));
    assert!(bar.update(&p, now, true, false));
    bar.toggle(now);
    assert!(!bar.update(&p, now, true, true));
    assert!(!bar.update(&p, now, false, false));
    assert!(!bar.update(&p, now, true, false));
    bar.toggle(now);
    assert!(bar.update(&p, now, true, false));
    assert!(!bar.update(
        &Prefs {
            enabled: false,
            ..p
        },
        now,
        true,
        true
    ));
}
#[test]
fn negative_monitor_coordinates_and_small_clients_keep_panel_inside_work_area() {
    let mut layout = Layout::default();
    assert_eq!(
        layout.origin([-1920, 70, -920, 770], [300, 40], [-1920, 0, 0, 1080]),
        [-1570, 72]
    );
    layout.placement = Placement::TopRight;
    assert_eq!(
        layout.origin([0, 5, 1000, 605], [300, 40], [0, 0, 1920, 1080]),
        [692, 7]
    );
    layout.placement = Placement::Custom;
    layout.x = 0.5;
    layout.y = 0.5;
    assert_eq!(
        layout.origin([100, 20, 1100, 620], [300, 40], [0, 0, 1920, 1080]),
        [450, 320]
    );
    assert_eq!(
        layout.origin([-50, -220, 120, 100], [300, 40], [0, 0, 1920, 1080]),
        [0, 0]
    );
}
