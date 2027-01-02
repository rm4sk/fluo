//! Single owner for Discord IPC. The launcher never blocks game tracking on RPC.
mod ipc;
use crate::{Preview, describe, launch};
use fluo_core::{
    Library, Settings,
    discord::{Play, Prefs, activity},
    tracking::Mode,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex, Weak,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tauri::State;
use time::OffsetDateTime;
use tokio::runtime::Builder;

#[derive(Default)]
pub struct Hub {
    sessions: Mutex<Vec<Play>>,
    worker: Mutex<Option<(SyncSender<()>, JoinHandle<()>)>>,
    status: Mutex<String>,
}
impl Hub {
    pub fn start(&self, owner: Weak<Preview>) -> std::io::Result<()> {
        let (tx, rx) = sync_channel(1);
        let join = thread::Builder::new()
            .name("fluo-presence".into())
            .spawn(move || worker(owner, rx))?;
        *self.worker.lock().unwrap_or_else(|e| e.into_inner()) = Some((tx, join));
        Ok(())
    }
    pub fn stop(&self) {
        if let Ok(mut worker) = self.worker.lock()
            && let Some((tx, join)) = worker.take()
        {
            drop(tx);
            let _ = join.join();
        }
    }
    pub fn wake(&self) {
        if let Ok(worker) = self.worker.lock()
            && let Some((tx, _)) = worker.as_ref()
        {
            let _ = tx.try_send(());
        }
    }
    pub fn event(&self, game: i64, event: &launch::Event) {
        let Ok(mut rows) = self.sessions.lock() else {
            return;
        };
        match event {
            launch::Event::Processes(_) => return,
            launch::Event::Started { .. } => {
                rows.retain(|p| p.game != game);
                rows.push(Play {
                    game,
                    seconds: 0,
                    chars: 0,
                    paused: false,
                });
            }
            launch::Event::Tick {
                seconds,
                mode,
                chars,
                ..
            } => {
                let Some(row) = rows.iter_mut().find(|p| p.game == game) else {
                    return;
                };
                let paused = !matches!(mode, Mode::Playing | Mode::Text);
                let changed = paused != row.paused;
                row.seconds = *seconds;
                row.chars = *chars;
                row.paused = paused;
                if !changed {
                    return;
                }
            }
        }
        drop(rows);
        self.wake();
    }
    pub fn finished(&self, game: i64) {
        if let Ok(mut rows) = self.sessions.lock() {
            rows.retain(|p| p.game != game);
        }
        self.wake();
    }
    fn report(&self, label: &str) {
        if let Ok(mut s) = self.status.lock() {
            *s = label.into()
        }
    }
}
struct Update {
    app: String,
    payload: Value,
    signature: Value,
    playing: bool,
}
fn desired(owner: &Preview) -> Option<Update> {
    let _guard = owner.read().ok()?;
    let prefs = Settings::load(&owner.root).ok()?.discord_prefs(&owner.root);
    if !prefs.enabled {
        return None;
    }
    let play = owner.discord.sessions.lock().ok()?.last().cloned();
    let game = play.as_ref().and_then(|p| {
        Library::inspect(&owner.root)
            .ok()?
            .discord_game(p.game)
            .ok()
    });
    let payload = activity(
        &prefs,
        play.as_ref(),
        game.as_ref(),
        OffsetDateTime::now_utc().unix_timestamp(),
    )?;
    // Timer and reading counters change every second. Refresh on a session,
    // privacy or display change, and otherwise only every 45 seconds.
    let signature = json!([
        prefs,
        play.as_ref().map(|p| (p.game, p.paused, p.chars > 0)),
        payload["details"],
        payload["assets"],
        payload["buttons"]
    ]);
    Some(Update {
        app: prefs.application().into(),
        payload,
        signature,
        playing: play.is_some(),
    })
}
fn worker(owner: Weak<Preview>, rx: Receiver<()>) {
    let Ok(rt) = Builder::new_current_thread().enable_all().build() else {
        return;
    };
    let mut rpc = ipc::Rpc::new();
    let mut last = None;
    let mut pushed = Instant::now();
    loop {
        let Some(app) = owner.upgrade() else { break };
        match desired(&app) {
            Some(next)
                if last.as_ref() != Some(&next.signature)
                    || pushed.elapsed() >= Duration::from_secs(45) =>
            {
                match rt.block_on(rpc.update(&next.app, &next.payload)) {
                    Ok(()) => {
                        last = Some(next.signature);
                        pushed = Instant::now();
                        app.discord.report(if next.playing {
                            "Подключено · в игре"
                        } else {
                            "Подключено · в библиотеке"
                        });
                    }
                    Err(e) => {
                        last = None;
                        app.discord
                            .report(if e.kind() == std::io::ErrorKind::NotFound {
                                "Discord не запущен"
                            } else {
                                "Не удалось обновить статус. Проверьте Discord и Application ID."
                            });
                    }
                }
            }
            None => {
                rt.block_on(rpc.close());
                last = None;
                app.discord.report("Статус скрыт или игра не запущена");
            }
            _ => {}
        }
        drop(app);
        if matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Err(RecvTimeoutError::Disconnected)
        ) {
            break;
        }
    }
    rt.block_on(rpc.close());
}
fn status(state: &Preview) -> Result<Value, String> {
    let prefs = Settings::load(&state.root)
        .map_err(describe)?
        .discord_prefs(&state.root);
    let text = state.discord.status.lock().map_err(describe)?;
    let label = if !prefs.enabled {
        "Выключено"
    } else if text.is_empty() {
        "Ожидание запуска игры"
    } else {
        text.as_str()
    };
    Ok(json!({"prefs":prefs,"status":label}))
}
#[tauri::command]
pub fn discord_status(state: State<'_, Arc<Preview>>) -> Result<Value, String> {
    let _guard = state.read()?;
    status(&state)
}
#[tauri::command]
pub fn set_discord(state: State<'_, Arc<Preview>>, prefs: Prefs) -> Result<Value, String> {
    let _guard = state.read()?;
    let saved = Settings::load(&state.root).and_then(|mut s| s.save_discord(&state.root, &prefs));
    state.discord.wake();
    saved.map_err(describe)?;
    status(&state)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_profile_and_newest_session_logic_require_no_discord_connection() {
        let d = tempfile::tempdir().unwrap();
        let owner = Preview::open(d.path().join("Test")).unwrap();
        let mut db = Library::open(&owner.root).unwrap();
        let a = db.add_game("First", r"Z:\Fake", "test.exe").unwrap();
        let b = db.add_game("Last", r"Z:\Second", "test.exe").unwrap();
        let started = launch::Event::Started {
            direct: None,
            changed: false,
            minimize: false,
            restore: false,
        };
        owner.discord.event(a, &started);
        assert!(desired(&owner).is_none());
        let mut settings = Settings::load(&owner.root).unwrap();
        let mut prefs = settings.discord_prefs(&owner.root);
        prefs.enabled = true;
        settings.save_discord(&owner.root, &prefs).unwrap();
        assert_eq!(desired(&owner).unwrap().payload["details"], "First");
        owner.discord.event(b, &started);
        assert_eq!(desired(&owner).unwrap().payload["details"], "Last");
        owner.discord.finished(b);
        assert_eq!(desired(&owner).unwrap().payload["details"], "First");
        owner.discord.finished(a);
        assert!(desired(&owner).is_none());
    }
}
