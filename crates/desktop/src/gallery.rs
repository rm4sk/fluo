use crate::{Preview, describe};
use fluo_core::{ArtState, Library, Screenshot};
use std::sync::Arc;
use tauri::State;

async fn task<T: Send + 'static>(
    owner: Arc<Preview>,
    f: impl FnOnce(&Preview) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        f(&owner)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn screenshots(
    state: State<'_, Arc<Preview>>,
    game: i64,
) -> Result<Vec<Screenshot>, String> {
    task(Arc::clone(state.inner()), move |app| {
        Library::inspect(&app.root)
            .and_then(|db| db.screenshots(game))
            .map_err(describe)
    })
    .await
}

#[tauri::command]
pub async fn screenshot_image(
    state: State<'_, Arc<Preview>>,
    game: i64,
    shot: i64,
    thumbnail: bool,
) -> Result<tauri::ipc::Response, String> {
    task(Arc::clone(state.inner()), move |app| {
        Library::inspect(&app.root)
            .and_then(|db| db.screenshot_bytes(&app.root, game, shot, thumbnail))
            .map(tauri::ipc::Response::new)
            .map_err(describe)
    })
    .await
}

#[tauri::command]
pub async fn screenshot_png(
    state: State<'_, Arc<Preview>>,
    game: i64,
    shot: i64,
) -> Result<tauri::ipc::Response, String> {
    task(Arc::clone(state.inner()), move |app| {
        Library::inspect(&app.root)
            .and_then(|db| db.screenshot_png(&app.root, game, shot))
            .map(tauri::ipc::Response::new)
            .map_err(describe)
    })
    .await
}

#[tauri::command]
pub async fn open_screenshot_folder(
    state: State<'_, Arc<Preview>>,
    game: i64,
) -> Result<(), String> {
    task(Arc::clone(state.inner()), move |app| {
        let folder = Library::inspect(&app.root)
            .and_then(|db| db.screenshot_folder(&app.root, game))
            .map_err(describe)?;
        crate::windows::explore_folder(&folder)
    })
    .await
}

#[tauri::command]
pub async fn reveal_screenshot(
    state: State<'_, Arc<Preview>>,
    game: i64,
    shot: i64,
) -> Result<(), String> {
    task(Arc::clone(state.inner()), move |app| {
        let path = Library::inspect(&app.root)
            .and_then(|db| db.screenshot_for_explorer(&app.root, game, shot))
            .map_err(describe)?;
        crate::windows::reveal_image(&path)
    })
    .await
}

#[tauri::command]
pub async fn import_screenshots(
    state: State<'_, Arc<Preview>>,
    game: i64,
) -> Result<Option<serde_json::Value>, String> {
    let Some(files) = rfd::AsyncFileDialog::new()
        .set_title("Импорт скриншотов")
        .add_filter("Изображения", &["png", "jpg", "jpeg", "webp"])
        .pick_files()
        .await
    else {
        return Ok(None);
    };
    task(Arc::clone(state.inner()), move |app| {
        let mut db = Library::open(&app.root).map_err(describe)?;
        let mut imported = 0;
        let mut issue = None;
        for file in &files {
            match db.import_screenshot(&app.root, game, file.path()) {
                Ok(_) => imported += 1,
                Err(err) => issue = Some(describe(err)),
            }
        }
        Ok(Some(
            serde_json::json!({"added":imported,"skipped":files.len()-imported,"issue":issue}),
        ))
    })
    .await
}

#[tauri::command]
pub async fn screenshot_banner(
    state: State<'_, Arc<Preview>>,
    game: i64,
    shot: i64,
    expected: Option<ArtState>,
) -> Result<(), String> {
    task(Arc::clone(state.inner()), move |app| {
        Library::open(&app.root)
            .and_then(|mut db| match expected {
                Some(expected) => db.screenshot_banner_if_current(&app.root, game, shot, &expected),
                None => db.screenshot_as_banner(&app.root, game, shot),
            })
            .map_err(describe)
    })
    .await
}

#[tauri::command]
pub async fn remove_screenshot(
    state: State<'_, Arc<Preview>>,
    game: i64,
    shot: i64,
) -> Result<(), String> {
    task(Arc::clone(state.inner()), move |app| {
        Library::open(&app.root)
            .and_then(|mut db| db.remove_screenshot(game, shot))
            .map_err(describe)
    })
    .await
}
