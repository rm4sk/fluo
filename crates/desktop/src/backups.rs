//! Automatic archives use the same exclusive guard as manual creation and restoration.
use crate::{Preview, describe};
use fluo_core::backup::schedule::{self, Plan};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::State;
use time::OffsetDateTime;

fn check(app: &Preview) -> Result<Value, String> {
    let now = OffsetDateTime::now_utc();
    let pending = json!({"enabled":true,"deferred":true});
    {
        let Ok(_guard) = app.read() else {
            return Ok(pending);
        };
        let info = schedule::state_in(&app.root, &app.layout).map_err(describe)?;
        if !info.due(now) {
            return Ok(json!({"enabled":info.plan.enabled,"last":info.last}));
        }
    }
    let Ok(_guard) = app.exclusive() else {
        return Ok(pending);
    };
    // Checking again inside the lock prevents double runs when a profile is replaced.
    let created = schedule::run_if_due_in(&app.root, &app.layout, now).map_err(describe)?;
    let info = schedule::state_in(&app.root, &app.layout).map_err(describe)?;
    Ok(json!({"enabled":info.plan.enabled,"last":info.last,"created":created}))
}

#[tauri::command]
pub async fn check_scheduled_backup(state: State<'_, Arc<Preview>>) -> Result<Value, String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || check(&owner))
        .await
        .map_err(describe)?
}
#[tauri::command]
pub fn backup_preferences(state: State<'_, Arc<Preview>>) -> Result<schedule::State, String> {
    let _guard = state.read()?;
    schedule::state_in(&state.root, &state.layout).map_err(describe)
}
#[tauri::command]
pub fn save_backup_preferences(state: State<'_, Arc<Preview>>, plan: Plan) -> Result<(), String> {
    let _guard = state.read()?;
    schedule::configure(&state.root, plan).map_err(describe)
}
#[tauri::command]
pub async fn backup_destination(
    state: State<'_, Arc<Preview>>,
    reset: bool,
) -> Result<bool, String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let path = if reset {
            None
        } else {
            let Some(chosen) = rfd::FileDialog::new()
                .set_title("Папка автоматических копий Fluo")
                .pick_folder()
            else {
                return Ok(false);
            };
            Some(chosen)
        };
        schedule::choose_folder(&owner.root, path.as_deref()).map_err(describe)?;
        Ok(true)
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_disabled_and_restored_profiles_never_run_a_previous_schedule() {
        let dir = tempfile::tempdir().unwrap();
        let app = Preview::open(dir.path().join("PreviewData")).unwrap();
        assert_eq!(check(&app).unwrap()["enabled"], false);
        schedule::configure(
            &app.root,
            Plan {
                enabled: true,
                days: 2,
                keep: 4,
                screenshots: false,
            },
        )
        .unwrap();
        let game = app.read().unwrap();
        assert_eq!(check(&app).unwrap()["deferred"], true);
        assert!(
            schedule::state_in(&app.root, &app.layout)
                .unwrap()
                .last
                .is_none()
        );
        drop(game);
        let done = check(&app).unwrap();
        let file = std::path::Path::new(done["created"]["path"].as_str().unwrap());
        assert!(file.is_file());
        assert!(check(&app).unwrap()["created"].is_null());
        app.prepare(file).unwrap();
        app.restore().unwrap();
        assert!(
            schedule::state_in(&app.root, &app.layout)
                .unwrap()
                .needs_confirmation
        );
        assert_eq!(check(&app).unwrap()["enabled"], false);
    }
}
