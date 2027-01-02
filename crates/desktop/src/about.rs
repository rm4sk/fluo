use crate::{Preview, describe};
use fluo_core::locations::Location;
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn preview_info(state: State<'_, Arc<Preview>>) -> Result<Value, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let folders = [Location::Data, Location::App, Location::Backup, Location::Automatic,
                     Location::Covers, Location::Banners, Location::Screenshots]
            .map(|kind| (kind, kind.display_path_in(&owner.root,&owner.layout).ok()
                .map(|path| path.to_string_lossy().into_owned())));
        let folders = std::collections::HashMap::from(folders);
        Ok(json!({"version":env!("CARGO_PKG_VERSION"),"arch":std::env::consts::ARCH,"folders":folders}))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn open_preview_folder(
    state: State<'_, Arc<Preview>>,
    kind: Location,
) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let folder = kind
            .prepare_in(&owner.root, &owner.layout)
            .map_err(|_| "Папка недоступна".to_owned())?;
        crate::windows::explore_folder(&folder)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn open_project() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(crate::windows::open_project)
        .await
        .map_err(describe)?
}
