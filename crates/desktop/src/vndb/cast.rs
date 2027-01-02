use super::{api, client};
use crate::{Preview, describe};
use fluo_core::{Library, Settings};
use serde_json::Value;
use std::sync::Arc;
use tauri::State;

fn view(owner: &Preview, game: i64, vn: &str, spoilers: bool) -> fluo_core::Result<Value> {
    let options = Settings::load(&owner.root)?.library_options();
    Library::inspect(&owner.root)?.character_view(game, vn, spoilers, options.show_ero_tags)
}

#[tauri::command]
pub async fn open_vn_entry(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    entry: String,
    spoilers: bool,
) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let db = Library::inspect(&owner.root).map_err(describe)?;
        let link = if entry.starts_with('r') {
            db.edition_link(game, &vn, &entry)
        } else {
            let options = Settings::load(&owner.root)
                .map_err(describe)?
                .library_options();
            db.cast_link(game, &vn, &entry, spoilers, options.show_ero_tags)
        }
        .map_err(describe)?;
        crate::windows::browse_vndb(&link)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn vn_cast(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    spoilers: bool,
    token: Option<String>,
) -> Result<Value, String> {
    let owner = state.inner().clone();
    let task = token
        .as_deref()
        .map(|t| owner.requests.begin(t))
        .transpose()
        .map_err(describe)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        if let Some(task) = task {
            // Check the binding before contacting VNDB, then recheck it in the write transaction.
            view(&owner, game, &vn, false).map_err(describe)?;
            let http = client().map_err(describe)?;
            let entries = api::characters::fetch(
                &vn,
                |route, body| task.post(&http, route, body),
                || task.cancelled(),
            )
            .map_err(describe)?;
            task.commit(|| Library::open(&owner.root)?.save_characters(game, &vn, &entries))
                .map_err(describe)?;
        }
        view(&owner, game, &vn, spoilers).map_err(describe)
    })
    .await
    .map_err(describe)?
}
