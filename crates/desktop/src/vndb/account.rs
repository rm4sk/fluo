//! Credentials only travel to the fixed VNDB API and never return to the webview.
pub mod background;
pub mod removal;
pub mod review;
use super::{CANCELLED, Client, LIMIT, MAX_RESPONSE, OFFLINE, Request, client, pace, vault};
use crate::{Preview, describe};
use fluo_core::{
    Error, Result,
    vndb::account::{self, Identity, OTHER, PERMISSIONS},
};
use reqwest::{
    blocking::RequestBuilder,
    header::{AUTHORIZATION, HeaderValue},
};
use serde_json::Value;
use std::{io::Read, path::Path, sync::Arc};
use tauri::State;
use zeroize::Zeroizing;
const REVOKED: &str = "VNDB отклонила токен. Проверьте права или создайте новый токен.";
const INVALID: &str = "Проверьте токен. Нужна полная строка без пробелов.";
const BAD: &str = "Не удалось прочитать ответ VNDB";

fn valid(s: &str) -> Result<&str> {
    if !(10..=2048).contains(&s.len()) || !s.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(Error::Invalid(INVALID));
    }
    Ok(s)
}
fn authenticated(
    http: &Client,
    secret: &str,
    route: &str,
    body: Option<&Value>,
) -> Result<RequestBuilder> {
    let header = authorization(secret)?;
    let req = match (route, body) {
        ("authinfo", None) => http.get("https://api.vndb.org/kana/authinfo"),
        ("ulist", Some(query)) => http.post("https://api.vndb.org/kana/ulist").json(query),
        _ => return Err(Error::Invalid(BAD)),
    };
    Ok(req.header(AUTHORIZATION, header))
}
fn authorization(secret: &str) -> Result<HeaderValue> {
    let value = Zeroizing::new(format!("Token {}", valid(secret)?));
    let mut header =
        HeaderValue::from_bytes(value.as_bytes()).map_err(|_| Error::Invalid(INVALID))?;
    header.set_sensitive(true);
    Ok(header)
}

fn send(task: &Request, req: RequestBuilder) -> Result<Value> {
    pace(|| task.cancelled())?;
    parse_response(req, false)
}
fn parse_response(req: RequestBuilder, empty: bool) -> Result<Value> {
    let response = req.send().map_err(|_| Error::Invalid(OFFLINE))?;
    match response.status().as_u16() {
        401 | 403 => return Err(Error::Invalid(REVOKED)),
        429 => return Err(Error::Invalid(LIMIT)),
        200..=299 => {}
        400..=499 => return Err(Error::Invalid("VNDB отклонила запрос")),
        _ => return Err(Error::Invalid(OFFLINE)),
    }
    if empty {
        return Ok(Value::Null);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    response
        .take(MAX_RESPONSE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Invalid(OFFLINE))?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(Error::Invalid(BAD));
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Invalid(BAD))
}

