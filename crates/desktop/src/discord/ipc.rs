//! Windows Discord RPC v1, length-prefixed little-endian frames. All IO
//! runs on the presence worker with a deadline per exchange.
use serde_json::{Value, json};
use std::{
    io::{self, ErrorKind},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    time::timeout,
};
const MAX: usize = 64 * 1024;
const WAIT: Duration = Duration::from_millis(1200);
static SEQ: AtomicU64 = AtomicU64::new(1);

async fn write(pipe: &mut (impl AsyncWrite + Unpin), op: u32, body: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(body)?;
    if bytes.len() > MAX {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut buffer = Vec::with_capacity(bytes.len() + 8);
    buffer.extend(op.to_le_bytes());
    buffer.extend((bytes.len() as u32).to_le_bytes());
    buffer.extend(bytes);
    pipe.write_all(&buffer).await
}
async fn read(pipe: &mut (impl AsyncRead + Unpin)) -> io::Result<(u32, Value)> {
    let op = pipe.read_u32_le().await?;
    let size = pipe.read_u32_le().await? as usize;
    if size > MAX {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    pipe.read_exact(&mut bytes).await?;
    Ok((op, serde_json::from_slice(&bytes)?))
}
async fn response(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    nonce: Option<&str>,
) -> io::Result<()> {
    for _ in 0..8 {
        let (op, body) = read(pipe).await?;
        match op {
            3 => write(pipe, 4, &body).await?,
            2 => return Err(ErrorKind::ConnectionAborted.into()),
            1 if body["evt"] == "ERROR" => return Err(ErrorKind::PermissionDenied.into()),
            1 if nonce.is_none() && body["evt"] == "READY" => return Ok(()),
            1 if nonce.is_some()
                && body["nonce"].as_str() == nonce
                && body["cmd"] == "SET_ACTIVITY" =>
            {
                return Ok(());
            }
            _ => {}
        }
    }
    Err(ErrorKind::InvalidData.into())
}
async fn handshake(pipe: &mut (impl AsyncRead + AsyncWrite + Unpin), app: &str) -> io::Result<()> {
    timeout(WAIT, async {
        write(pipe, 0, &json!({"v":1,"client_id":app})).await?;
        response(pipe, None).await
    })
    .await?
}
async fn set(pipe: &mut (impl AsyncRead + AsyncWrite + Unpin), activity: &Value) -> io::Result<()> {
    let nonce = SEQ.fetch_add(1, Ordering::Relaxed).to_string();
    let command = json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":activity},"nonce":nonce});
    timeout(WAIT, async {
        write(pipe, 1, &command).await?;
        response(pipe, Some(&nonce)).await
    })
    .await?
}

pub struct Rpc(Option<(String, NamedPipeClient)>);
impl Rpc {
    pub fn new() -> Self {
        Self(None)
    }
    pub async fn update(&mut self, app: &str, activity: &Value) -> io::Result<()> {
        if self.0.as_ref().is_some_and(|(previous, _)| previous != app) {
            self.close().await;
        }
        let mut pipe = if let Some((_, pipe)) = self.0.take() {
            pipe
        } else {
            let mut pipe = (0..10)
                .find_map(|i| {
                    ClientOptions::new()
                        .open(format!(r"\\.\pipe\discord-ipc-{i}"))
                        .ok()
                })
                .ok_or(ErrorKind::NotFound)?;
            handshake(&mut pipe, app).await?;
            pipe
        };
        set(&mut pipe, activity).await?;
        self.0 = Some((app.into(), pipe));
        Ok(())
    }
    pub async fn close(&mut self) {
        if let Some((_, mut pipe)) = self.0.take() {
            let _ = timeout(Duration::from_millis(500), async {
                set(&mut pipe, &Value::Null).await?;
                write(&mut pipe, 2, &json!({})).await
            })
            .await;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::duplex, net::windows::named_pipe::ServerOptions};
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
    #[test]
    fn temporary_named_pipe_handshake_ping_activity_and_clear() {
        runtime().block_on(async {
            let path = format!(r"\\.\pipe\fluo-private-test-{}", std::process::id());
            let mut pipe = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&path)
                .unwrap();
            let server = tokio::spawn(async move {
                pipe.connect().await.unwrap();
                let (op, hello) = read(&mut pipe).await.unwrap();
                assert_eq!(op, 0);
                assert_eq!(hello, json!({"v":1,"client_id":"123456789012345678"}));
                write(&mut pipe, 1, &json!({"cmd":"DISPATCH","evt":"READY"}))
                    .await
                    .unwrap();
                for expected in [json!({"details":"Test"}), Value::Null] {
                    let (op, request) = read(&mut pipe).await.unwrap();
                    assert_eq!(op, 1);
                    assert_eq!(request["cmd"], "SET_ACTIVITY");
                    assert_eq!(request["args"]["activity"], expected);
                    write(&mut pipe, 3, &json!({"ping":"one"})).await.unwrap();
                    assert_eq!(read(&mut pipe).await.unwrap(), (4, json!({"ping":"one"})));
                    write(
                        &mut pipe,
                        1,
                        &json!({"cmd":"SET_ACTIVITY","nonce":request["nonce"]}),
                    )
                    .await
                    .unwrap();
                }
                assert_eq!(read(&mut pipe).await.unwrap().0, 2);
            });
            let mut client = ClientOptions::new().open(path).unwrap();
            handshake(&mut client, "123456789012345678").await.unwrap();
            set(&mut client, &json!({"details":"Test"})).await.unwrap();
            set(&mut client, &Value::Null).await.unwrap();
            write(&mut client, 2, &json!({})).await.unwrap();
            server.await.unwrap();
        })
    }
    #[test]
    fn bounded_reads_refuse_oversize_errors_and_timeout() {
        runtime().block_on(async {
            let (mut client, mut fake) = duplex(2048);
            fake.write_all(&[1, 0, 0, 0, 255, 255, 255, 255])
                .await
                .unwrap();
            assert!(read(&mut client).await.is_err());
            write(&mut fake, 1, &json!({"evt":"ERROR","message":"secret"}))
                .await
                .unwrap();
            assert!(handshake(&mut client, "mock").await.is_err());
            assert!(
                timeout(Duration::from_millis(25), read(&mut client))
                    .await
                    .is_err()
            );
        })
    }
}
