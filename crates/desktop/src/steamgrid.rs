//! Explicit SteamGridDB lookups. A search owns a single native selection.
//! Raw download addresses, the encrypted blob and API key stay native.
use crate::{Preview, describe, vndb::vault};
use fluo_core::{ArtKind, ArtState, Error, Library, Result, steamgrid as grid};
use reqwest::{
    Url,
    blocking::{Client, Request},
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};
use serde_json::Value;
use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::State;
use zeroize::Zeroizing;

const FAILED: &str = "SteamGridDB недоступна";
const INVALID: &str = "Проверьте ключ SteamGridDB в настройках VNDB.";
const OLD: &str = "Результаты устарели. Повторите поиск.";
const API: &str = "https://www.steamgriddb.com/api/v2/";

fn valid(key: &str) -> Result<&str> {
    let s = key.trim();
    if s.is_empty()
        || s.len() > 256
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.~+/=".contains(&c))
    {
        return Err(Error::Invalid(INVALID));
    }
    Ok(s)
}
fn key(root: &Path) -> Result<Zeroizing<String>> {
    let bytes = vault::unprotect(&grid::load(root)?).map_err(|_| Error::Invalid(INVALID))?;
    let token = std::str::from_utf8(&bytes).map_err(|_| Error::Invalid(INVALID))?;
    Ok(Zeroizing::new(valid(token)?.to_owned()))
}
fn set_key(root: &Path, input: Option<&str>) -> Result<()> {
    let encrypted = input
        .map(|s| vault::protect(valid(s)?.as_bytes()).map_err(|_| Error::Invalid(INVALID)))
        .transpose()?;
    grid::store(root, encrypted.as_deref())
}
enum Route<'a> {
    Search(&'a str),
    Steam(u32),
    Art(u32, ArtKind),
}
fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(20))
        .user_agent("Fluo/1.7.1")
        .build()
        .map_err(|_| Error::Invalid(FAILED))
}
fn api_request(client: &Client, root: &Path, route: Route<'_>) -> Result<Request> {
    let mut url = Url::parse(API).map_err(|_| Error::Invalid(FAILED))?;
    let mut path = url
        .path_segments_mut()
        .map_err(|_| Error::Invalid(FAILED))?;
    path.pop_if_empty();
    match route {
        Route::Search(term) => {
            let s = term.trim();
            if matches!(s, "" | "." | "..")
                || s.chars().count() > 180
                || s.chars().any(char::is_control)
            {
                return Err(Error::Invalid("Введите название игры"));
            }
            path.extend(["search", "autocomplete", s]);
        }
        Route::Steam(id) => {
            path.extend(["games", "steam", &id.to_string()]);
        }
        Route::Art(id, kind) => {
            let group = if kind == ArtKind::Cover {
                "grids"
            } else {
                "heroes"
            };
            path.extend([group, "game", &id.to_string()]);
        }
    }
    drop(path);
    if let Route::Art(_, kind) = route {
        url.set_query(Some(match kind {
            ArtKind::Cover => {
                "dimensions=600x900,342x482,660x930&types=static&nsfw=false&humor=false"
            }
            ArtKind::Banner => "types=static&nsfw=false&humor=false",
        }));
    }
    let secret = key(root)?;
    let value = Zeroizing::new(format!("Bearer {}", secret.as_str()));
    let mut header = HeaderValue::from_str(&value).map_err(|_| Error::Invalid(INVALID))?;
    header.set_sensitive(true);
    client
        .get(url)
        .header(AUTHORIZATION, header)
        .build()
        .map_err(|_| Error::Invalid(FAILED))
}
fn media_request(client: &Client, image: &grid::Image) -> Result<Request> {
    client
        .get(image.url())
        .build()
        .map_err(|_| Error::Invalid(FAILED))
}
fn bytes(response: reqwest::blocking::Response, max: u64) -> Result<Vec<u8>> {
    if !response.status().is_success() || response.content_length().is_some_and(|len| len > max) {
        return Err(Error::Invalid(FAILED));
    }
    let mut buffer = Vec::new();
    response
        .take(max + 1)
        .read_to_end(&mut buffer)
        .map_err(|_| Error::Invalid(FAILED))?;
    if buffer.len() as u64 > max {
        return Err(Error::Invalid(FAILED));
    }
    Ok(buffer)
}
fn fetch(root: &Path, route: Route<'_>) -> Result<Value> {
    let http = client()?;
    let response = http
        .execute(api_request(&http, root, route)?)
        .map_err(|_| Error::Invalid(FAILED))?;
    match response.status().as_u16() {
        401 | 403 => Err(Error::Invalid(INVALID)),
        404 => Ok(serde_json::json!({"success":true,"data":[]})),
        429 => Err(Error::Invalid("SteamGridDB просит повторить запрос позже.")),
        _ => serde_json::from_slice(&bytes(response, 4 * 1024 * 1024)?)
            .map_err(|_| Error::Invalid(FAILED)),
    }
}

