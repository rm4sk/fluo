//! Translate a stored description or the built-in example. The webview
//! supplies identifiers only. No raw network errors (which may contain the
//! original text in the URL) are returned to the user or logs.
use crate::{Preview, describe};
use fluo_core::{
    Error, Library, Result, Settings,
    translation::{self, Provider, TranslationPrefs},
};
use reqwest::{
    Url,
    blocking::{Client, Request},
    redirect::Policy,
};
use serde_json::{Value, json};
use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::State;

const SAMPLE: &str = "A summer journey begins on a small island.";
const DENIED: &str = "Включите перевод описаний в настройках на этом компьютере.";
const BAD_HOST: &str = "Укажите адрес Lingva с HTTPS без логина, пароля и параметров.";
const CANCELLED: &str = "Перевод отменён";
const BUSY: &str = "Дождитесь завершения предыдущего перевода.";
const INVALID: &str = "Сервис перевода вернул некорректный ответ.";
const OFFLINE: &str = "Сервис перевода недоступен. Проверьте подключение и адрес сервера.";
const LIMIT: &str = "Сервис ограничил частоту переводов. Повторите попытку позже.";
const MAX_RESPONSE: usize = 1024 * 1024;

fn lingva(raw: &str) -> Result<Url> {
    let raw = raw.trim();
    if !raw.starts_with("https://")
        || raw.contains(['\\', '\n', '\r', '\t'])
        || raw
            .trim_start_matches("https://")
            .split('/')
            .next()
            .is_none_or(|s| s.is_empty() || s.contains('@'))
    {
        return Err(Error::Invalid(BAD_HOST));
    }
    let url = Url::parse(raw).map_err(|_| Error::Invalid(BAD_HOST))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid(BAD_HOST));
    }
    Ok(url)
}

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .user_agent("Fluo-VN-Launcher/1.7.1")
        .build()
        .map_err(|_| Error::Invalid(OFFLINE))
}

fn build(c: &Client, p: &TranslationPrefs, text: &str) -> Result<Request> {
    let lang = p.target.as_str();
    if !translation::TARGETS.contains(&lang) {
        return Err(Error::Invalid(INVALID));
    }
    let request = match p.service {
        Provider::Google => {
            let mut url = Url::parse("https://translate.googleapis.com/translate_a/single")
                .map_err(|_| Error::Invalid(INVALID))?;
            url.query_pairs_mut().extend_pairs([
                ("client", "gtx"),
                ("sl", "auto"),
                ("tl", lang),
                ("dt", "t"),
                ("ie", "UTF-8"),
                ("oe", "UTF-8"),
            ]);
            let body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("q", text)
                .finish();
            c.post(url)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body)
        }
        Provider::MyMemory => {
            let mut url = Url::parse("https://api.mymemory.translated.net/get")
                .map_err(|_| Error::Invalid(INVALID))?;
            url.query_pairs_mut()
                .append_pair("q", text)
                .append_pair("langpair", &format!("en|{lang}"));
            c.get(url)
        }
        Provider::Lingva => {
            if matches!(text, "." | "..") {
                return Err(Error::Invalid(INVALID));
            }
            let mut url = lingva(&p.instance)?;
            url.path_segments_mut()
                .map_err(|_| Error::Invalid(BAD_HOST))?
                .pop_if_empty()
                .extend(["api", "v1", "auto", lang, text]);
            c.get(url)
        }
    };
    request.build().map_err(|_| Error::Invalid(INVALID))
}

fn decode(input: impl Read) -> Result<Value> {
    let mut bytes = Vec::new();
    input
        .take(MAX_RESPONSE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Invalid(OFFLINE))?;
    if bytes.len() > MAX_RESPONSE {
        return Err(Error::Invalid(INVALID));
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Invalid(INVALID))
}

fn send(c: &Client, request: Request) -> Result<Value> {
    let response = c.execute(request).map_err(|e| {
        if e.is_timeout() {
            Error::Invalid("Сервис перевода не ответил вовремя.")
        } else {
            Error::Invalid(OFFLINE)
        }
    })?;
    if response.status().as_u16() == 429 {
        return Err(Error::Invalid(LIMIT));
    }
    if !response.status().is_success() {
        return Err(Error::Invalid(OFFLINE));
    }
    decode(response)
}

#[derive(Default, Clone)]
pub struct Engine {
    active: Arc<Mutex<Option<Arc<str>>>>,
    last: Arc<Mutex<Option<Instant>>>,
}

struct Job {
    owner: Engine,
    id: Arc<str>,
}

