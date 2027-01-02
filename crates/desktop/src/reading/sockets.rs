//! Opt-in local connections only. Resolve loopback literals directly, never
//! follow redirects and never send a line back to any peer.
use super::{Input, Reading};
use std::{
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, atomic::Ordering},
    thread,
    time::Duration,
};
use tungstenite::{
    Error, Message, WebSocket, accept_hdr_with_config,
    client::client_with_config,
    handshake::server::{ErrorResponse, Request, Response},
    http::Uri,
    protocol::WebSocketConfig,
};

fn loopback(host: &str) -> Option<IpAddr> {
    match host.to_ascii_lowercase().as_str() {
        "127.0.0.1" | "localhost" => Some(Ipv4Addr::LOCALHOST.into()),
        "[::1]" | "::1" => Some(Ipv6Addr::LOCALHOST.into()),
        _ => None,
    }
}
fn endpoint(p: &Reading) -> Option<SocketAddr> {
    let uri = p.url.parse::<Uri>().ok()?;
    if uri.scheme_str() != Some("ws") || uri.authority()?.as_str().contains('@') {
        return None;
    }
    let host = loopback(uri.host()?)?;
    let port = uri.port_u16()?;
    if port == 0 || port == 80 || (p.server && port == p.port) {
        return None;
    }
    Some(SocketAddr::new(host, port))
}
pub(crate) fn validate(p: &Reading) -> Result<(), String> {
    if p.active() && p.client && endpoint(p).is_none() {
        return Err("Для клиента укажите локальный адрес вида ws://127.0.0.1:6677. Порт должен отличаться от порта сервера.".into());
    }
    Ok(())
}
fn config() -> WebSocketConfig {
    let limit = Some(fluo_core::reading::MAX_MESSAGE);
    WebSocketConfig::default()
        .read_buffer_size(8192)
        .write_buffer_size(4096)
        .max_message_size(limit)
        .max_frame_size(limit)
}
fn prepare(socket: &TcpStream) -> std::io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_millis(300)))?;
    socket.set_write_timeout(Some(Duration::from_millis(300)))
}
fn receive(input: &Input, mut ws: WebSocket<TcpStream>) {
    while !input.stopped() {
        match ws.read() {
            Ok(Message::Text(line)) => input.receive(&line, false),
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
            Err(_) => break,
        }
    }
    let _ = ws.close(None);
}

fn local_request(request: &Request) -> bool {
    let Some(authority) = request
        .headers()
        .get("Host")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<tungstenite::http::uri::Authority>().ok())
    else {
        return false;
    };
    if loopback(authority.host()).is_none() {
        return false;
    }
    request.headers().get_all("Origin").iter().all(|value| {
        value
            .to_str()
            .ok()
            .and_then(|v| v.parse::<Uri>().ok())
            .is_some_and(|uri| uri.host().and_then(loopback).is_some())
    })
}

pub(super) fn listen(input: &Arc<Input>) {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, input.prefs.port)) else {
        input.failed.store(true, Ordering::Relaxed);
        return;
    };
    if listener.set_nonblocking(true).is_err() {
        input.failed.store(true, Ordering::Relaxed);
        return;
    }
    let shared = input.clone();
    thread::spawn(move || {
        let mut peers: Vec<thread::JoinHandle<()>> = Vec::new();
        while !shared.stopped() {
            peers.retain(|p| !p.is_finished());
            match listener.accept() {
                Ok((socket, peer)) if peer.ip().is_loopback() && peers.len() < 8 => {
                    let input = shared.clone();
                    peers.push(thread::spawn(move || {
                        if prepare(&socket).is_err() {
                            return;
                        }
                        let check =
                            |req: &Request, res: Response| -> Result<Response, ErrorResponse> {
                                if local_request(req) {
                                    Ok(res)
                                } else {
                                    let mut denied = ErrorResponse::new(None);
                                    *denied.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
                                    Err(denied)
                                }
                            };
                        if let Ok(ws) = accept_hdr_with_config(socket, check, Some(config())) {
                            input.clients.fetch_add(1, Ordering::Relaxed);
                            receive(&input, ws);
                            input.clients.fetch_sub(1, Ordering::Relaxed);
                        }
                    }));
                }
                Ok(_) => thread::sleep(Duration::from_millis(25)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(40))
                }
                Err(_) => {
                    shared.failed.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
    });
}

pub(super) fn connect(input: &Arc<Input>) {
    let Some(addr) = endpoint(&input.prefs) else {
        return;
    };
    let input = input.clone();
    thread::spawn(move || {
        while !input.stopped() {
            if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500))
                && prepare(&stream).is_ok()
                && !input.stopped()
                && let Ok((ws, _)) =
                    client_with_config(input.prefs.url.as_str(), stream, Some(config()))
            {
                input.connected.store(true, Ordering::Relaxed);
                receive(&input, ws);
                input.connected.store(false, Ordering::Relaxed);
            }
            for _ in 0..20 {
                if input.stopped() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    });
}
