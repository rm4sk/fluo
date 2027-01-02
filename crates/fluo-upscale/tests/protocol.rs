use fluo_upscale::{Command, Event, read_message, write_message};
use serde_json::json;
use std::io::Cursor;

#[test]
fn sharpness_accepts_fractional_and_legacy_string_values() {
    for data in [
        r#"{"cmd":"start","hwnd":45,"sharpness":0.45}"#,
        r#"{"cmd":"update","sharpness":"0.45"}"#,
    ] {
        let command = serde_json::from_str::<Command>(data).unwrap();
        assert_eq!(serde_json::to_value(command).unwrap()["sharpness"], 0.45);
    }
}

#[test]
fn start_preserves_full_width_handles_and_defaults() {
    for h in [
        json!(4294967307_i64),
        json!("4294967307"),
        json!("0x10000000B"),
    ] {
        let start = serde_json::from_value::<Command>(json!({"cmd":"start", "hwnd":h})).unwrap();
        let data = serde_json::to_value(start).unwrap();
        assert_eq!(
            data,
            json!({
                "cmd":"start", "hwnd":4294967307_i64, "algorithm":"fsr", "sharpness":0.3,
                "scaleMode":"fit", "captureMethod":"auto", "cursorCapture":true, "drawCursor":true,
                "adjustCursorSpeed":true, "vsync":true, "friendlyPids":[], "targetWidth":0, "targetHeight":0
            })
        );
    }
    for bad in [
        json!({"cmd":"start"}),
        json!({"cmd":"start","hwnd":"invalid"}),
    ] {
        assert!(serde_json::from_value::<Command>(bad).is_err());
    }
}

#[test]
fn partial_update_preserves_zero_and_does_not_send_other_keys() {
    for data in [
        json!({"cmd":"update","targetWidth":0,"targetHeight":720}),
        json!({"cmd":"update","scaleMode":"integer","sharpness":0.0}),
        json!({"cmd":"setExclusionRects","rects":[{"x":-420,"y":0,"w":300,"h":54}]}),
        json!({"cmd":"stop"}),
        json!({"cmd":"quit"}),
        json!({"cmd":"ping"}),
    ] {
        let command = serde_json::from_value::<Command>(data.clone()).unwrap();
        assert_eq!(serde_json::to_value(command).unwrap(), data);
    }
}

#[test]
fn utf8_paths_and_newlines_stay_on_one_line() {
    let path = "D:\\Игры\\夏の旅\\снимок.png";
    let event = Event::Screenshot {
        path: path.into(),
        ok: false,
        error: Some("Ошибка\nфайла".into()),
    };
    let mut bytes = vec![];
    write_message(&mut bytes, &event).unwrap();
    assert_eq!(bytes.iter().filter(|&&b| b == b'\n').count(), 1);
    assert_eq!(bytes.last(), Some(&b'\n'));
    let mut stream = Cursor::new(bytes);
    assert_eq!(read_message::<Event>(&mut stream).unwrap(), Some(event));
    assert_eq!(read_message::<Event>(&mut stream).unwrap(), None);
}

#[test]
fn handles_fractional_stats_and_negative_screen_coordinates() {
    let data = concat!(
        r#"{"event":"stats","captureFps":23.7,"presentFps":59.7,"frameTimeMs":1.8,"monitorHz":60}"#,
        "\r\n",
        r#"{"event":"started","srcWidth":800,"srcHeight":600,"dstX":-1900,"dstY":-10,"dstWidth":1600,"dstHeight":1200,"monitorX":-1920,"monitorY":0,"monitorWidth":1920,"monitorHeight":1080,"captureMethod":"gdi","algorithm":"bicubic"}"#,
        "\n"
    );
    let mut stream = Cursor::new(data);
    assert!(matches!(
        read_message::<Event>(&mut stream).unwrap(),
        Some(Event::Stats {
            capture_fps: 23.7,
            ..
        })
    ));
    assert!(
        matches!(read_message::<Event>(&mut stream).unwrap(),Some(Event::Started(i)) if i.dst_x == -1900 && i.dst_y == -10)
    );
}

#[test]
fn damaged_or_unbounded_frames_fail_without_eating_the_next_command() {
    let mut stream = Cursor::new(format!(
        "{}\n{{invalid}}\n{{\"cmd\":\"stop\"}}\n",
        " ".repeat(128 * 1024)
    ));
    assert!(read_message::<Command>(&mut stream).is_err());
    assert!(read_message::<Command>(&mut stream).is_err());
    assert_eq!(
        read_message::<Command>(&mut stream).unwrap(),
        Some(Command::Stop)
    );
    assert!(read_message::<Command>(&mut Cursor::new("{\"cmd\":\"stop\"}")).is_err());
}
