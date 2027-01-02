//! A single message queue owns registrations while a tracked game is alive.
mod close;
mod overlay;
mod scaler;
mod tuning;
mod window;
use crate::{Preview, describe, windows};
use fluo_core::{
    Library, Settings,
    capture::{Prefs, Source},
    controls::{Action, Chord, Controls},
};
use serde_json::{Value, json};
use std::{
    ptr::null_mut,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::sync_channel,
    },
    thread::{self, JoinHandle},
};
use tauri::{State, ipc::Channel};
#[cfg(test)]
use window::{Window, target};
use windows_sys::Win32::{
    System::{Diagnostics::Debug::MessageBeep, Threading::GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::{
            GetMessageW, MB_OK, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP,
            WM_HOTKEY, WM_QUIT,
        },
    },
};

#[derive(Default)]
struct Bindings {
    registered: Vec<(i32, Action, Chord)>,
}
impl Bindings {
    fn clear(&mut self) {
        for (id, _, _) in self.registered.drain(..) {
            // SAFETY: the same thread that acquired these ids releases them.
            unsafe {
                UnregisterHotKey(null_mut(), id);
            }
        }
    }
    fn update(&mut self, p: &Controls) -> Vec<Action> {
        self.clear();
        let mut failed = Vec::new();
        if p.enabled {
            for (index, action) in fluo_core::controls::ACTIONS.into_iter().enumerate() {
                let k = p.chord(action);
                if !k.active() {
                    continue;
                }
                let id = index as i32 + 1;
                // SAFETY: a null HWND associates the hotkey with the current message queue.
                if unsafe {
                    RegisterHotKey(
                        null_mut(),
                        id,
                        MOD_NOREPEAT | u32::from(k.modifiers),
                        u32::from(k.key),
                    )
                } != 0
                {
                    self.registered.push((id, action, k));
                } else {
                    failed.push(action);
                }
            }
        }
        failed
    }
    fn action(&self, id: i32, data: isize) -> Option<Action> {
        self.registered
            .iter()
            .find(|(i, _, k)| {
                *i == id && k.modifiers == data as u16 && k.key == (data >> 16) as u16
            })
            .map(|(_, a, _)| *a)
    }
}
impl Drop for Bindings {
    fn drop(&mut self) {
        self.clear();
    }
}

