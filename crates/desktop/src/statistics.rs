use crate::{Preview, describe};
use fluo_core::{DiskUsage, Library, Settings, Statistics};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
use tauri::State;

#[tauri::command]
pub async fn statistics(state: State<'_, Arc<Preview>>) -> Result<Statistics, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let options = Settings::load(&owner.root)
            .map_err(describe)?
            .stats_options();
        Library::inspect(&owner.root)
            .and_then(|db| db.statistics(&options))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn change_stats(
    state: State<'_, Arc<Preview>>,
    change: fluo_core::StatsChange,
) -> Result<(), String> {
    let _guard = state.read()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    settings.change_stats(change);
    settings.save(&state.root).map_err(describe)
}

// A closing report must not cancel a newer window's measurement.
#[derive(Default)]
pub struct Measurement(AtomicU32);

impl Measurement {
    fn stop(&self, id: u32) {
        let _ = self
            .0
            .compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
    fn running(&self, id: u32) -> bool {
        self.0.load(Ordering::Relaxed) == id
    }
}

#[tauri::command]
pub fn cancel_disk_usage(state: State<'_, Arc<Preview>>, id: u32) {
    state.measurement.stop(id);
}

#[tauri::command]
pub async fn disk_usage(
    state: State<'_, Arc<Preview>>,
    id: u32,
    game: Option<i64>,
) -> Result<Option<DiskUsage>, String> {
    if id == 0 {
        return Err("Нет номера запроса".into());
    }
    let owner = Arc::clone(state.inner());
    owner.measurement.0.store(id, Ordering::Relaxed);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let db = Library::inspect(&owner.root).map_err(describe)?;
        let cancelled = || !owner.measurement.running(id);
        if let Some(game) = game {
            return db.game_disk_usage(game, cancelled).map_err(describe);
        }
        let options = Settings::load(&owner.root)
            .map_err(describe)?
            .stats_options();
        db.disk_usage(&owner.root, options.include_hidden, cancelled)
            .map_err(describe)
    })
    .await;
    state.measurement.stop(id);
    result.map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_an_old_report_does_not_cancel_a_new_measurement() {
        let job = Measurement::default();
        job.0.store(8, Ordering::Relaxed);
        job.stop(7);
        assert!(job.running(8));
        job.stop(8);
        assert!(!job.running(8));
    }
}
