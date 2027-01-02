//! Public release lookups are opt-in. The endpoint and headers are controlled by Rust.
pub mod account;
pub mod cast;
pub mod frames;
pub mod media;
pub mod queue;
pub(crate) mod vault;
use crate::{Preview, describe};
use fluo_core::editions::Edition;
use fluo_core::{Error, Library, Result, vndb as api};
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::Value;
use std::sync::Arc;
use std::{
    io::Read,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::State;

const OFFLINE: &str = "VNDB недоступна";
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

fn send(client: &Client, url: &str, body: &Value) -> Result<Value> {
    let response = client
        .post(url)
        .json(body)
        .send()
        .map_err(|_| Error::Invalid(OFFLINE))?;
    if response.status().as_u16() == 429 {
        return Err(Error::Invalid(LIMIT));
    }
    if response.status().is_client_error() {
        return Err(Error::Invalid("VNDB отклонила запрос"));
    }
    if !response.status().is_success() {
        return Err(Error::Invalid(OFFLINE));
    }
    let mut bytes = Vec::new();
    response.take(MAX_RESPONSE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(Error::Invalid(OFFLINE));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

const LIMIT: &str = "VNDB ограничила частоту запросов. Повторите попытку позже.";
const CANCELLED: &str = "Запрос отменён";

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(15))
        .user_agent("Fluo-VN-Launcher/1.7.1")
        .build()
        .map_err(|_| Error::Invalid(OFFLINE))
}

fn pace(cancelled: impl Fn() -> bool) -> Result<()> {
    loop {
        if cancelled() {
            return Err(Error::Invalid(CANCELLED));
        }
        {
            let mut last = LAST.lock().map_err(|_| Error::Invalid(OFFLINE))?;
            if !last.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
                *last = Some(Instant::now());
                return Ok(());
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}

pub fn lookup(cancelled: impl Fn() -> bool) -> impl FnMut(&Value) -> Result<Value> {
    let mut http = None;
    move |body| {
        if http.is_none() {
            http = Some(client()?);
        }
        pace(&cancelled)?;
        send(
            http.as_ref().ok_or(Error::Invalid(OFFLINE))?,
            "https://api.vndb.org/kana/release",
            body,
        )
    }
}

#[derive(Default, Clone)]
pub struct Requests(Arc<Mutex<Option<Arc<str>>>>);
struct Request {
    owner: Requests,
    token: Arc<str>,
}

impl Requests {
    fn begin(&self, token: &str) -> Result<Request> {
        if token.is_empty() || token.len() > 80 {
            return Err(Error::Invalid(CANCELLED));
        }
        let mut current = self.0.lock().map_err(|_| Error::Invalid(CANCELLED))?;
        if current.is_some() {
            return Err(Error::Invalid("Другой запрос VNDB ещё не завершён"));
        }
        let token: Arc<str> = token.into();
        *current = Some(token.clone());
        Ok(Request {
            owner: self.clone(),
            token,
        })
    }
    fn cancel(&self, token: &str) {
        if let Ok(mut current) = self.0.lock()
            && current.as_deref() == Some(token)
        {
            current.take();
        }
    }
}
impl Request {
    fn cancelled(&self) -> bool {
        !self
            .owner
            .0
            .lock()
            .is_ok_and(|v| v.as_ref().is_some_and(|id| Arc::ptr_eq(id, &self.token)))
    }
    fn commit<T>(&self, apply: impl FnOnce() -> Result<T>) -> Result<T> {
        let current = self.owner.0.lock().map_err(|_| Error::Invalid(CANCELLED))?;
        if !current
            .as_ref()
            .is_some_and(|id| Arc::ptr_eq(id, &self.token))
        {
            return Err(Error::Invalid(CANCELLED));
        }
        apply()
    }
    fn post(&self, client: &Client, route: &str, body: &Value) -> Result<Value> {
        pace(|| self.cancelled())?;
        let url = match route {
            "vn" => "https://api.vndb.org/kana/vn",
            "character" => "https://api.vndb.org/kana/character",
            "release" => "https://api.vndb.org/kana/release",
            _ => return Err(Error::Invalid(OFFLINE)),
        };
        send(client, url, body)
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        if let Ok(mut current) = self.owner.0.lock()
            && current
                .as_ref()
                .is_some_and(|id| Arc::ptr_eq(id, &self.token))
        {
            current.take();
        }
    }
}

fn download(
    id: &str,
    mut post: impl FnMut(&'static str, &Value) -> Result<Value>,
    cancelled: impl Fn() -> bool,
) -> Result<Value> {
    let vn = post("vn", &api::details_query(id)?)?;
    if cancelled() {
        return Err(Error::Invalid(CANCELLED));
    }
    if vn["results"][0]["id"] != id {
        return Err(Error::Invalid("Запись VNDB не найдена"));
    }
    let releases = match post("release", &api::releases_query(id)?) {
        Err(e @ Error::Invalid(LIMIT)) => return Err(e),
        result => result.ok(),
    };
    if cancelled() {
        return Err(Error::Invalid(CANCELLED));
    }
    api::metadata(id, &vn, releases.as_ref())
}

#[tauri::command]
pub fn cancel_vn(state: State<'_, Arc<Preview>>, token: String) {
    state.requests.cancel(&token)
}

#[tauri::command]
pub async fn find_vn(
    state: State<'_, Arc<Preview>>,
    query: String,
    online: bool,
    token: String,
) -> std::result::Result<Vec<api::Candidate>, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        if !online {
            return Library::inspect(&owner.root)
                .and_then(|db| db.search_cached(&query))
                .map_err(describe);
        }
        let body = api::search_query(&query).map_err(describe)?;
        let reply = task
            .post(&client().map_err(describe)?, "vn", &body)
            .map_err(describe)?;
        task.commit(|| api::candidates(&reply)).map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn bind_vn(
    state: State<'_, Arc<Preview>>,
    game: i64,
    expected: Option<String>,
    id: String,
    language: String,
    online: bool,
    token: String,
) -> std::result::Result<Value, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let http = online.then(client).transpose().map_err(describe)?;
        let update = if let Some(http) = &http {
            Some(
                download(
                    &id,
                    |route, body| task.post(http, route, body),
                    || task.cancelled(),
                )
                .map_err(describe)?,
            )
        } else {
            None
        };
        let plan = http
            .as_ref()
            .and_then(|_| media::Plan::automatic(&owner.root, game, &id));
        task.commit(|| {
            Library::open(&owner.root)?.link_vn(
                game,
                expected.as_deref(),
                &id,
                &language,
                update,
            )?;
            if expected.as_deref() != Some(&id) {
                owner.sync.reset()?;
            }
            Ok(())
        })
        .map_err(describe)?;
        owner.scan.invalidate()?;
        let report = match (plan, http) {
            (Some(plan), Some(http)) => plan.fetch(&task, |item| media::get(&http, item)),
            _ => media::Report::default(),
        };
        Ok(report.payload())
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn unbind_vn(
    state: State<'_, Arc<Preview>>,
    game: i64,
    expected: String,
) -> std::result::Result<(), String> {
    let _guard = state.read()?;
    let _task = state.requests.begin("unbind").map_err(describe)?;
    Library::open(&state.root)
        .and_then(|mut db| db.unlink_vn(game, &expected))
        .map_err(describe)?;
    state.sync.reset().map_err(describe)?;
    state.scan.invalidate()
}

/// Only a small plain-text projection is exposed to the webview. No remote
/// images, URLs or marked spoiler text are passed through to the renderer.
#[tauri::command]
pub fn vn_info(
    state: State<'_, Arc<Preview>>,
    id: String,
) -> std::result::Result<Option<Value>, String> {
    let _guard = state.read()?;
    let Some(doc) = Library::inspect(&state.root)
        .and_then(|db| db.cached_vn(&id))
        .map_err(describe)?
    else {
        return Ok(None);
    };
    Ok(Some(api::novel_details(&doc)))
}

pub struct Editions {
    game: i64,
    vn: String,
    rows: Vec<Edition>,
}
#[tauri::command]
pub fn selected_edition(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
) -> std::result::Result<Option<Edition>, String> {
    let _guard = state.read()?;
    Library::inspect(&state.root)
        .and_then(|db| db.edition(game, &vn))
        .map_err(describe)
}
#[tauri::command]
pub async fn fetch_editions(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    token: String,
) -> std::result::Result<Vec<Edition>, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        Library::inspect(&owner.root)
            .and_then(|db| db.edition(game, &vn))
            .map_err(describe)?;
        let http = client().map_err(describe)?;
        let rows = fluo_core::editions::fetch(
            &vn,
            |body| task.post(&http, "release", body),
            || task.cancelled(),
        )
        .map_err(describe)?;
        task.commit(|| {
            let mut list = owner
                .editions
                .lock()
                .map_err(|_| Error::Invalid(CANCELLED))?;
            *list = Some(Editions {
                game,
                vn,
                rows: rows.clone(),
            });
            Ok(rows)
        })
        .map_err(describe)
    })
    .await
    .map_err(describe)?
}
fn choose(
    owner: &Preview,
    game: i64,
    vn: &str,
    id: Option<&str>,
) -> std::result::Result<(), String> {
    let _guard = owner.read()?;
    let item = if let Some(id) = id {
        let list = owner.editions.lock().map_err(describe)?;
        Some(
            list.as_ref()
                .filter(|l| l.game == game && l.vn == vn)
                .and_then(|l| l.rows.iter().find(|row| row.id == id))
                .cloned()
                .ok_or("Загрузите список изданий заново")?,
        )
    } else {
        None
    };
    Library::open(&owner.root)
        .and_then(|mut db| db.set_edition(game, vn, item.as_ref()))
        .map_err(describe)
}
#[tauri::command]
pub fn choose_edition(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    id: Option<String>,
) -> std::result::Result<(), String> {
    choose(&state, game, &vn, id.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };

    #[test]
    fn release_lookup_posts_only_query_fields_and_parses_a_local_response() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/release", socket.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = socket.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut content_length = 0;
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /release "));
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                assert!(!line.to_lowercase().starts_with("authorization:"));
                if let Some(size) = line.to_lowercase().strip_prefix("content-length: ") {
                    content_length = size.trim().parse::<usize>().unwrap();
                }
            }
            let mut body = vec![0; content_length];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"filters":["extlink","=",["steam",1001]]})
            );
            let response = r#"{"results":[],"more":false}"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(4))
            .build()
            .unwrap();
        let body = json!({"filters":["extlink","=",["steam",1001]]});
        let response = send(&client, &url, &body).unwrap();
        server.join().unwrap();
        assert_eq!(response["more"], false);
    }

    #[test]
    fn cancelled_lookup_cannot_commit_even_if_the_network_returns_late() {
        let dir = tempfile::tempdir().unwrap();
        let db = &mut Library::open(dir.path()).unwrap();
        let game = db.add_game("Custom", r"D:\test", "demo.exe").unwrap();
        let queue = Requests::default();
        let task = queue.begin("test-1").unwrap();
        let answer = json!({"results":[{"id":"v123","title":"Sample"}]});
        let mut calls = 0;
        let result = download(
            "v123",
            |route, body| {
                assert_eq!(route, "vn");
                assert_eq!(body["filters"], json!(["id", "=", "v123"]));
                queue.cancel("test-1");
                calls += 1;
                Ok(answer.clone())
            },
            || task.cancelled(),
        );
        assert!(result.is_err());
        assert_eq!(calls, 1);
        assert!(
            task.commit(|| db.link_vn(game, None, "v123", "keep", None))
                .is_err()
        );
        assert!(db.snapshot().unwrap().games[0].vndb_id.is_none());
        let next = queue.begin("test-2").unwrap();
        drop(task);
        assert!(!next.cancelled());
    }
    #[test]
    fn failed_optional_edition_lookup_preserves_novel_data_and_does_not_send_private_fields() {
        let mut requests = vec![];
        let item = download(
            "v123",
            |route, body| {
                requests.push((route, body.clone()));
                if route == "release" {
                    return Err(Error::Invalid(OFFLINE));
                }
                Ok(json!({"results":[{"id":"v123","title":"Sample"}]}))
            },
            || false,
        )
        .unwrap();
        assert_eq!(item["Title"], "Sample");
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[1].1["filters"],
            json!(["vn", "=", ["id", "=", "v123"]])
        );
        assert!(
            requests
                .iter()
                .all(|(_, body)| body.as_object().unwrap().len() == 3)
        );
        assert!(item.get("Publishers").is_none());
    }
    #[test]
    fn novel_request_rate_limit_and_cancel_are_recognized() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/vn", socket.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let (mut stream, _) = socket.accept().unwrap();
            let mut chunk = [0; 512];
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let n = stream.read(&mut chunk).unwrap();
            assert!(String::from_utf8_lossy(&chunk[..n]).starts_with("POST /vn "));
            stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        assert!(matches!(
            send(&client, &url, &json!({})),
            Err(Error::Invalid(LIMIT))
        ));
        worker.join().unwrap();
        assert!(matches!(pace(|| true), Err(Error::Invalid(CANCELLED))));
    }

    #[test]
    fn edition_selection_requires_an_approved_result_for_the_same_game_and_novel() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Preview::open(dir.path().join("test")).unwrap();
        let mut db = Library::open(&owner.root).unwrap();
        let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let vn = api::metadata(
            "v42",
            &json!({"results":[{"id":"v42","title":"Demo"}]}),
            None,
        )
        .unwrap();
        db.link_vn(game, None, "v42", "keep", Some(vn)).unwrap();
        assert!(choose(&owner, game, "v42", Some("r1")).is_err());
        let rows = fluo_core::editions::parse(
            "v42",
            &json!({"results":[{"id":"r1","title":"Demo","vns":[{"id":"v42"}]}]}),
        )
        .unwrap()
        .0;
        *owner.editions.lock().unwrap() = Some(Editions {
            game,
            vn: "v42".into(),
            rows,
        });
        assert!(choose(&owner, game + 1, "v42", Some("r1")).is_err());
        assert!(choose(&owner, game, "v42", Some("r2")).is_err());
        choose(&owner, game, "v42", Some("r1")).unwrap();
        assert_eq!(db.edition(game, "v42").unwrap().unwrap().id, "r1");
        choose(&owner, game, "v42", None).unwrap();
        assert!(db.edition(game, "v42").unwrap().is_none());
    }
}
