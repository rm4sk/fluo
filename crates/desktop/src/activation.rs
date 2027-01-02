//! Route --play arguments to the WebView that owns this executable's library.
pub(crate) mod legacy;
pub(crate) mod link;
use crate::{Preview, describe};
use fluo_core::Library;
use std::{
    collections::{VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex},
};
use tauri::{Manager, State, ipc::Channel};

const JS_MAX: i64 = 9_007_199_254_740_991;

pub fn parse_play(args: impl IntoIterator<Item = impl AsRef<str>>) -> Option<i64> {
    let mut args = args.into_iter();
    args.next()?;
    if !args.next()?.as_ref().eq_ignore_ascii_case("--play") {
        return None;
    }
    let id = args.next()?;
    let text = id.as_ref();
    if args.next().is_some() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|n| (1..=JS_MAX).contains(n))
}

pub fn scope(base: &str, exe: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    exe.parent()
        .unwrap_or(exe)
        .to_string_lossy()
        .to_lowercase()
        .hash(&mut hasher);
    format!("{base}.p{:016x}", hasher.finish())
}

#[derive(Default)]
struct Delivery {
    channel: Option<Channel<i64>>,
    waiting: VecDeque<i64>,
}

#[derive(Default)]
pub struct Inbox(Mutex<Delivery>);

impl Delivery {
    fn flush(&mut self) {
        while let (Some(channel), Some(id)) = (&self.channel, self.waiting.front().copied()) {
            if channel.send(id).is_err() {
                self.channel = None;
                break;
            }
            self.waiting.pop_front();
        }
    }
}

impl Inbox {
    pub fn request(&self, id: i64) {
        if let Ok(mut delivery) = self.0.lock() {
            if !delivery.waiting.contains(&id) && delivery.waiting.len() < 32 {
                delivery.waiting.push_back(id);
            }
            delivery.flush();
        }
    }

    fn attach(&self, events: Channel<i64>) {
        if let Ok(mut delivery) = self.0.lock() {
            delivery.channel = Some(events);
            delivery.flush();
        }
    }
}

#[tauri::command]
pub fn watch_shortcuts(inbox: State<'_, Arc<Inbox>>, events: Channel<i64>) {
    inbox.attach(events);
}

#[tauri::command]
pub async fn create_game_shortcut(
    app: tauri::AppHandle,
    state: State<'_, Arc<Preview>>,
    game: i64,
) -> Result<String, String> {
    let owner = state.inner().clone();
    let desktop = app.path().desktop_dir().map_err(describe)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        if !(1..=JS_MAX).contains(&game) {
            return Err("Неверный номер игры".into());
        }
        let db = Library::inspect(&owner.root).map_err(describe)?;
        let title = db.shortcut_title(game).map_err(describe)?;
        let icon = db
            .launch_options(game)
            .and_then(|options| options.resolve())
            .ok()
            .map(|plan| plan.game);
        let target = std::env::current_exe().map_err(describe)?;
        let path = link::save(
            &desktop,
            &target,
            icon.as_deref().unwrap_or(&target),
            &title,
            game,
        )?;
        Ok(path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned())
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests;
