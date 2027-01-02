#![cfg(windows)]
use fluo_upscale::{Client, Command, Event, Rect, Settings, Start, Update};
use std::path::Path;
use std::time::Duration;
const WAIT: Duration = Duration::from_secs(12);

#[test]
#[ignore = "Requires Windows D3D11"]
fn native_rust_client_and_host_recover_from_missing_window() {
    let path = Path::new(env!("CARGO_BIN_EXE_fluo-upscaler"));
    let mut client = Client::launch(path, WAIT).unwrap();
    assert_eq!(client.version, "1.0");
    assert_eq!(client.algorithms.len(), 8);
    assert_eq!(
        client.exchange(&Command::Ping, WAIT).unwrap(),
        [Event::Pong]
    );
    let none = client.exchange(&Command::Stop, WAIT).unwrap();
    assert!(none.is_empty());
    assert!(
        client
            .exchange(
                &Command::SetExclusionRects {
                    rects: vec![Rect {
                        x: -100,
                        y: 22,
                        w: 50,
                        h: 32
                    }]
                },
                WAIT
            )
            .unwrap()
            .is_empty()
    );
    let events = client
        .exchange(
            &Command::Start(Start {
                hwnd: 0,
                settings: Settings::default(),
            }),
            WAIT,
        )
        .unwrap();
    assert!(events.contains(&Event::Stopped {
        reason: "sourceClosed".into()
    }));
    let events = client
        .exchange(&Command::Update(Update::default()), WAIT)
        .unwrap();
    assert!(matches!(
        events.as_slice(),
        [Event::Error { fatal: false, .. }]
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Нет окна.png").to_str().unwrap().to_owned();
    let events = client
        .exchange(&Command::Screenshot { path: path.clone() }, WAIT)
        .unwrap();
    assert!(
        matches!(events.as_slice(),[Event::Screenshot{ok:false,path:p,error:Some(_)}] if p==&path)
    );
    assert!(!Path::new(&path).exists());
    assert_eq!(
        client.exchange(&Command::Ping, WAIT).unwrap(),
        [Event::Pong]
    );
    assert!(client.shutdown(WAIT).unwrap().is_empty());
}
