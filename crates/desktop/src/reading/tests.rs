use super::*;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use tempfile::tempdir;
use tungstenite::WebSocket;
use tungstenite::{Message, client};

fn policy() -> Reading {
    Reading {
        mode: true,
        classic: false,
        afk: 30,
        clipboard: false,
        server: true,
        port: 6969,
        client: false,
        url: "ws://127.0.0.1:6677".into(),
        ignore: true,
    }
}
fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
fn until(mut ready: impl FnMut() -> bool) {
    for _ in 0..150 {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(40));
    }
    panic!("expected reading state not reached")
}
fn pending(s: &Subscription) -> usize {
    s.input.routing.lock().unwrap().games[&s.id].pending.len()
}
fn connect(port: u16) -> WebSocket<TcpStream> {
    let s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    client(format!("ws://127.0.0.1:{port}"), s).unwrap().0
}

#[test]
fn prevents_network_connections_and_self_feedback() {
    for url in [
        "wss://localhost:1234",
        "ws://192.168.0.2:1111",
        "http://127.0.0.1",
        "ws://user@localhost:1234",
        "ws://127.0.0.1.example.org:1234",
        "ws://0.0.0.0:1234",
        "ws://localhost:6969",
    ] {
        let prefs = Reading {
            client: true,
            url: url.into(),
            ..policy()
        };
        assert!(validate(&prefs).is_err());
    }
    for url in [
        "ws://localhost:3300/hook",
        "ws://127.0.0.1:3300/stream",
        "ws://[::1]:3300",
    ] {
        assert!(
            validate(&Reading {
                client: true,
                url: url.into(),
                ..policy()
            })
            .is_ok()
        );
    }
}

#[test]
fn clipboard_never_reads_initial_contents_or_unchanged_sequence() {
    let mut seq = ClipboardSequence(42);
    assert!(seq.poll(42, || panic!()).is_none());
    assert!(seq.poll(0, || panic!()).is_none());
    assert!(seq.poll(43, || Some("旅".into())).is_some());
    assert!(seq.poll(43, || panic!()).is_none());
}

#[test]
fn routes_helpers_by_library_folder_even_when_launchers_are_nested() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let hub = Hub::default();
    let mut doc = Settings::load(root).unwrap();
    doc.save_reading(
        root,
        &Reading {
            port: free_port(),
            ..policy()
        },
    )
    .unwrap();
    let a = hub
        .join(root, 1, r"D:\Story", Path::new(r"D:\Story\Bin\game.exe"))
        .unwrap();
    let b = hub
        .join(
            root,
            2,
            r"D:\Story\Extra",
            Path::new(r"D:\Story\Extra\bin\game.exe"),
        )
        .unwrap();
    let c = hub
        .join(root, 3, r"D:\Stories", Path::new(r"D:\Stories\game.exe"))
        .unwrap();
    let mut clock = Clock::new(doc.tracking(), None);
    c.sample(Duration::ZERO, true, true, &mut clock);
    // The launcher, helper and sibling game have different parent directories.
    let send = |path: &str| {
        a.input.receive(
            &serde_json::json!({"chars_read":1, "process_path":path}).to_string(),
            false,
        )
    };
    send("d:/STORY/engine/reader.exe");
    send("D:/story/extra/engine/reader.exe");
    send("D:/Storybook/bin/helper.exe");
    assert_eq!((pending(&a), pending(&b), pending(&c)), (1, 1, 1));
    send("D:/story/Bin/game.exe");
    c.sample(Duration::ZERO, true, false, &mut clock);
    b.sample(Duration::ZERO, true, true, &mut clock);
    // Both samples drained their previous update into the clock.
    assert_eq!(clock.totals(), (2, 2));
    send("game.exe");
    assert_eq!((pending(&a), pending(&b), pending(&c)), (2, 1, 0));
    b.sample(Duration::ZERO, false, false, &mut clock);
    send("D:/Story/extra/bin/game.exe");
    // No focus or matching process: prefer the newest live session.
    send("unknown.exe");
    assert_eq!((pending(&a), pending(&b), pending(&c)), (3, 0, 1));
}