struct Selection {
    active: Arc<str>,
    game: i64,
    kind: ArtKind,
    expected: ArtState,
    games: Vec<grid::Match>,
    images: Vec<grid::Image>,
    pending: Option<Vec<u8>>,
}
#[derive(Default)]
pub struct Session(Mutex<Option<Selection>>);
impl Session {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<Selection>>> {
        self.0.lock().map_err(|_| Error::Invalid(OLD))
    }
    pub fn reset(&self) -> Result<()> {
        self.lock()?.take();
        Ok(())
    }
    fn close(&self, id: &str) -> Result<()> {
        self.lock()?.take_if(|s| s.active.as_ref() == id);
        Ok(())
    }
    fn start(&self, id: &str, game: i64, kind: ArtKind, expected: ArtState) -> Result<Arc<str>> {
        if id.is_empty() || id.len() > 80 {
            return Err(Error::Invalid(OLD));
        }
        let active: Arc<str> = id.into();
        *self.lock()? = Some(Selection {
            active: active.clone(),
            game,
            kind,
            expected,
            games: Vec::new(),
            images: Vec::new(),
            pending: None,
        });
        Ok(active)
    }
    fn commit<T>(
        &self,
        id: &Arc<str>,
        update: impl FnOnce(&mut Selection) -> Result<T>,
    ) -> Result<T> {
        let mut slot = self.lock()?;
        update(
            slot.as_mut()
                .filter(|s| Arc::ptr_eq(&s.active, id))
                .ok_or(Error::Invalid(OLD))?,
        )
    }
    // Rotate the internal identity on every click, including a retry on the same row.
    fn begin<T>(
        &self,
        id: &str,
        select: impl FnOnce(&mut Selection) -> Result<T>,
    ) -> Result<(Arc<str>, T)> {
        let mut slot = self.lock()?;
        let s = slot
            .as_mut()
            .filter(|s| s.active.as_ref() == id)
            .ok_or(Error::Invalid(OLD))?;
        let result = select(s)?;
        s.active = id.into();
        s.pending = None;
        Ok((s.active.clone(), result))
    }
    fn art_route(&self, id: &str, index: usize) -> Result<(Arc<str>, Route<'static>)> {
        self.begin(id, |s| {
            let item = s.games.get(index).ok_or(Error::Invalid(OLD))?;
            s.images.clear();
            Ok(Route::Art(item.id, s.kind))
        })
    }
    fn image(&self, id: &str, index: usize) -> Result<(Arc<str>, grid::Image)> {
        self.begin(id, |s| {
            s.images.get(index).cloned().ok_or(Error::Invalid(OLD))
        })
    }
    fn stage(&self, id: &Arc<str>, original: Vec<u8>) -> Result<Vec<u8>> {
        let png = fluo_core::art_thumbnail(&original)?;
        self.commit(id, |s| {
            s.pending = Some(original);
            Ok(png)
        })
    }
    fn save(&self, root: &Path, id: &str) -> Result<()> {
        let s = self
            .lock()?
            .take_if(|s| s.active.as_ref() == id && s.pending.is_some())
            .ok_or(Error::Invalid(OLD))?;
        Library::open(root)?.import_art_bytes(
            root,
            s.game,
            s.kind,
            s.pending.as_deref().ok_or(Error::Invalid(OLD))?,
            &s.expected,
        )
    }
}

