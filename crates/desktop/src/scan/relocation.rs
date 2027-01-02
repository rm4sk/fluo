use super::{Pending, Ticket, options_view};
use crate::{Preview, describe};
use fluo_core::{Library, Settings, scanner::Relocation};
use serde_json::Value;
use std::sync::{Arc, atomic::Ordering};
use tauri::State;

const LOST: &str = "Пути изменились. Проверьте перенос заново.";

impl Pending<Relocation> {
    pub(super) fn preview(
        &self,
        owner: &Preview,
        ticket: &Arc<Ticket>,
        source: &str,
        destination: &str,
        include_roots: bool,
    ) -> Result<Option<Value>, String> {
        if ticket.cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let _guard = owner.read()?;
        let result = Library::inspect(&owner.root)
            .and_then(|db| db.preview_relocation(&owner.root, source, destination, include_roots));
        let mut active = self.lock()?;
        let Some(job) = active.as_mut().filter(|j| Arc::ptr_eq(&j.ticket, ticket)) else {
            return Ok(None);
        };
        let plan = result.map_err(describe)?;
        let view = serde_json::to_value(&plan).map_err(describe)?;
        job.plan = Some(plan);
        Ok(Some(view))
    }

    pub(super) fn confirm(
        &self,
        owner: &Preview,
        id: &str,
        allow_missing: bool,
    ) -> Result<Value, String> {
        let _guard = owner.exclusive()?;
        let plan = self
            .lock()?
            .take_if(|job| job.ticket.id == id)
            .and_then(|job| job.plan)
            .ok_or(LOST)?;
        let before = Settings::load(&owner.root).map_err(describe)?;
        let scheduled = before.active_schedule(&owner.root) != (false, 0);
        Library::open(&owner.root)
            .and_then(|mut db| db.apply_relocation(&owner.root, &plan, allow_missing))
            .map_err(describe)?;
        owner.scan.invalidate()?;
        let settings = Settings::load(&owner.root).map_err(describe)?;
        if scheduled && before.scan_options().roots != settings.scan_options().roots {
            // The mapping already committed. A failed approval leaves scheduling off.
            let _ = settings.approve_schedule(&owner.root);
        }
        Ok(options_view(owner, &settings))
    }
}

#[tauri::command]
pub async fn preview_paths(
    state: State<'_, Arc<Preview>>,
    id: String,
    source: String,
    destination: String,
    include_roots: bool,
) -> Result<Option<Value>, String> {
    let owner = state.inner().clone();
    let ticket = owner.scan.relocation.start(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        owner
            .scan
            .relocation
            .preview(&owner, &ticket, &source, &destination, include_roots)
    })
    .await
    .map_err(describe)?
}
#[tauri::command]
pub fn cancel_paths(state: State<'_, Arc<Preview>>, id: String) -> Result<(), String> {
    state.scan.relocation.stop(&id)
}
#[tauri::command]
pub async fn confirm_paths(
    state: State<'_, Arc<Preview>>,
    id: String,
    allow_missing: bool,
) -> Result<Value, String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        owner.scan.relocation.confirm(&owner, &id, allow_missing)
    })
    .await
    .map_err(describe)?
}
