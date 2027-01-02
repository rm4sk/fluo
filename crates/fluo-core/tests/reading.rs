use fluo_core::{
    Settings,
    reading::{Counter, Reading, Update, count_chars, likely_line},
    tracking::{Clock, Mode},
};
use std::time::Duration;

fn time(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn count_unicode_scalars_and_match_171_cjk_exceptions() {
    let line = "旅々〆〻〇\u{200D}\u{e000} 𠮷　。!?🙂\t\n";
    assert_eq!(count_chars(line, true), 4);
    assert_eq!(count_chars(line, false), 10);
    assert_eq!(count_chars("漢字・かな。１２３！", true), 7);
    assert_eq!(count_chars("  \0\r\n", false), 0);
    assert_eq!(count_chars("e\u{301}", true), 2);
}

#[test]
fn clipboard_filters_and_limits_use_utf16_length() {
    for s in [
        " ",
        "HtTP://foo",
        " https://x",
        "file://host",
        "WWW.example.org",
        r"C:\text",
        "D:/book",
        r"\\example\book",
    ] {
        assert!(!likely_line(s));
    }
    assert!(likely_line("これは本です。"));
    assert!(likely_line(&"𠮷".repeat(1000)));
    assert!(!likely_line(&"𠮷".repeat(1001)));
    assert!(likely_line(&("a\n".repeat(12) + "b")));
    assert!(!likely_line(&("a\n".repeat(13) + "b")));
}

#[test]
fn separate_debounce_windows_and_repeat_json_ticks() {
    let mut counter = Counter::default();
    let line = "今日も";
    assert_eq!(counter.clipboard(line, true, time(0)).unwrap().chars, 3);
    assert!(counter.clipboard(" 今日も ", true, time(2)).is_none());
    assert_eq!(counter.socket(line, true, time(2)).unwrap().chars, 3);
    assert!(counter.socket(line, true, time(3)).is_none());
    assert!(counter.clipboard(line, true, time(3)).is_some());
    assert!(counter.socket(line, true, time(4)).is_some());
    for _ in 0..2 {
        let u = counter
            .socket(
                r#"{"time":2.5,"chars_read":31,"is_total":true,"process_path":"D:\\Book\\a.exe"}"#,
                true,
                time(5),
            )
            .unwrap();
        assert_eq!(
            (u.chars, u.lines, u.seconds, u.total),
            (31, 1, Some(2.5), true)
        );
        assert_eq!(u.process.as_deref(), Some(r"D:\Book\a.exe"));
    }
    assert!(
        counter
            .socket(r#"{"status":"ok"}"#, true, time(6))
            .is_none()
    );
    assert!(counter.socket("……", true, time(6)).is_none());
    for key in ["sentence", "text", "line", "content", "message", "data"] {
        let text = serde_json::json!({key:"明日。"}).to_string();
        assert_eq!(counter.socket(&text, true, time(7)).unwrap().chars, 2);
    }
    assert_eq!(
        counter
            .socket(r#"{"time":5,"chars_read":-1}"#, true, time(8))
            .unwrap()
            .lines,
        0
    );
}

#[test]
fn imported_or_changed_settings_cannot_start_local_listeners() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    std::fs::write(root.join("settings.json"),r#"{"PlaytimeTrackingMode":"Reading","ReadingTrackClipboard":true,"ReadingTrackWebSocketServer":true,"ReadingTrackWebSocketClient":true,"ReadingWebSocketPort":7070,"ReadingAfkSeconds":2,"untouched":123}"#).unwrap();
    let mut doc = Settings::load(root).unwrap();
    let mut prefs = doc.reading();
    assert!(prefs.mode && prefs.clipboard && prefs.server && prefs.client);
    assert_eq!(prefs.afk, 10);
    assert!(doc.local_reading(root).is_none());
    prefs.clipboard = false;
    prefs.client = false;
    doc.save_reading(root, &prefs).unwrap();
    let doc = Settings::load(root).unwrap();
    assert_eq!(doc.local_reading(root), Some(prefs.clone()));
    let file = root.join("settings.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["untouched"], 123);
    json["ReadingWebSocketPort"] = 7999.into();
    std::fs::write(&file, json.to_string()).unwrap();
    assert!(Settings::load(root).unwrap().local_reading(root).is_none());
    assert!(
        !Reading {
            mode: false,
            classic: false,
            ..prefs.clone()
        }
        .active()
    );
    assert!(
        !Reading {
            server: false,
            ..prefs
        }
        .active()
    );
}

fn clock() -> Clock {
    let d = tempfile::tempdir().unwrap();
    let policy = Settings::load(d.path()).unwrap().tracking();
    Clock::new(policy, Some(0))
}

fn update(chars: i64, seconds: Option<f64>, total: bool) -> Update {
    Update {
        chars,
        lines: i64::from(chars > 0),
        seconds,
        total,
        process: None,
    }
}

#[test]
fn reading_mode_waits_for_text_and_removes_only_the_idle_tail() {
    let mut c = clock();
    c.enable_reading(10);
    assert_eq!(c.tick(time(1), true, false, None), Mode::Text);
    c.record(time(1), &update(12, None, false));
    assert_eq!(c.tick(time(4), true, false, None), Mode::Playing);
    c.record(time(4), &update(31, None, true));
    c.tick(time(9), true, false, None);
    assert_eq!(c.seconds(), 8);
    assert_eq!(c.tick(time(14), true, true, None), Mode::Paused);
    assert_eq!(c.seconds(), 3);
    c.record(time(15), &update(25, None, true));
    c.tick(time(16), true, false, None);
    assert_eq!(c.seconds(), 4);
    assert_eq!(c.totals(), (31, 3));
}

#[test]
fn explicit_exstatic_seconds_do_not_accumulate_wall_time_or_affect_classic_mode() {
    let mut c = clock();
    c.enable_reading(10);
    c.record(time(0), &update(6, Some(2.25), false));
    c.tick(time(3), true, true, None);
    c.record(time(3), &update(4, Some(3.75), false));
    assert_eq!(c.tick(time(15), true, true, None), Mode::Paused);
    assert_eq!((c.seconds(), c.totals()), (6, (10, 2)));
    c.record(time(15), &update(1, Some(3601.), false));
    c.tick(time(16), true, true, None);
    assert_eq!(c.seconds(), 6);
    let mut standard = clock();
    standard.record(time(0), &update(2, Some(250.), false));
    standard.tick(time(2), true, true, Some(23));
    assert_eq!((standard.seconds(), standard.totals()), (2, (2, 1)));
}
#[test]
fn first_event_after_a_long_sampling_gap_still_corrects_previous_idle_time() {
    let mut c = clock();
    c.enable_reading(10);
    c.record(time(0), &update(1, None, false));
    c.tick(time(4), true, true, None);
    c.record(time(15), &update(1, None, false));
    c.tick(time(16), true, true, None);
    assert_eq!(c.seconds(), 1);
    c.disable_reading(time(18));
    c.disable_reading(time(19));
    c.tick(time(20), true, true, Some(3));
    assert_eq!((c.seconds(), c.totals()), (3, (2, 2)));
}