impl Engine {
    fn begin(&self, token: &str) -> Result<Job> {
        if token.is_empty() || token.len() > 80 {
            return Err(Error::Invalid(CANCELLED));
        }
        let mut current = self.active.lock().map_err(|_| Error::Invalid(BUSY))?;
        if current.is_some() {
            return Err(Error::Invalid(BUSY));
        }
        let id: Arc<str> = Arc::from(token);
        *current = Some(id.clone());
        Ok(Job {
            owner: self.clone(),
            id,
        })
    }
    fn cancel(&self, token: &str) {
        if let Ok(mut current) = self.active.lock()
            && current.as_deref() == Some(token)
        {
            current.take();
        }
    }
    fn interrupt<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        let mut current = self.active.lock().map_err(|_| Error::Invalid(BUSY))?;
        current.take();
        action()
    }
}
impl Job {
    fn cancelled(&self) -> bool {
        self.commit(|| Ok(())).is_err()
    }
    fn commit<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        let current = self
            .owner
            .active
            .lock()
            .map_err(|_| Error::Invalid(CANCELLED))?;
        if !current.as_ref().is_some_and(|id| Arc::ptr_eq(id, &self.id)) {
            return Err(Error::Invalid(CANCELLED));
        }
        action()
    }
    fn pace(&self) -> Result<()> {
        loop {
            if self.cancelled() {
                return Err(Error::Invalid(CANCELLED));
            }
            {
                let mut last = self.owner.last.lock().map_err(|_| Error::Invalid(BUSY))?;
                if last.is_none_or(|t| t.elapsed() >= Duration::from_millis(350)) {
                    *last = Some(Instant::now());
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(35));
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Ok(mut current) = self.owner.active.lock()
            && current.as_ref().is_some_and(|id| Arc::ptr_eq(id, &self.id))
        {
            current.take();
        }
    }
}

fn approved(root: &Path) -> Result<TranslationPrefs> {
    Settings::load(root)?
        .local_translation(root)
        .ok_or(Error::Invalid(DENIED))
}

#[derive(Clone, Copy)]
enum Subject<'a> {
    Novel(i64, &'a str),
    Character(i64, &'a str, &'a str, bool),
}

fn source(db: &Library, game: Option<Subject<'_>>) -> Result<String> {
    match game {
        Some(Subject::Novel(key, id)) => db.description_for(key, id),
        Some(Subject::Character(key, id, ch, spoilers)) => {
            db.character_description(key, id, ch, spoilers)
        }
        None => Ok(SAMPLE.to_owned()),
    }
}

fn resolve(
    root: &Path,
    job: &Job,
    game: Option<Subject<'_>>,
    auto: bool,
    mut request: impl FnMut(&TranslationPrefs, &str) -> Result<Value>,
) -> Result<Value> {
    let p = approved(root)?;
    if auto && (!p.auto || !matches!(game, Some(Subject::Novel(..)))) {
        return Err(Error::Invalid(DENIED));
    }
    let db = Library::inspect(root)?;
    let input = source(&db, game)?;
    let reply = |text: &str, cached: bool| json!({"text":text,"cached":cached,"service":p.service,"target":p.target});
    if game.is_some()
        && let Some(text) = db.translation(p.service, &p.target, &input)?
    {
        return job.commit(|| Ok(reply(&text, true)));
    }
    drop(db);
    let mut calls = 0;
    let start = Instant::now();
    let mut received = 0;
    let translated = translation::translate(
        p.service,
        &input,
        |piece| {
            calls += 1;
            if calls > 64 || start.elapsed() > Duration::from_secs(90) {
                return Err(Error::Invalid(
                    "Описание слишком длинное для этого сервиса.",
                ));
            }
            let data = request(&p, piece)?;
            received += data.to_string().len();
            if received > 4 * MAX_RESPONSE {
                return Err(Error::Invalid(INVALID));
            }
            Ok(data)
        },
        || job.cancelled(),
    )?;
    job.commit(|| {
        if approved(root)? != p {
            return Err(Error::Invalid(CANCELLED));
        }
        if game.is_some() {
            let mut db = Library::open(root)?;
            if source(&db, game)? != input {
                return Err(Error::Invalid(CANCELLED));
            }
            db.cache_translation(p.service, &p.target, &input, &translated)?;
        }
        Ok(reply(&translated, false))
    })
}

fn status(root: &Path) -> Result<Value> {
    let settings = Settings::load(root)?;
    let mut prefs = settings.translation_prefs();
    prefs.enabled = settings.local_translation(root).is_some();
    let count = Library::inspect(root)?.translation_count()?;
    Ok(json!({"prefs":prefs,"count":count}))
}

#[tauri::command]
pub fn translation_state(state: State<'_, Arc<Preview>>) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    status(&state.root).map_err(describe)
}
#[tauri::command]
pub fn set_translation(
    state: State<'_, Arc<Preview>>,
    mut prefs: TranslationPrefs,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    if prefs.enabled && prefs.service == Provider::Lingva {
        prefs.instance = lingva(&prefs.instance)
            .map_err(describe)?
            .to_string()
            .trim_end_matches('/')
            .to_owned();
    }
    state
        .translator
        .interrupt(|| {
            Settings::load(&state.root)?.save_translation(&state.root, &prefs)?;
            status(&state.root)
        })
        .map_err(describe)
}
#[tauri::command]
pub fn clear_translation_cache(state: State<'_, Arc<Preview>>) -> std::result::Result<(), String> {
    let _guard = state.read()?;
    state
        .translator
        .interrupt(|| Library::open(&state.root)?.clear_translations())
        .map_err(describe)
}
#[tauri::command]
pub fn cancel_translation(state: State<'_, Arc<Preview>>, token: String) {
    state.translator.cancel(&token)
}

#[tauri::command]
pub async fn translate_description(
    state: State<'_, Arc<Preview>>,
    token: String,
    game: Option<i64>,
    vn: Option<String>,
    character: Option<String>,
    spoilers: Option<bool>,
    auto: bool,
) -> std::result::Result<Value, String> {
    let job = state.translator.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let source = match (game, vn.as_deref(), character.as_deref()) {
            (Some(game), Some(vn), None) => Some(Subject::Novel(game, vn)),
            (Some(game), Some(vn), Some(ch)) => {
                Some(Subject::Character(game, vn, ch, spoilers.unwrap_or(false)))
            }
            (None, None, None) => None,
            _ => return Err(INVALID.into()),
        };
        let mut http = None;
        resolve(&owner.root, &job, source, auto, |prefs, piece| {
            if http.is_none() {
                http = Some(client()?)
            }
            let c = http.as_ref().ok_or(Error::Invalid(OFFLINE))?;
            let req = build(c, prefs, piece)?;
            job.pace()?;
            send(c, req)
        })
        .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::Method;
    use std::{io::Write, net::TcpListener};

    fn prefs(service: Provider) -> TranslationPrefs {
        TranslationPrefs {
            enabled: true,
            service,
            target: "ru".into(),
            auto: false,
            instance: "https://example.invalid/proxy/".into(),
        }
    }

    #[test]
    fn endpoints_encode_text_and_disallow_credentials_fragments_and_insecure_hosts() {
        let client = client().unwrap();
        let text = "旅 & / ?#%";
        let google = build(&client, &prefs(Provider::Google), text).unwrap();
        assert_eq!(google.method(), Method::POST);
        assert_eq!(google.url().host_str(), Some("translate.googleapis.com"));
        assert!(!google.url().as_str().contains("%E6"));
        assert_eq!(
            google.body().unwrap().as_bytes().unwrap(),
            b"q=%E6%97%85+%26+%2F+%3F%23%25"
        );
        let memory = build(&client, &prefs(Provider::MyMemory), text).unwrap();
        assert_eq!(memory.method(), Method::GET);
        assert_eq!(memory.url().host_str(), Some("api.mymemory.translated.net"));
        let pairs = memory.url().query_pairs().collect::<Vec<_>>();
        assert_eq!(pairs[0].1, text);
        assert_eq!(pairs[1].1, "en|ru");
        let mut p = prefs(Provider::Lingva);
        let lingva = build(&client, &p, text).unwrap();
        assert_eq!(lingva.url().host_str(), Some("example.invalid"));
        assert!(lingva.url().path().starts_with("/proxy/api/v1/auto/ru/%E6"));
        assert!(lingva.url().path().ends_with("%2F%20%3F%23%25"));
        for invalid in [
            "http://example.org",
            "https://a:b@host.test",
            "https://user@test.invalid",
            "https://example.com/?a=1",
            "https://example.com/#test",
            "file:///test",
            "https://example.org\\bad",
            "https://test\nhost",
        ] {
            p.instance = invalid.into();
            assert!(build(&client, &p, text).is_err(), "{invalid}");
        }
    }

    #[test]
    fn network_errors_never_expose_input_or_follow_redirects() {
        for (code, data, expected) in [
            (429, "limit", LIMIT),
            (301, "", OFFLINE),
            (200, "not-json", INVALID),
        ] {
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/?q=private", socket.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut buf = [0; 1024];
                let _ = stream.read(&mut buf).unwrap();
                write!(stream, "HTTP/1.1 {code} Test\r\nLocation: /bad\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
            });
            let c = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap();
            let error = send(&c, c.get(url).build().unwrap())
                .unwrap_err()
                .to_string();
            assert_eq!(error, expected);
            server.join().unwrap();
        }
        assert!(decode(&vec![b' '; MAX_RESPONSE + 1][..]).is_err());
    }

    #[test]
    fn only_a_current_binding_with_permission_can_use_the_network_then_cache_works_offline() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut db = Library::open(root).unwrap();
        let game = db.add_game("Private", r"Z:\Fake", "test.exe").unwrap();
        let vn=fluo_core::vndb::metadata("v42",&json!({"results":[{"id":"v42","title":"Test","description":"An island [spoiler]secret[/spoiler]"}]}),None).unwrap();
        db.link_vn(game, None, "v42", "keep", Some(vn)).unwrap();
        let engine = Engine::default();
        let job = engine.begin("job").unwrap();
        let source = Some(Subject::Novel(game, "v42"));
        let offline =
            |_: &TranslationPrefs, _: &str| -> Result<Value> { panic!("unexpected HTTP") };
        let mut settings = Settings::load(root).unwrap();
        let mut p = prefs(Provider::Lingva);
        assert!(resolve(root, &job, source, false, offline).is_err());
        settings.save_translation(root, &p).unwrap();
        assert!(
            resolve(
                root,
                &job,
                Some(Subject::Novel(game + 1, "v42")),
                false,
                offline
            )
            .is_err()
        );
        assert!(resolve(root, &job, source, true, offline).is_err());
        p.auto = true;
        settings.save_translation(root, &p).unwrap();
        let result = resolve(root, &job, source, true, |prefs, s| {
            assert_eq!(*prefs, p);
            assert_eq!(s, "An island");
            Ok(json!({"translation":"Остров"}))
        })
        .unwrap();
        assert_eq!(result["text"], "Остров");
        assert_eq!(result["cached"], false);
        assert_eq!(
            resolve(root, &job, source, false, offline).unwrap()["cached"],
            true
        );
        assert_eq!(db.translation_count().unwrap(), 1);
        db.clear_translations().unwrap();
        assert!(
            resolve(root, &job, source, false, |_, _| {
                engine.cancel("job");
                Ok(json!({"translation":"Не сохранять"}))
            })
            .is_err()
        );
        assert_eq!(db.translation_count().unwrap(), 0);
        let next = engine.begin("next").unwrap();
        drop(job);
        assert!(!next.cancelled());
        assert!(
            resolve(root, &next, source, false, |_, _| {
                db.unlink_vn(game, "v42").unwrap();
                Ok(json!({"translation":"Устаревший текст"}))
            })
            .is_err()
        );
        assert_eq!(db.translation_count().unwrap(), 0);
    }
    #[test]
    fn translation_of_a_character_is_manual_and_separates_spoiler_variants() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut settings = Settings::load(root).unwrap();
        let mut p = prefs(Provider::Lingva);
        p.auto = true;
        settings.save_translation(root, &p).unwrap();
        let mut db = Library::open(root).unwrap();
        let key = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let meta = fluo_core::vndb::metadata(
            "v4",
            &json!({"results":[{"id":"v4","title":"Novel"}]}),
            None,
        )
        .unwrap();
        db.link_vn(key, None, "v4", "keep", Some(meta)).unwrap();
        db.save_characters(
            key,
            "v4",
            &[json!({"Id":"c7","Name":"Ann","Description":"Hello [spoiler]world[/spoiler]"})],
        )
        .unwrap();
        let engine = Engine::default();
        let j = engine.begin("translation").unwrap();
        let item = |reveal| Some(Subject::Character(key, "v4", "c7", reveal));
        assert!(resolve(root, &j, item(false), true, |_, _| panic!()).is_err());
        let safe = resolve(root, &j, item(false), false, |_, s| {
            assert_eq!(s, "Hello");
            Ok(json!({"translation":"Привет"}))
        })
        .unwrap();
        assert_eq!(safe["text"], "Привет");
        let full = resolve(root, &j, item(true), false, |_, s| {
            assert_eq!(s, "Hello world");
            Ok(json!({"translation":"Привет, мир"}))
        })
        .unwrap();
        assert_eq!(full["text"], "Привет, мир");
        assert_eq!(
            resolve(root, &j, item(false), false, |_, _| panic!()).unwrap()["cached"],
            true
        );
        assert_eq!(db.translation_count().unwrap(), 2);
    }
}