fn stored(root: &Path) -> Result<Zeroizing<Vec<u8>>> {
    vault::unprotect(&account::load_blob(root)?)
}
fn as_token(bytes: &[u8]) -> Result<&str> {
    valid(std::str::from_utf8(bytes).map_err(|_| Error::Invalid(INVALID))?)
}
fn authorize(
    root: &Path,
    task: &Request,
    supplied: Option<&str>,
    get: impl FnOnce(&str) -> Result<Value>,
) -> Result<Value> {
    let saved;
    let key = if let Some(token) = supplied {
        valid(token.trim())?
    } else {
        saved = stored(root)?;
        as_token(&saved)?
    };
    if task.cancelled() {
        return Err(Error::Invalid(CANCELLED));
    }
    let reply = get(key).and_then(|v| Identity::parse(&v));
    task.commit(|| {
        let user = match reply {
            Err(e @ Error::Invalid(REVOKED | PERMISSIONS)) if supplied.is_none() => {
                account::checked(root, None)?;
                return Err(e);
            }
            x => x?,
        };
        if supplied.is_some() {
            account::remember(root, &user, &vault::protect(key.as_bytes())?)?;
        } else if account::status(root)?["id"] != user.id() {
            account::checked(root, None)?;
            return Err(Error::Invalid(OTHER));
        } else {
            account::checked(root, Some(&user))?;
        }
        account::status(root)
    })
}
#[tauri::command]
pub fn vn_account_status(state: State<'_, Arc<Preview>>) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    account::status(&state.root).map_err(describe)
}
#[tauri::command]
pub async fn verify_vn_account(
    state: State<'_, Arc<Preview>>,
    token: String,
    secret: Option<String>,
) -> std::result::Result<Value, String> {
    let secret = secret.map(Zeroizing::new);
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        owner.sync.reset().map_err(describe)?;
        authorize(
            &owner.root,
            &task,
            secret.as_ref().map(|s| s.as_str()),
            |key| send(&task, authenticated(&client()?, key, "authinfo", None)?),
        )
        .map_err(describe)
    })
    .await
    .map_err(describe)?
}
#[tauri::command]
pub fn disconnect_vn_account(
    state: State<'_, Arc<Preview>>,
    forget: bool,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    let _task = state.requests.begin("disconnect").map_err(describe)?;
    state.sync.reset().map_err(describe)?;
    account::disconnect(&state.root, forget)
        .and_then(|()| account::status(&state.root))
        .map_err(describe)
}
fn compare(
    root: &Path,
    task: &Request,
    mut request: impl FnMut(&str, &str, Option<&Value>) -> Result<Value>,
) -> Result<fluo_core::vndb::sync::Plan> {
    let bytes = stored(root)?;
    let secret = as_token(&bytes)?;
    let status = authorize(root, task, None, |saved| {
        if saved != secret {
            return Err(Error::Invalid(CANCELLED));
        }
        request(secret, "authinfo", None)
    })?;
    let user = status["id"].as_str().ok_or(Error::Invalid(BAD))?;
    let list = fluo_core::vndb::sync::fetch(user, None, |query| {
        if task.cancelled() {
            return Err(Error::Invalid(CANCELLED));
        }
        request(secret, "ulist", Some(query))
    })?;
    task.commit(|| {
        fluo_core::Library::inspect(root)?.compare_list(user, &list, status["playtime"] == true)
    })
}

#[tauri::command]
pub async fn compare_vn_list(
    state: State<'_, Arc<Preview>>,
    token: String,
) -> std::result::Result<Value, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let http = client().map_err(describe)?;
        let plan = compare(&owner.root, &task, |secret, route, body| {
            send(&task, authenticated(&http, secret, route, body)?)
        })
        .map_err(describe)?;
        task.commit(|| owner.sync.preview(&token, plan))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}
#[cfg(test)]
mod tests {
    use super::super::Requests;
    use super::*;
    use fluo_core::Library;
    use serde_json::json;
    use tempfile::tempdir;
    fn user() -> Value {
        json!({"id":"u41","username":"Demo","permissions":["listread","listwrite"]})
    }
    #[test]
    fn credentials_are_scoped_to_the_verified_account_and_never_appear_in_results() {
        let d = tempdir().unwrap();
        let r = d.path();
        Library::open(r).unwrap();
        let req = Requests::default().begin("one").unwrap();
        let secret = "test-fixture-only";
        for bad in ["short", "contains whitespace", "line\r\nbreaks-in-header"] {
            assert!(authorize(r, &req, Some(bad), |_| panic!("invalid")).is_err());
        }
        let status = authorize(r, &req, Some(secret), |s| {
            assert_eq!(s.as_bytes(), secret.as_bytes());
            let request = authenticated(&client()?, s, "authinfo", None)?
                .build()
                .unwrap();
            assert_eq!(request.url().as_str(), "https://api.vndb.org/kana/authinfo");
            assert_eq!(request.method(), reqwest::Method::GET);
            assert!(request.headers()[reqwest::header::AUTHORIZATION].is_sensitive());
            assert!(!format!("{request:?}").contains(secret));
            Ok(user())
        })
        .unwrap();
        assert_eq!(status["id"], "u41");
        assert!(!status.to_string().contains(secret));
        let blob = account::load_blob(r).unwrap();
        assert!(!blob.windows(secret.len()).any(|p| p == secret.as_bytes()));
        assert!(authorize(r, &req, None, |_| Err(Error::Invalid(OFFLINE))).is_err());
        assert_eq!(account::status(r).unwrap()["invalid"], false);
        assert!(
            authorize(r, &req, Some("unauthorized-new-key"), |_| Err(
                Error::Invalid(REVOKED)
            ))
            .is_err()
        );
        assert_eq!(account::load_blob(r).unwrap(), blob);
        assert_eq!(account::status(r).unwrap()["invalid"], false);
        assert!(authorize(r, &req, None, |_| Err(Error::Invalid(REVOKED))).is_err());
        assert_eq!(account::status(r).unwrap()["invalid"], true);
        let status = authorize(r, &req, None, |s| {
            assert!(s.as_bytes() == secret.as_bytes());
            Ok(user())
        })
        .unwrap();
        assert_eq!(status["invalid"], false);
        assert!(
            authorize(r, &req, None, |_| {
                let mut u = user();
                u["id"] = json!("u42");
                Ok(u)
            })
            .is_err()
        );
        assert_eq!(account::status(r).unwrap()["invalid"], true);
    }
    #[test]
    fn cancel_during_authinfo_does_not_save_a_token() {
        let d = tempdir().unwrap();
        Library::open(d.path()).unwrap();
        let q = Requests::default();
        let task = q.begin("cancel").unwrap();
        assert!(
            authorize(d.path(), &task, Some("test-fixture-only"), |_| {
                q.cancel("cancel");
                Ok(user())
            })
            .is_err()
        );
        assert!(!d.path().join("vndb_token.dat").exists());
    }