#[derive(Clone)]
struct Session {
    game: i64,
    pids: Vec<u32>,
    picker: window::Picker,
    live: Result<tuning::Live, String>,
    auto_pending: bool,
    controls: Controls,
    bar: Arc<Mutex<overlay::Bar>>,
    close: close::Controller,
}
fn selected(items: &[Session], focused: Option<u32>) -> Option<&Session> {
    items
        .iter()
        .find(|s| focused.is_some_and(|id| s.pids.contains(&id)))
        .or_else(|| items.iter().rev().find(|s| !s.pids.is_empty()))
}
struct Running {
    thread: u32,
    join: JoinHandle<()>,
}
#[derive(Default)]
pub struct Hub {
    scaler: scaler::Controller,
    worker: Mutex<Option<Running>>,
    sessions: Mutex<Vec<Session>>,
    channels: Mutex<std::collections::HashMap<i64, Channel<Value>>>,
    busy: AtomicBool,
    issues: Mutex<Vec<Action>>,
}
impl Hub {
    pub fn start(&self, owner: Weak<Preview>) -> std::io::Result<()> {
        let (tx, rx) = sync_channel(1);
        let join = thread::Builder::new()
            .name("fluo-keys".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: PeekMessage creates the thread queue before publishing its id.
                unsafe {
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                }
                if tx.send(unsafe { GetCurrentThreadId() }).is_err() {
                    return;
                }
                let mut keys = Bindings::default();
                let mut current = None;
                overlay::Panel::setup_thread();
                let mut panel = None;
                let mut unavailable = false;
                // SAFETY: msg is a valid, thread-local output. Only our private
                // queue receives these messages. WM_QUIT and errors both stop it.
                while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                    let Some(app) = owner.upgrade() else { break };
                    let active = app.shortcuts.active();
                    if active.is_some() && panel.is_none() && !unavailable {
                        match overlay::Panel::new() {
                            Ok(p) => panel = Some(p),
                            Err(_) => {
                                unavailable = true;
                                if let Some(session) = &active {
                                    app.shortcuts.report(
                                        session.game,
                                        "Не удалось создать окно оверлея".into(),
                                        false,
                                    );
                                }
                            }
                        }
                    }
                    if let Some(bar) = panel.as_mut() {
                        bar.refresh(&app, active.as_ref(), &msg);
                        app.shortcuts.scaler.exclude(bar.exclusion());
                    }
                    let next = active.as_ref().map(|s| &s.controls);
                    if current.as_ref() != next {
                        current = next.cloned();
                        let failed = match &current {
                            Some(p) => keys.update(p),
                            None => {
                                keys.clear();
                                Vec::new()
                            }
                        };
                        if !failed.is_empty()
                            && let Some(s) = active.as_ref()
                        {
                            let actions = failed
                                .iter()
                                .map(|a| a.label())
                                .collect::<Vec<_>>()
                                .join(", ");
                            app.shortcuts.report(
                                s.game,
                                format!("Не удалось назначить сочетания — {actions}"),
                                false,
                            );
                        }
                        if let Ok(mut issues) = app.shortcuts.issues.lock() {
                            *issues = failed;
                        }
                    }
                    if msg.message == WM_HOTKEY
                        && let Some(action) = keys.action(msg.wParam as i32, msg.lParam)
                        && let Some(session) = active
                    {
                        let id = session.game;
                        if let Err(e) = act(&app, session, action, Source::Hotkey) {
                            app.shortcuts.report(id, e, false);
                        }
                    }
                }
            })?;
        let id = rx.recv().map_err(std::io::Error::other)?;
        *self.worker.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { thread: id, join });
        Ok(())
    }
    pub fn stop(&self) {
        self.scaler.shutdown();
        let Some(worker) = self.worker.lock().ok().and_then(|mut w| w.take()) else {
            return;
        };
        // SAFETY: the queue is owned by this worker; no pointers are exchanged.
        if unsafe { PostThreadMessageW(worker.thread, WM_QUIT, 0, 0) } != 0 {
            let _ = worker.join.join();
        }
    }
    fn wake(&self) {
        if let Ok(worker) = self.worker.lock()
            && let Some(w) = worker.as_ref()
        {
            // SAFETY: this is a notification without any borrowed payload.
            unsafe {
                PostThreadMessageW(w.thread, WM_APP, 0, 0);
            }
        }
    }
    pub fn has_sessions(&self) -> bool {
        self.sessions.lock().map_or(true, |rows| !rows.is_empty())
    }

    fn active(&self) -> Option<Session> {
        let mut selected = selected(&self.sessions.lock().ok()?, windows::foreground()).cloned()?;
        // Never register the global shortcut while the renderer is disabled.
        // Leave the stored binding intact for re-enabling it.
        if !selected
            .live
            .as_ref()
            .is_ok_and(|live| live.check_enabled().is_ok())
            && let Some(key) = selected.controls.keys.get_mut(&Action::ToggleUpscale)
        {
            key.enabled = false;
        }
        Some(selected)
    }
    fn report(&self, game: i64, message: String, captured: bool) {
        if let Ok(map) = self.channels.lock()
            && let Some(channel) = map.get(&game)
        {
            let _ = channel.send(json!({"kind":"window","message":message,"captured":captured}));
        }
    }
    pub fn began(
        &self,
        root: &std::path::Path,
        game: i64,
        channel: Channel<Value>,
        direct: Option<windows::DirectGame>,
    ) {
        if let Ok(mut map) = self.channels.lock() {
            map.insert(game, channel);
        }
        if let Ok(mut rows) = self.sessions.lock() {
            let live = Settings::load(root)
                .and_then(|s| Library::inspect(root)?.scaling(&s, Some(game)))
                .map_err(describe)
                .and_then(tuning::Live::new);
            let mut controls = Settings::load(root)
                .and_then(|s| Library::inspect(root)?.game_controls(&s, game))
                .unwrap_or_else(|_| Controls {
                    enabled: false,
                    ..Controls::default()
                });
            if controls.validate().is_err() {
                controls.enabled = false;
            }
            // Read the persisted language under the same lock as live changes.
            let bar = overlay::Bar::from_game(root, game);
            if !bar.prefs.enabled
                && let Some(key) = controls.keys.get_mut(&Action::ToggleOverlay)
            {
                key.enabled = false;
            }
            rows.retain(|s| s.game != game);
            rows.push(Session {
                game,
                picker: Default::default(),
                pids: vec![],
                auto_pending: live.as_ref().is_ok_and(tuning::Live::auto_start),
                live,
                controls,
                bar: Arc::new(Mutex::new(bar)),
                close: close::Controller::new(direct),
            });
        }
    }
    pub fn update(&self, game: i64, event: &crate::launch::Event) {
        if let crate::launch::Event::Tick {
            seconds,
            chars,
            mode,
            ..
        } = event
            && let Ok(rows) = self.sessions.lock()
            && let Some(s) = rows.iter().find(|s| s.game == game)
            && let Ok(mut bar) = s.bar.lock()
        {
            bar.tick(*seconds, *chars, *mode);
        }
    }
    pub fn primary_minimized(&self, game: i64) -> bool {
        self.sessions.lock().is_ok_and(|rows| {
            rows.iter()
                .find(|row| row.game == game)
                .is_some_and(|s| s.picker.primary_minimized(&s.pids))
        })
    }

    pub fn sample(&self, game: i64, pids: Vec<u32>) {
        if let Ok(mut sessions) = self.sessions.lock()
            && let Some(s) = sessions.iter_mut().find(|s| s.game == game)
        {
            s.pids = pids;
            if s.picker.expire(&s.pids) {
                self.scaler.stop(game);
            }
            if s.auto_pending
                && let Some(window) = s.picker.target(&s.pids)
                && window.visible()
            {
                s.auto_pending = false;
                if let Err(message) = self.start_scaling(s, window) {
                    self.report(game, message, false);
                }
            }
        }
        self.wake();
    }
    pub fn finished(&self, game: i64) {
        if let Ok(mut rows) = self.sessions.lock() {
            rows.retain(|s| s.game != game);
        }
        self.scaler.stop(game);
        if let Ok(mut map) = self.channels.lock() {
            map.remove(&game);
        }
        self.wake();
    }
    fn start_scaling(&self, s: &Session, window: window::Window) -> Result<(), String> {
        let channel = self
            .channels
            .lock()
            .map_err(describe)?
            .get(&s.game)
            .cloned()
            .ok_or("Игра уже закрыта")?;
        self.scaler.begin(s, window, channel)
    }
    pub fn set_language(&self, language: crate::language::Language) -> Result<(), String> {
        for session in self.sessions.lock().map_err(describe)?.iter() {
            session.bar.lock().map_err(describe)?.set_language(language);
        }
        self.wake();
        Ok(())
    }
    fn refresh(&self, root: &std::path::Path) -> Result<(), String> {
        let mut sessions = self.sessions.lock().map_err(describe)?;
        let settings = Settings::load(root).map_err(describe)?;
        if !settings.upscaler_enabled() {
            // Finish stopping before an immediate re-enable can start a new renderer.
            self.scaler.shutdown();
            for session in sessions.iter_mut() {
                session.auto_pending = false;
            }
        }
        let db = Library::inspect(root).map_err(describe)?;
        for session in sessions.iter_mut() {
            let profiles = db
                .scaling(&settings, Some(session.game))
                .map_err(describe)?;
            session.live = tuning::Live::reload(profiles, session.live.as_ref().ok());
            session.auto_pending &= session.live.as_ref().is_ok_and(tuning::Live::auto_start);
            session.bar.lock().map_err(describe)?.prefs = settings.overlay();
            if session.live.is_ok() {
                session.synchronize(self, true)?;
                continue;
            }
            session.controls = db
                .game_controls(&settings, session.game)
                .map_err(describe)?;
            let mut bar = session.bar.lock().map_err(describe)?;
            bar.prefs = settings.overlay();
            bar.layout = db
                .overlay_layout(&settings, session.game)
                .map_err(describe)?;
            if !bar.prefs.enabled
                && let Some(key) = session.controls.keys.get_mut(&Action::ToggleOverlay)
            {
                key.enabled = false;
            }
        }
        self.wake();
        Ok(())
    }
}

