//! Stable release notifications. No package download or installation.
use crate::{Preview, describe};
use fluo_core::Settings;
use fluo_core::updates::{self, Announcement};
use reqwest::{
    blocking::{Client, RequestBuilder},
    redirect::Policy,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::{io::Read, time::Duration};
use tauri::State;
use time::OffsetDateTime;

const BASE: &str = concat!(
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR"),
    ".",
    env!("CARGO_PKG_VERSION_PATCH")
);
const LIMIT: u64 = updates::MAX_METADATA_BYTES as u64;
const LIMITED: &str = "GitHub временно ограничил количество запросов. Попробуйте позже.";
const INVALID: &str = "Не удалось прочитать сведения о выпуске Fluo.";
const UNAVAILABLE: &str = "Нет связи с GitHub. Проверьте подключение к интернету.";
const TIMEOUT: &str = "GitHub не ответил вовремя. Попробуйте ещё раз.";

fn request() -> Result<RequestBuilder, &'static str> {
    let client = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent(concat!("Fluo/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| UNAVAILABLE)?;
    Ok(client
        .get("https://api.github.com/repos/rm4sk/fluo/releases/latest")
        .header("Accept", "application/vnd.github+json"))
}

fn parse(
    status: u16,
    length: Option<u64>,
    reader: impl Read,
) -> Result<Option<Announcement>, &'static str> {
    match status {
        404 => return Ok(None),
        403 | 429 => return Err(LIMITED),
        200 => {}
        _ => return Err(UNAVAILABLE),
    }
    if length.is_some_and(|size| size > LIMIT) {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    reader
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    updates::announcement(&bytes, BASE)
        .map(Some)
        .map_err(|_| INVALID)
}

#[derive(Default)]
pub struct Checks {
    inflight: Mutex<()>,
    generation: AtomicU64,
}

impl Checks {
    pub fn reset(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

fn fetch() -> Result<Option<Announcement>, &'static str> {
    let response = request()?
        .send()
        .map_err(|e| if e.is_timeout() { TIMEOUT } else { UNAVAILABLE })?;
    parse(
        response.status().as_u16(),
        response.content_length(),
        response,
    )
}

fn check(
    owner: &Preview,
    startup: bool,
    fetch: impl FnOnce() -> Result<Option<Announcement>, &'static str>,
) -> Result<Option<Announcement>, String> {
    let checks = &owner.releases;
    let _active = checks
        .inflight
        .try_lock()
        .map_err(|_| "Проверка уже выполняется.")?;
    let generation = {
        let _guard = owner.read()?;
        if startup
            && !Settings::load(&owner.root)
                .map_err(describe)?
                .release_preferences(&owner.root)
                .due(OffsetDateTime::now_utc())
        {
            return Ok(None);
        }
        checks.generation.load(Ordering::SeqCst)
    };
    // Never hold the profile lock over the network. A backup may replace
    // the whole directory while the response is in flight.
    let result = fetch()?;
    let _guard = owner.read()?;
    if checks.generation.load(Ordering::SeqCst) != generation {
        return Ok(None);
    }
    let mut settings = Settings::load(&owner.root).map_err(describe)?;
    let prefs = settings.release_preferences(&owner.root);
    if startup && !prefs.enabled {
        return Ok(None);
    }
    settings
        .mark_release_check(&owner.root, OffsetDateTime::now_utc())
        .map_err(describe)?;
    Ok(result.filter(|r| !startup || (r.newer && prefs.skipped.as_ref() != Some(&r.version))))
}

#[tauri::command]
pub async fn check_official_release(
    state: State<'_, Arc<Preview>>,
    startup: Option<bool>,
) -> Result<Option<Announcement>, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || check(&owner, startup.unwrap_or(false), fetch))
        .await
        .map_err(describe)?
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    Startup(bool),
    Skip(Option<String>),
}

#[tauri::command]
pub async fn release_preferences(
    state: State<'_, Arc<Preview>>,
    change: Option<Change>,
) -> Result<updates::ReleasePreferences, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let root = &owner.root;
        let mut settings = Settings::load(root).map_err(describe)?;
        match change {
            Some(Change::Startup(enabled)) => settings
                .set_release_checks(root, enabled)
                .map_err(describe)?,
            Some(Change::Skip(version)) => settings
                .skip_release(root, version.as_deref())
                .map_err(describe)?,
            None => (),
        }
        Ok(settings.release_preferences(root))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn open_releases() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(crate::windows::open_releases)
        .await
        .map_err(crate::describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn distinguishes_no_release_rate_limit_and_bad_responses() {
        assert!(parse(404, None, io::empty()).unwrap().is_none());
        for status in [403, 429] {
            assert_eq!(parse(status, None, io::empty()).unwrap_err(), LIMITED);
        }
        for status in [204, 301, 401, 500] {
            assert_eq!(parse(status, None, io::empty()).unwrap_err(), UNAVAILABLE);
        }
        assert_eq!(parse(200, None, io::empty()).unwrap_err(), INVALID);
    }

    #[test]
    fn compares_a_preview_to_its_stable_base_and_bounds_streaming_metadata() {
        let doc = format!(r#"{{"tag_name":"v{BASE}","draft":false,"prerelease":false}}"#);
        assert!(!parse(200, None, doc.as_bytes()).unwrap().unwrap().newer);
        assert_eq!(
            parse(200, Some(LIMIT + 1), doc.as_bytes()).unwrap_err(),
            INVALID
        );
        let mut data = doc.into_bytes();
        data.resize(LIMIT as usize + 1, b' ');
        assert_eq!(parse(200, None, &data[..]).unwrap_err(), INVALID);
    }

    #[test]
    fn request_uses_the_project_only_without_credentials_or_device_identifiers() {
        let req = request().unwrap().build().unwrap();
        assert_eq!(
            req.url().as_str(),
            "https://api.github.com/repos/rm4sk/fluo/releases/latest"
        );
        assert_eq!(req.method(), reqwest::Method::GET);
        assert!(req.body().is_none());
        for name in ["authorization", "cookie", "referer"] {
            assert!(!req.headers().contains_key(name));
        }
    }

    fn newer() -> Result<Option<Announcement>, &'static str> {
        parse(
            200,
            None,
            br#"{"draft":false,"prerelease":false,"tag_name":"v9.0.0"}"#.as_slice(),
        )
    }

    #[test]
    fn startup_needs_permission_and_ignores_skipped_releases_but_manual_checks_do_not() {
        let d = tempfile::tempdir().unwrap();
        let app = Preview::open(d.path().join("PreviewData")).unwrap();
        assert!(
            check(&app, true, || panic!("unexpected network"))
                .unwrap()
                .is_none()
        );
        let mut s = Settings::load(&app.root).unwrap();
        s.set_release_checks(&app.root, true).unwrap();
        s.skip_release(&app.root, Some("9.0.0")).unwrap();
        assert!(check(&app, true, newer).unwrap().is_none());
        assert!(check(&app, true, || panic!("too early")).unwrap().is_none());
        assert_eq!(check(&app, false, newer).unwrap().unwrap().version, "9.0.0");
    }

    #[test]
    fn ignores_errors_and_stale_results_without_blocking_a_profile_change() {
        let d = tempfile::tempdir().unwrap();
        let app = Preview::open(d.path().join("PreviewData")).unwrap();
        let mut s = Settings::load(&app.root).unwrap();
        s.set_release_checks(&app.root, true).unwrap();
        assert!(check(&app, true, || Err(UNAVAILABLE)).is_err());
        assert!(
            check(&app, true, || {
                let _guard = app.exclusive().unwrap();
                app.releases.reset();
                newer()
            })
            .unwrap()
            .is_none()
        );
        assert!(
            check(&app, true, || {
                s.set_release_checks(&app.root, false).unwrap();
                newer()
            })
            .unwrap()
            .is_none()
        );
        assert!(
            Settings::load(&app.root)
                .unwrap()
                .release_preferences(&app.root)
                .last_check
                .is_none()
        );
        s.set_release_checks(&app.root, true).unwrap();
        assert!(check(&app, true, newer).unwrap().unwrap().newer);
    }

    #[test]
    fn no_published_releases_is_a_successful_check() {
        let d = tempfile::tempdir().unwrap();
        let app = Preview::open(d.path().join("PreviewData")).unwrap();
        assert!(check(&app, false, || Ok(None)).unwrap().is_none());
        let prefs = Settings::load(&app.root)
            .unwrap()
            .release_preferences(&app.root);
        assert!(prefs.last_check.is_some());
        assert!(!prefs.enabled);
    }
}