    #[test]
    fn list_review_validates_identity_first_and_does_not_send_game_fields() {
        let d = tempdir().unwrap();
        let r = d.path();
        let mut db = Library::open(r).unwrap();
        db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let job = Requests::default().begin("review").unwrap();
        authorize(r, &job, Some("test-fixture-only"), |_| Ok(user())).unwrap();
        let mut calls = 0;
        assert!(
            compare(r, &job, |_, route, _| {
                assert_eq!(route, "authinfo");
                let mut other = user();
                other["id"] = json!("u42");
                Ok(other)
            })
            .is_err()
        );
        let plan=compare(r,&job,|_,route,body|{
            calls+=1;
            if route=="authinfo"{return Ok(user())}
            assert_eq!(route,"ulist");
            let query=body.unwrap();
            assert_eq!(query["user"],"u41");
            assert!(query.get("filters").is_none());
            assert!(!query.to_string().contains("Demo"));
            Ok(json!({"more":false,"results":[{"id":"v4","vote":85,"labels":[{"id":2}],"vn":{"title":"Demo"}}]}))
        }).unwrap();
        assert_eq!(calls, 2);
        assert_eq!(plan.suggestions.len(), 1);
        assert!(db.snapshot().unwrap().games[0].vndb_id.is_none());
    }

    #[test]
    fn loopback_update_accepts_empty_success_and_does_not_expose_http_error_bodies() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        for (code, expected) in [
            ("204 No Content", None),
            ("429 Too Many Requests", Some(LIMIT)),
            ("401 Unauthorized", Some(REVOKED)),
            ("503 Service Unavailable", Some(OFFLINE)),
        ] {
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/kana/ulist/v7", socket.local_addr().unwrap());
            let server = thread::spawn(move || {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut header = Vec::new();
                for b in std::io::BufReader::new(&stream).bytes().take(16384) {
                    header.push(b.unwrap());
                    if header.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let s = String::from_utf8(header).unwrap();
                assert!(s.starts_with("PATCH /kana/ulist/v7 HTTP/1.1"));
                assert!(
                    s.to_ascii_lowercase()
                        .contains("authorization: token sample-offline-only")
                );
                let response = if expected.is_some() {
                    "server-only-error"
                } else {
                    ""
                };
                write!(
                    stream,
                    "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
            });
            let result = parse_response(
                http.patch(url)
                    .header(AUTHORIZATION, authorization("sample-offline-only").unwrap()),
                true,
            );
            server.join().unwrap();
            assert_eq!(result.err().map(|e| e.to_string()).as_deref(), expected);
        }
    }
}
