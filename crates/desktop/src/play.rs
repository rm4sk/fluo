use crate::{Preview, describe, launch};
use fluo_core::locale::{LocaleProgram, ProfileLanguage, ProfilePlan};
use fluo_core::{Library, Settings, launch::LaunchOptions, tracking::TrackingChange};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{State, ipc::Channel};

#[tauri::command]
pub fn change_tracking(
    state: State<'_, Arc<Preview>>,
    change: TrackingChange,
) -> Result<(), String> {
    let _guard = state.read()?;
    let mut prefs = Settings::load(&state.root).map_err(describe)?;
    prefs.change_tracking(change);
    prefs.save(&state.root).map_err(describe)
}

#[tauri::command]
pub fn change_locale(
    state: State<'_, Arc<Preview>>,
    change: fluo_core::locale::LocaleChange,
) -> Result<(), String> {
    let _guard = state.read()?;
    let mut prefs = Settings::load(&state.root).map_err(describe)?;
    prefs.change_locale(change).map_err(describe)?;
    prefs.save(&state.root).map_err(describe)
}

#[tauri::command]
pub async fn open_game_folder(state: State<'_, Arc<Preview>>, game: i64) -> Result<(), String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let folder = Library::inspect(&owner.root)
            .and_then(|db| db.game_folder(game))
            .map_err(describe)?;
        crate::windows::explore_folder(&folder)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn open_game_steam(state: State<'_, Arc<Preview>>, game: i64) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let link = Library::inspect(&owner.root)
            .and_then(|db| db.steam_library_link(game))
            .map_err(describe)?;
        crate::windows::open_steam_library(&link)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn open_game_vndb(state: State<'_, Arc<Preview>>, game: i64) -> Result<(), String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let link = Library::inspect(&owner.root)
            .and_then(|db| db.game_vndb_link(game))
            .map_err(describe)?;
        crate::windows::browse_vndb(&link)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn launch_options(state: State<'_, Arc<Preview>>, game: i64) -> Result<LaunchOptions, String> {
    let _guard = state.read()?;
    Library::inspect(&state.root)
        .and_then(|db| db.launch_options(game))
        .map_err(describe)
}

#[tauri::command]
pub async fn steam_client() -> Result<crate::windows::SteamClient, String> {
    tauri::async_runtime::spawn_blocking(crate::windows::steam_client)
        .await
        .map_err(describe)
}

#[tauri::command]
pub async fn locale_tool_status(
    state: State<'_, Arc<Preview>>,
) -> Result<crate::windows::locale::ToolStatus, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let tools = {
            let _guard = owner.read()?;
            Settings::load(&owner.root)
                .map_err(describe)?
                .locale_tools()
        };
        Ok(crate::windows::locale::status(tools))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn plan_locale_profile(
    state: State<'_, Arc<Preview>>,
    tool: LocaleProgram,
    language: ProfileLanguage,
) -> Result<ProfilePlan, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        Settings::load(&owner.root)
            .and_then(|prefs| prefs.plan_locale_profile(tool, language))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn add_locale_profile(
    state: State<'_, Arc<Preview>>,
    tool: LocaleProgram,
    language: ProfileLanguage,
    stamp: String,
) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.exclusive()?;
        Settings::load(&owner.root)
            .and_then(|prefs| prefs.add_locale_profile(tool, language, &stamp))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn preview_locale(
    state: State<'_, Arc<Preview>>,
    game: i64,
    options: LaunchOptions,
) -> Result<fluo_core::locale::LocalePreview, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let tools = Settings::load(&owner.root)
            .map_err(describe)?
            .locale_tools();
        let tools = crate::windows::locale::for_game(tools, &options);
        Library::inspect(&owner.root)
            .and_then(|db| db.preview_locale(game, &options, &tools))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn set_launch_options(
    state: State<'_, Arc<Preview>>,
    game: i64,
    options: LaunchOptions,
) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        Library::open(&owner.root)
            .and_then(|mut db| db.set_launch_options(game, &options))
            .map_err(describe)?;
        owner.scan.invalidate()
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn pick_launch_path(
    state: State<'_, Arc<Preview>>,
    game: i64,
    field: String,
) -> Result<Option<String>, String> {
    let dialog = rfd::AsyncFileDialog::new();
    let picked = match field.as_str() {
        "exe" => {
            dialog
                .set_title("Исполняемый файл игры")
                .add_filter("Программа", &["exe"])
                .pick_file()
                .await
        }
        "wrapper" => {
            dialog
                .set_title("Программа-обёртка")
                .add_filter("Программа", &["exe"])
                .pick_file()
                .await
        }
        "working_dir" => dialog.set_title("Рабочая папка").pick_folder().await,
        _ => return Err("Неизвестный параметр запуска".into()),
    };
    let Some(file) = picked else { return Ok(None) };
    let opts = launch_options(state, game)?;
    let path = file.path();
    if field == "exe" {
        return opts.relative_exe(path).map(Some).map_err(describe);
    }
    let path = if field == "working_dir" {
        path.strip_prefix(&opts.folder).unwrap_or(path)
    } else {
        path
    };
    let text = path.to_str().ok_or("Недопустимый путь")?;
    Ok(Some(if text.is_empty() {
        ".".to_string()
    } else {
        text.to_string()
    }))
}

#[tauri::command]
pub fn set_reading(
    state: State<'_, Arc<Preview>>,
    prefs: fluo_core::reading::Reading,
) -> Result<(), String> {
    let _guard = state.exclusive()?;
    crate::reading::validate(&prefs)?;
    if !prefs.active() {
        return Err("Выберите хотя бы один источник текста и режим учёта.".into());
    }
    let mut doc = Settings::load(&state.root).map_err(describe)?;
    doc.save_reading(&state.root, &prefs).map_err(describe)
}

#[tauri::command]
pub fn stop_reading(state: State<'_, Arc<Preview>>) -> Result<(), String> {
    let _guard = state.read()?;
    state.reading.disable(&state.root)
}

#[tauri::command]
pub async fn play(
    state: State<'_, Arc<Preview>>,
    game: i64,
    events: Channel<Value>,
) -> Result<bool, String> {
    watch_game(Arc::clone(state.inner()), game, events, false).await
}

// Separate IPC entry point so a stale resume request can never launch a game.
#[tauri::command]
pub async fn resume_game(
    state: State<'_, Arc<Preview>>,
    game: i64,
    events: Channel<Value>,
) -> Result<bool, String> {
    watch_game(Arc::clone(state.inner()), game, events, true).await
}

async fn watch_game(
    owner: Arc<Preview>,
    game: i64,
    events: Channel<Value>,
    resume: bool,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let mut started = false;
        let notify = |event| {
            if let launch::Event::Started { direct, .. } = &event {
                started = true;
                owner.shortcuts.began(&owner.root, game, events.clone(), direct.clone());
            }
            if started {
                owner.discord.event(game, &event);
                owner.shortcuts.update(game, &event);
            }
            let payload = match event {
                launch::Event::Processes(pids) => {
                    owner.shortcuts.sample(game, pids);
                    return;
                }
                launch::Event::Started { changed, minimize, restore, .. } => json!({
                    "kind": "started", "changed": changed, "minimize": minimize, "restore": restore
                }),
                launch::Event::Tick { seconds, mode, chars, lines, reader } => json!({
                    "kind": "tick", "seconds": seconds, "mode": mode, "chars": chars, "lines": lines,
                    "reader": reader.enabled.then(|| json!({
                        "failed": reader.failed, "connected": reader.connected, "clients": reader.clients
                    }))
                }),
            };
            let _ = events.send(payload);
        };
        let primary_minimized = || owner.shortcuts.primary_minimized(game);
        let result = if resume {
            launch::resume(&owner.root, owner.take_resume(game)?, &owner.reading, primary_minimized, notify)
        } else {
            launch::run(&owner.root, game, &owner.reading, primary_minimized, notify)
        };
        if started {
            owner.shortcuts.finished(game);
            owner.discord.finished(game);
            owner.auto_sync.wake();
        }
        result
    })
    .await
    .map_err(describe)?
}
