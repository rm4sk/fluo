use super::{FolderPlan, Pending, Ticket};
use crate::{Preview, describe, language::Language};
use fluo_core::{Library, Settings};
use serde_json::Value;
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};
use tauri::State;

const LOST: &str = "Выбор папки устарел. Выберите папку заново.";

impl Pending<FolderPlan> {
    pub(super) fn inspect(
        &self,
        owner: &Preview,
        ticket: &Arc<Ticket>,
        game: Option<i64>,
        path: &Path,
    ) -> Result<Option<Value>, String> {
        let cancelled = || ticket.cancelled.load(Ordering::Relaxed);
        if cancelled() {
            return Ok(None);
        }
        let _guard = owner.read()?;
        let depth = Settings::load(&owner.root)
            .map_err(describe)?
            .scan_options()
            .depth;
        let result = Library::inspect(&owner.root)
            .and_then(|db| db.preview_folder(game, path, depth, cancelled));
        let mut active = self.lock()?;
        let Some(job) = active.as_mut().filter(|j| Arc::ptr_eq(&j.ticket, ticket)) else {
            return Ok(None);
        };
        let plan = result.map_err(describe)?;
        let view = serde_json::to_value(&plan).map_err(describe)?;
        job.plan = Some(plan);
        Ok(Some(view))
    }

    pub(super) fn apply(
        &self,
        owner: &Preview,
        id: &str,
        exe: Option<usize>,
    ) -> Result<i64, String> {
        let _guard = owner.exclusive()?;
        let mut pending = self.lock()?;
        let plan = pending
            .as_ref()
            .filter(|j| j.ticket.id == id)
            .and_then(|j| j.plan.as_ref())
            .ok_or(LOST)?;
        // A failed choice must leave a pending library scan intact.
        let mut search = owner.scan.search.lock()?;
        let game = Library::open(&owner.root)
            .and_then(|mut db| db.apply_folder(plan, exe))
            .map_err(describe)?;
        pending.take();
        if let Some(job) = search.take() {
            job.ticket.cancelled.store(true, Ordering::Relaxed);
        }
        Ok(game)
    }
}

#[tauri::command]
pub async fn pick_game_folder(
    state: State<'_, Arc<Preview>>,
    id: String,
    game: Option<i64>,
) -> Result<Option<Value>, String> {
    let owner = Arc::clone(state.inner());
    let (ticket, lang) = {
        let _guard = owner.read()?;
        let settings = Settings::load(&owner.root).map_err(describe)?;
        (
            owner.scan.folder.start(&id)?,
            Language::from_code(&settings.appearance().language),
        )
    };
    let title = if game.is_some() {
        "Укажите новую папку игры"
    } else {
        "Выберите папку игры"
    };
    let Some(pick) = rfd::AsyncFileDialog::new()
        .set_title(lang.tr(title))
        .pick_folder()
        .await
    else {
        owner.scan.folder.stop(&id)?;
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        owner
            .scan
            .folder
            .inspect(&owner, &ticket, game, pick.path())
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn cancel_game_folder(state: State<'_, Arc<Preview>>, id: String) -> Result<(), String> {
    state.scan.folder.stop(&id)
}

#[tauri::command]
pub async fn apply_game_folder(
    state: State<'_, Arc<Preview>>,
    id: String,
    exe: Option<usize>,
) -> Result<i64, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || owner.scan.folder.apply(&owner, &id, exe))
        .await
        .map_err(describe)?
}