fn act(owner: &Arc<Preview>, s: Session, action: Action, source: Source) -> Result<(), String> {
    if action == Action::ToggleUpscale {
        let hub = &owner.shortcuts;
        let mut rows = hub.sessions.lock().map_err(describe)?;
        let current = rows
            .iter_mut()
            .find(|row| Arc::ptr_eq(&row.bar, &s.bar))
            .ok_or("Игра уже закрыта")?;
        current.auto_pending = false;
        if hub.scaler.stop(s.game) {
            return Ok(());
        }
        current
            .live
            .as_ref()
            .map_err(Clone::clone)?
            .check_enabled()?;
        let window = if matches!(source, Source::Manual) {
            current.picker.control_target(&current.pids)
        } else {
            current.picker.target(&current.pids)
        }
        .ok_or("Не удалось найти игровое окно")?;
        if matches!(source, Source::Manual) {
            window.show(true).map_err(describe)?;
        }
        return hub.start_scaling(current, window);
    }
    if action == Action::ToggleOverlay {
        let mut bar = s.bar.lock().map_err(describe)?;
        if !bar.prefs.enabled {
            return Err("Включите оверлей в настройках".into());
        }
        bar.toggle();
        owner.shortcuts.wake();
        return Ok(());
    }
    if matches!(action, Action::MinimizeGame | Action::RestoreGame) {
        let mut sessions = owner.shortcuts.sessions.lock().map_err(describe)?;
        let current = sessions
            .iter_mut()
            .find(|row| Arc::ptr_eq(&row.bar, &s.bar))
            .ok_or("Игра уже закрыта")?;
        if action == Action::MinimizeGame {
            return current.picker.minimize(&current.pids).map_err(describe);
        }
        let window = current
            .picker
            .control_target(&current.pids)
            .ok_or("Не удалось найти игровое окно")?;
        drop(sessions);
        return window.show(true).map_err(describe);
    }
    let window = s
        .picker
        .target(&s.pids)
        .ok_or("Не удалось найти игровое окно")?;
    match action {
        Action::Screenshot => {
            if owner.shortcuts.busy.swap(true, Ordering::AcqRel) {
                return Err("Предыдущий снимок ещё сохраняется".into());
            }
            let app = Arc::clone(owner);
            let task = thread::Builder::new()
                .name("fluo-shot".into())
                .spawn(move || {
                    let save = || -> Result<(), String> {
                        let stamp = window::stamp();
                        let (frame, source) = match app.shortcuts.scaler.shot(s.game, window) {
                            Some(frame) => (frame, Source::Upscaled),
                            None => (window.capture()?, source),
                        };
                        let _guard = app.read()?;
                        // A hung PrintWindow must never write to a replacement profile.
                        let sessions = app.shortcuts.sessions.lock().map_err(describe)?;
                        if !sessions.iter().any(|entry| {
                            Arc::ptr_eq(&entry.bar, &s.bar)
                                && entry.picker.pinned() == s.picker.pinned()
                                && entry.pids.contains(&window.pid)
                                && window.matches()
                        }) {
                            return Err("Игра уже закрыта".into());
                        }
                        drop(sessions);
                        Library::open(&app.root)
                            .and_then(|mut db| {
                                db.save_frame(&app.root, s.game, frame, source, &stamp)
                            })
                            .map_err(describe)?;
                        if Settings::load(&app.root).is_ok_and(|settings| settings.capture().sound)
                        {
                            // SAFETY: this only requests the configured system notification.
                            unsafe {
                                MessageBeep(MB_OK);
                            }
                        }
                        if let Ok(mut bar) = s.bar.lock() {
                            bar.flash();
                        }
                        Ok(())
                    };
                    let result = save();
                    app.shortcuts.busy.store(false, Ordering::Release);
                    match result {
                        Ok(()) => app
                            .shortcuts
                            .report(s.game, "Скриншот сохранён".into(), true),
                        Err(message) => app.shortcuts.report(s.game, message, false),
                    }
                });
            if let Err(e) = task {
                owner.shortcuts.busy.store(false, Ordering::Release);
                return Err(describe(e));
            }
            Ok(())
        }
        _ => Err("Эта команда пока недоступна".into()),
    }
}
#[tauri::command]
pub async fn set_upscaler_enabled(
    state: State<'_, Arc<Preview>>,
    enabled: bool,
) -> Result<(), String> {
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = state.read()?;
        Settings::load(&state.root)
            .and_then(|mut s| s.save_upscaler_enabled(&state.root, enabled))
            .map_err(describe)?;
        state.shortcuts.refresh(&state.root)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn scaling_profiles(
    state: State<'_, Arc<Preview>>,
    game: Option<i64>,
) -> Result<fluo_core::scaling::Profiles, String> {
    let _guard = state.read()?;
    let settings = Settings::load(&state.root).map_err(describe)?;
    Library::inspect(&state.root)
        .and_then(|db| db.scaling(&settings, game))
        .map_err(describe)
}
#[tauri::command]
pub fn save_scaling(
    state: State<'_, Arc<Preview>>,
    profile: i64,
    options: fluo_core::scaling::Options,
    destination: fluo_core::scaling::Destination,
) -> Result<i64, String> {
    let _guard = state.read()?;
    let id = Library::open(&state.root)
        .and_then(|mut db| db.save_scaling(profile, &options, destination))
        .map_err(describe)?;
    state.shortcuts.refresh(&state.root)?;
    Ok(id)
}
#[tauri::command]
pub fn choose_scaling(
    state: State<'_, Arc<Preview>>,
    game: Option<i64>,
    profile: Option<i64>,
) -> Result<(), String> {
    let _guard = state.read()?;
    let mut db = Library::open(&state.root).map_err(describe)?;
    if let Some(game) = game {
        db.assign_scaling(game, profile).map_err(describe)?;
    } else {
        let mut settings = Settings::load(&state.root).map_err(describe)?;
        db.set_default_scaling(&mut settings, &state.root, profile)
            .map_err(describe)?;
    }
    state.shortcuts.refresh(&state.root)
}
#[tauri::command]
pub fn delete_scaling(state: State<'_, Arc<Preview>>, profile: i64) -> Result<(), String> {
    let _guard = state.read()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    Library::open(&state.root)
        .and_then(|mut db| db.delete_scaling(&mut settings, &state.root, profile))
        .map_err(describe)?;
    state.shortcuts.refresh(&state.root)
}

#[tauri::command]
pub fn list_game_windows(
    state: State<'_, Arc<Preview>>,
    game: i64,
) -> Result<window::Menu, String> {
    let mut sessions = state.shortcuts.sessions.lock().map_err(describe)?;
    let session = sessions
        .iter_mut()
        .find(|row| row.game == game)
        .ok_or("Игра уже закрыта")?;
    Ok(session.picker.list(&session.pids))
}

#[tauri::command]
pub fn select_game_window(
    state: State<'_, Arc<Preview>>,
    game: i64,
    revision: u64,
    index: Option<usize>,
) -> Result<(), String> {
    let hub = &state.shortcuts;
    let mut sessions = hub.sessions.lock().map_err(describe)?;
    let session = sessions
        .iter_mut()
        .find(|row| row.game == game)
        .ok_or("Игра уже закрыта")?;
    if session.picker.choose(&session.pids, revision, index)? {
        hub.scaler.stop(game);
    }
    drop(sessions);
    hub.wake();
    Ok(())
}
#[tauri::command]
pub fn close_game(state: State<'_, Arc<Preview>>, game: i64) -> Result<(), String> {
    let session = state
        .shortcuts
        .sessions
        .lock()
        .map_err(describe)?
        .iter()
        .find(|row| row.game == game)
        .cloned()
        .ok_or("Игра уже закрыта")?;
    let window = session
        .picker
        .control_target(&session.pids)
        .ok_or("Не удалось найти игровое окно")?;
    close::request(state.inner(), &session, window)
}

#[tauri::command]
pub fn game_window(
    state: State<'_, Arc<Preview>>,
    game: i64,
    action: Action,
) -> Result<(), String> {
    let session = state
        .shortcuts
        .sessions
        .lock()
        .map_err(describe)?
        .iter()
        .find(|row| row.game == game)
        .cloned()
        .ok_or("Игра уже закрыта")?;
    act(state.inner(), session, action, Source::Manual)
}
#[tauri::command]
pub fn window_preferences(state: State<'_, Arc<Preview>>) -> Result<Value, String> {
    let _guard = state.read()?;
    let s = Settings::load(&state.root).map_err(describe)?;
    let dir = s.capture_directory(&state.root);
    let unavailable = dir.is_err();
    let issues = state.shortcuts.issues.lock().map_err(describe)?;
    Ok(
        json!({"controls":s.controls(),"defaults":Controls::default(),"capture":s.capture(),"overlay":s.overlay(),
        "folder":dir.unwrap_or(None),"default_folder":state.root.join("Screenshots"),"unavailable":unavailable,"issues":*issues}),
    )
}
#[tauri::command]
pub fn save_overlay(
    state: State<'_, Arc<Preview>>,
    prefs: fluo_core::overlay::Prefs,
) -> Result<(), String> {
    let _guard = state.read()?;
    Settings::load(&state.root)
        .and_then(|mut s| s.save_overlay(&state.root, &prefs))
        .map_err(describe)?;
    state.shortcuts.refresh(&state.root)
}
#[tauri::command]
pub fn save_shortcuts(state: State<'_, Arc<Preview>>, controls: Controls) -> Result<(), String> {
    let _guard = state.read()?;
    Settings::load(&state.root)
        .and_then(|mut s| s.save_controls(&state.root, &controls))
        .map_err(describe)?;
    state.shortcuts.refresh(&state.root)
}
#[tauri::command]
pub fn save_screenshots(state: State<'_, Arc<Preview>>, prefs: Prefs) -> Result<(), String> {
    let _guard = state.read()?;
    Settings::load(&state.root)
        .and_then(|mut s| s.save_capture(&state.root, &prefs))
        .map_err(describe)
}
#[tauri::command]
pub async fn screenshots_folder(state: State<'_, Arc<Preview>>, reset: bool) -> Result<(), String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let path = if reset {
            None
        } else {
            let Some(chosen) = rfd::FileDialog::new()
                .set_title("Папка скриншотов")
                .pick_folder()
            else {
                return Ok(());
            };
            Some(chosen)
        };
        Settings::load(&owner.root)
            .and_then(|mut s| s.choose_capture_directory(&owner.root, path.as_deref()))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, ShowWindow,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows_sys::core::w;
    #[test]
    fn manual_target_is_scoped_to_the_session_and_revalidates_windows() {
        let pid = std::process::id();
        let create = |width| {
            // SAFETY: offscreen built-in STATIC class on this thread, no activation.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("Тест 夏"),
                    WS_POPUP,
                    -30000,
                    -30000,
                    width,
                    93,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null());
            unsafe {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            window::Window {
                handle: hwnd as isize,
                pid,
            }
        };
        let large = create(238);
        let small = create(137);
        let mut picker = window::Picker::default();
        assert!(picker.list(&[]).rows.is_empty());
        let first = picker.list(&[pid]);
        let menu = picker.list(&[pid]);
        let index = menu
            .rows
            .iter()
            .position(|row| row.width == 137 && row.title == "Тест 夏")
            .unwrap();
        assert!(picker.choose(&[pid], first.revision, Some(index)).is_err());
        assert!(picker.choose(&[pid], menu.revision, Some(9999)).is_err());
        assert!(picker.choose(&[], menu.revision, Some(index)).is_err());
        assert!(
            window::Picker::default()
                .choose(&[pid], menu.revision, Some(index))
                .is_err()
        );
        assert_eq!(picker.choose(&[pid], menu.revision, Some(index)), Ok(true));
        assert!(picker.target(&[pid]) == Some(small));
        assert!(picker.target(&[]).is_none());
        assert!(picker.choose(&[pid], menu.revision, None).is_err());
        let menu = picker.list(&[pid]);
        assert!(menu.selected.is_some());
        assert_eq!(picker.choose(&[pid], menu.revision, None), Ok(true));
        assert!(picker.pinned().is_none());
        let menu = picker.list(&[pid]);
        let selected = menu
            .rows
            .iter()
            .position(|row| row.width == 137 && row.title == "Тест 夏")
            .unwrap();
        picker
            .choose(&[pid], menu.revision, Some(selected))
            .unwrap();
        let stale = picker.list(&[pid]);
        unsafe {
            DestroyWindow(small.handle as _);
        }
        assert!(
            picker
                .choose(&[pid], stale.revision, stale.selected)
                .is_err()
        );
        assert!(picker.target(&[pid]).is_none());
        assert!(picker.expire(&[pid]));
        assert!(picker.pinned().is_none());
        assert!(picker.target(&[pid]) == Some(large));
        let mut minimized_by_fluo = picker.clone();
        minimized_by_fluo.minimize(&[pid]).unwrap();
        // A sample may race the game's handling of ShowWindowAsync.
        assert!(!minimized_by_fluo.expire(&[pid]));
        // A minimized window may have an empty client rect. It must remain
        // addressable for restore and WM_CLOSE, but never for capture.
        unsafe {
            ShowWindow(large.handle as _, SW_SHOWMINNOACTIVE);
        }
        assert!(!large.visible());
        assert!(large.capture().is_err());
        assert!(picker.target(&[pid]).is_none());
        assert!(picker.control_target(&[pid]) == Some(large));
        assert!(picker.control_target(&[]).is_none());
        let auxiliary = create(52);
        assert!(minimized_by_fluo.control_target(&[pid]) == Some(large));
        assert!(minimized_by_fluo.primary_minimized(&[pid]));
        assert!(minimized_by_fluo.target(&[pid]).is_none());
        assert!(minimized_by_fluo.minimize(&[pid]).is_err());
        assert!(minimized_by_fluo.control_target(&[pid]) == Some(large));
        assert!(auxiliary.visible());
        assert!(picker.control_target(&[pid]) == Some(auxiliary));
        // A foreground helper can have the same PID as the minimized game.
        // Only a known main window should veto the foreground clock.
        assert!(!picker.primary_minimized(&[pid]));
        let both = picker.list(&[pid]);
        let main = both.rows.iter().position(|row| row.minimized).unwrap();
        assert!(picker.choose(&[pid], both.revision, Some(main)).unwrap());
        assert!(picker.primary_minimized(&[pid]));
        assert!(!picker.primary_minimized(&[]));
        assert!(picker.target(&[pid]).is_none());
        assert!(!picker.expire(&[pid]));
        assert!(picker.control_target(&[pid]) == Some(large));
        let both = picker.list(&[pid]);
        assert!(picker.choose(&[pid], both.revision, None).unwrap());
        assert!(!picker.primary_minimized(&[pid]));
        unsafe {
            ShowWindow(auxiliary.handle as _, SW_SHOWMINNOACTIVE);
        }
        // Without an explicit selection or a previous minimize by Fluo,
        // never guess which of two minimized windows should be closed.
        assert!(picker.control_target(&[pid]).is_none());
        let minimized = picker.list(&[pid]);
        assert_eq!(minimized.rows.len(), 2);
        assert!(minimized.rows.iter().all(|row| row.minimized));
        assert!(picker.choose(&[pid], minimized.revision, Some(0)).unwrap());
        let pinned = picker.pinned().unwrap();
        assert!(picker.control_target(&[pid]) == Some(pinned));
        assert!(pinned.capture().is_err());
        let again = picker.list(&[pid]);
        assert_eq!(again.selected, Some(0));
        assert!(picker.choose(&[pid], again.revision, None).unwrap());
        assert!(picker.control_target(&[pid]).is_none());
        unsafe {
            DestroyWindow(auxiliary.handle as _);
            DestroyWindow(large.handle as _);
        }
        assert!(picker.control_target(&[pid]).is_none());
    }
    #[test]
    fn only_a_tracked_window_can_be_used_and_hidden_and_minimized_targets_are_not_captured() {
        // This built-in STATIC class belongs to the test process and never appears on-screen.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("test"),
                WS_POPUP | 6,
                -30000,
                -30000,
                137,
                93,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let target = Window {
            handle: hwnd as isize,
            pid: std::process::id(),
        };
        assert!(target.matches());
        assert!(!Window { pid: 1, ..target }.matches());
        assert!(target.capture().is_err());
        // A hidden STATIC does not paint. Show it off the virtual desktop without focus.
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let frame = target.capture().unwrap();
        assert_eq!((frame.width, frame.height), (137, 93));
        assert!(frame.rgb.as_chunks::<3>().0.contains(&[255, 255, 255]));
        unsafe {
            ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
        }
        assert!(target.capture().is_err());
        unsafe {
            DestroyWindow(hwnd);
        }
        assert!(!target.matches());
        assert!(target.capture().is_err());
    }
    #[test]
    fn shortcut_conflicts_do_not_steal_an_existing_registration_and_cleanup_restores_it() {
        let mut prefs = Controls::default();
        for chord in prefs.keys.values_mut() {
            chord.enabled = false
        }
        let chord = Chord {
            key: 135,
            modifiers: 7,
            enabled: true,
        };
        prefs.keys.insert(Action::Screenshot, chord);
        let mut first = Bindings::default();
        let mut second = Bindings::default();
        assert!(first.update(&prefs).is_empty());
        assert_eq!(first.registered.len(), 1);
        assert!(first.update(&prefs).is_empty());
        assert_eq!(second.update(&prefs), vec![Action::Screenshot]);
        assert!(second.registered.is_empty());
        drop(first);
        assert!(second.update(&prefs).is_empty());
        assert_eq!(second.registered.len(), 1);
        let id = second.registered[0].0;
        assert_eq!(second.action(id, 7 | (135 << 16)), Some(Action::Screenshot));
        assert_eq!(second.action(id, 3 | (83 << 16)), None);
        second.clear();
        assert_eq!(second.action(id, 7 | (135 << 16)), None);
    }
    #[test]
    fn priority_follows_focus_then_last_started_and_never_targets_unknown_processes() {
        let mut items = Vec::new();
        assert!(selected(&items, Some(123)).is_none());
        for (game, pid) in [(1, 100), (2, 200)] {
            items.push(Session {
                game,
                picker: Default::default(),
                pids: vec![pid, pid + 1],
                live: Err("test".into()),
                auto_pending: false,
                controls: Controls::default(),
                bar: Default::default(),
                close: Default::default(),
            });
        }
        assert_eq!(selected(&items, Some(101)).unwrap().game, 1);
        assert_eq!(selected(&items, Some(99)).unwrap().game, 2);
        items[1].pids.clear();
        assert_eq!(selected(&items, None).unwrap().game, 1);
        assert!(target(&[]).is_none());
    }
}