async fn work<T: Send + 'static>(
    owner: Arc<Preview>,
    run: impl FnOnce(&Preview) -> Result<T> + Send + 'static,
) -> std::result::Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        run(&owner).map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn grid_key_status(state: State<'_, Arc<Preview>>) -> std::result::Result<bool, String> {
    let _guard = state.read()?;
    Ok(grid::load(&state.root).is_ok())
}

#[tauri::command]
pub fn grid_key_save(
    state: State<'_, Arc<Preview>>,
    value: String,
) -> std::result::Result<(), String> {
    let secret = Zeroizing::new(value);
    let _guard = state.exclusive()?;
    state.steamgrid.reset().map_err(describe)?;
    set_key(&state.root, Some(&secret)).map_err(describe)
}

#[tauri::command]
pub fn grid_key_remove(state: State<'_, Arc<Preview>>) -> std::result::Result<(), String> {
    let _guard = state.exclusive()?;
    state.steamgrid.reset().map_err(describe)?;
    set_key(&state.root, None).map_err(describe)
}

#[tauri::command]
pub async fn grid_search(
    state: State<'_, Arc<Preview>>,
    game: i64,
    kind: ArtKind,
    expected: ArtState,
    ticket: String,
    term: Option<String>,
) -> std::result::Result<Vec<grid::Match>, String> {
    let id = state
        .steamgrid
        .start(&ticket, game, kind, expected.clone())
        .map_err(describe)?;
    work(state.inner().clone(), move |owner| {
        let db = Library::inspect(&owner.root)?;
        if db.art_state(game, kind)? != expected {
            return Err(Error::Invalid(OLD));
        }
        let route = match term.as_deref() {
            Some(term) => Route::Search(term),
            None => Route::Steam(db.steam_app(game)?),
        };
        owner.steamgrid.commit(&id, |_| Ok(()))?;
        let results = grid::games(&fetch(&owner.root, route)?)?;
        owner.steamgrid.commit(&id, |s| {
            s.games = results.clone();
            Ok(results)
        })
    })
    .await
}

#[tauri::command]
pub async fn grid_images(
    state: State<'_, Arc<Preview>>,
    ticket: String,
    index: usize,
) -> std::result::Result<Vec<grid::Image>, String> {
    let (id, route) = state
        .steamgrid
        .art_route(&ticket, index)
        .map_err(describe)?;
    work(state.inner().clone(), move |owner| {
        let kind = owner.steamgrid.commit(&id, |s| Ok(s.kind))?;
        let rows = grid::images(&fetch(&owner.root, route)?, kind)?;
        owner.steamgrid.commit(&id, |s| {
            s.images = rows.clone();
            Ok(rows)
        })
    })
    .await
}

#[tauri::command]
pub async fn grid_preview(
    state: State<'_, Arc<Preview>>,
    ticket: String,
    index: usize,
) -> std::result::Result<tauri::ipc::Response, String> {
    let (id, image) = state.steamgrid.image(&ticket, index).map_err(describe)?;
    work(state.inner().clone(), move |owner| {
        owner.steamgrid.commit(&id, |_| Ok(()))?;
        let http = client()?;
        let response = http
            .execute(media_request(&http, &image)?)
            .map_err(|_| Error::Invalid(FAILED))?;
        let file = bytes(response, 16 * 1024 * 1024)?;
        owner
            .steamgrid
            .stage(&id, file)
            .map(tauri::ipc::Response::new)
    })
    .await
}

#[tauri::command]
pub async fn grid_save(
    state: State<'_, Arc<Preview>>,
    ticket: String,
) -> std::result::Result<(), String> {
    work(state.inner().clone(), move |owner| {
        owner.steamgrid.save(&owner.root, &ticket)
    })
    .await
}

#[tauri::command]
pub fn grid_close(
    state: State<'_, Arc<Preview>>,
    ticket: String,
) -> std::result::Result<(), String> {
    state.steamgrid.close(&ticket).map_err(describe)
}

#[cfg(test)]
mod tests;
