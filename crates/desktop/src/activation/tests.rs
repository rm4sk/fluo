use super::*;
use std::sync::{Arc, Mutex};
use tauri::ipc::{Channel, InvokeResponseBody};

fn parse(args: &[&str]) -> Option<i64> {
    parse_play(args.iter().copied())
}

#[test]
fn accepts_only_a_single_valid_play_request() {
    assert_eq!(parse(&["Fluo.exe", "--play", "42"]), Some(42));
    assert_eq!(parse(&["fluo", "--PLAY", "19"]), Some(19));
    for args in [
        vec!["fluo"],
        vec!["fluo", "--play"],
        vec!["fluo", "--play", "1", "--other"],
        vec!["fluo", "--open", "2"],
        vec!["fluo", "--play", "0"],
        vec!["fluo", "--play", "-4"],
        vec!["fluo", "--play", "9007199254740992"],
        vec!["fluo", "--play", "123.exe"],
        vec!["fluo", "--play", "+42"],
        vec!["fluo", "--play", "../../2"],
    ] {
        assert_eq!(parse(&args), None, "{args:?}");
    }
}

#[test]
fn separate_portable_folders_have_independent_instances() {
    let identity = |path: &str| scope("dev.fluo.port.preview", Path::new(path));
    assert_eq!(
        identity(r"C:\Game Tools\Fluo.exe"),
        identity(r"c:\game tools\FLUO.EXE")
    );
    assert_ne!(
        identity(r"C:\Game Tools\Fluo.exe"),
        identity(r"C:\Preview\Fluo.exe")
    );
    assert!(!identity(r"C:\Game Tools\Fluo.exe").contains("Game"));
}

#[test]
fn cold_and_warm_requests_are_delivered_once_in_order() {
    let inbox = Inbox::default();
    inbox.request(17);
    inbox.request(17);
    inbox.request(19);
    let received = Arc::new(Mutex::new(Vec::new()));
    let subscribe = || {
        let seen = received.clone();
        Channel::new(move |body| {
            let InvokeResponseBody::Json(id) = body else {
                panic!("expected a number")
            };
            seen.lock().unwrap().push(id.parse::<i64>().unwrap());
            Ok(())
        })
    };
    inbox.attach(subscribe());
    inbox.attach(subscribe());
    inbox.request(25);
    assert_eq!(*received.lock().unwrap(), [17, 19, 25]);
}

#[test]
fn desktop_names_are_local_safe_and_never_clobber_existing_items() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("Fluo.exe");
    let game = root.path().join("Игра 旅.exe");
    std::fs::write(&target, b"launcher").unwrap();
    std::fs::write(&game, b"game").unwrap();
    let original = root.path().join("Лето 旅.lnk");
    std::fs::write(&original, b"original").unwrap();
    let made = link::save(root.path(), &target, &game, "Лето 旅", 17).unwrap();
    assert_eq!(made.file_name().unwrap(), "Лето 旅 (2).lnk");
    assert_eq!(std::fs::read(&original).unwrap(), b"original");
    let (args, icon) = link::read_properties(&made).unwrap();
    assert_eq!(args, "--play 17");
    assert_eq!(icon, game);
    assert_eq!(link::stem(" ..\\/:<>*?\" |. ", 19), "Fluo 19");
    assert_eq!(link::stem("CON.txt", 19), "Fluo 19");
    assert_eq!(link::stem(" LPT2 ", 19), "Fluo 19");
    assert!(link::stem(&"🎑".repeat(300), 19).encode_utf16().count() <= 96);
}