#[test]
fn starts_only_with_approval_routes_once_and_stops_on_last_exit() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let hub = Hub::default();
    let mut doc = Settings::load(dir).unwrap();
    let port = free_port();
    let prefs = Reading { port, ..policy() };
    assert!(
        hub.join(dir, 1, r"D:\a", Path::new(r"D:\a\one.exe"))
            .is_none()
    );
    assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok());
    doc.save_reading(dir, &prefs).unwrap();
    let a = hub
        .join(dir, 1, r"D:\a", Path::new(r"D:\a\one.exe"))
        .unwrap();
    let b = hub
        .join(dir, 2, r"D:\b", Path::new(r"D:\b\two.exe"))
        .unwrap();
    let mut socket = connect(port);
    let mut clock = Clock::new(doc.tracking(), None);
    a.sample(Duration::ZERO, true, true, &mut clock);
    socket
        .send(Message::text(
            r#"{"text":"一二三","process_path":"D:/b/any.exe"}"#,
        ))
        .unwrap();
    socket.send(Message::text("四五。")).unwrap();
    until(|| pending(&a) == 1 && pending(&b) == 1);
    a.sample(Duration::from_secs(1), true, true, &mut clock);
    assert_eq!(clock.totals(), (2, 1));
    drop(a);
    socket
        .send(Message::text(
            r#"{"chars_read":24,"time":7.5,"is_total":true}"#,
        ))
        .unwrap();
    until(|| pending(&b) == 2);
    let mut second = Clock::new(doc.tracking(), None);
    second.enable_reading(20);
    b.sample(Duration::from_secs(2), true, false, &mut second);
    assert_eq!(second.totals(), (24, 2));
    assert_eq!(second.seconds(), 7);
    drop(b);
    until(|| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok());
}

#[test]
fn client_reconnects_after_close_and_disabling_revokes_running_subscriptions() {
    let root = tempdir().unwrap();
    let dir = root.path();
    let hub = Hub::default();
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    server.set_nonblocking(true).unwrap();
    let prefs = Reading {
        server: false,
        client: true,
        url: format!("ws://{}/t", server.local_addr().unwrap()),
        ..policy()
    };
    let mut doc = Settings::load(dir).unwrap();
    doc.save_reading(dir, &prefs).unwrap();
    let sub = hub
        .join(dir, 1, r"D:\a", Path::new(r"D:\a\one.exe"))
        .unwrap();
    for n in 1..=2 {
        let mut next = None;
        until(|| {
            next = server.accept().ok();
            next.is_some()
        });
        let stream = next.unwrap().0;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        ws.send(Message::text(format!(r#"{{"chars_read":{n}}}"#)))
            .unwrap();
        until(|| pending(&sub) == n);
        ws.close(None).unwrap();
    }
    hub.disable(dir).unwrap();
    assert!(sub.input.stopped());
    assert!(Settings::load(dir).unwrap().local_reading(dir).is_none());
    assert!(
        hub.join(dir, 2, r"D:\b", Path::new(r"D:\b\two.exe"))
            .is_none()
    );
}

#[test]
fn occupied_port_is_visible_and_foreign_origin_is_rejected() {
    let dir = tempdir().unwrap();
    let busy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let prefs = Reading {
        port: busy.local_addr().unwrap().port(),
        ..policy()
    };
    let mut doc = Settings::load(dir.path()).unwrap();
    doc.save_reading(dir.path(), &prefs).unwrap();
    let hub = Hub::default();
    let sub = hub
        .join(dir.path(), 1, r"D:\", Path::new(r"D:\story.exe"))
        .unwrap();
    assert!(sub.status().failed);
    drop(sub);
    drop(busy);
    let sub = hub
        .join(dir.path(), 2, r"D:\", Path::new(r"D:\story.exe"))
        .unwrap();
    use tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://127.0.0.1:{}", prefs.port)
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("Origin", "https://site.invalid".parse().unwrap());
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, prefs.port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    assert!(client(request, stream).is_err());
    assert_eq!(pending(&sub), 0);
}
