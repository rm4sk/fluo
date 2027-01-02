//! Like Fluo 1.7.1, remember the main window in logical pixels, never the desktop position.
use crate::{Preview, language::Language, profile};
use fluo_core::Settings;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Manager, Window, WindowEvent};

#[derive(Debug, PartialEq)]
struct Placement {
    width: f64,
    height: f64,
    maximized: bool,
}
type Size = (f64, f64);

fn load(doc: &serde_json::Value, default: Size, (min, max): (Size, Size)) -> Placement {
    Placement {
        width: doc["WindowWidth"]
            .as_f64()
            .unwrap_or(default.0)
            .clamp(min.0, max.0.max(min.0)),
        height: doc["WindowHeight"]
            .as_f64()
            .unwrap_or(default.1)
            .clamp(min.1, max.1.max(min.1)),
        maximized: doc["WindowMaximized"].as_bool().unwrap_or(false),
    }
}

pub fn initial(app: &tauri::App, root: &Path) -> tauri::utils::config::WindowConfig {
    let mut config = app.config().app.windows[0].clone();
    let default = (config.width, config.height);
    let minimum = (
        config.min_width.unwrap_or(1.0),
        config.min_height.unwrap_or(1.0),
    );
    let available = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|monitor| {
            let size = monitor
                .work_area()
                .size
                .to_logical::<f64>(monitor.scale_factor());
            (size.width, size.height)
        })
        .unwrap_or(default);
    // A read-only preview is safe here, even if the database needs recovery.
    let values = profile::startup_document(root).unwrap_or_default();
    let saved = load(&values, default, (minimum, available));
    config.width = saved.width;
    config.height = saved.height;
    config.maximized = saved.maximized;
    config
}

enum State {
    Normal(f64, f64),
    Maximized,
    Minimized,
}

fn persist(root: &Path, state: State) -> fluo_core::Result<()> {
    let normal = match state {
        State::Minimized => return Ok(()),
        State::Maximized => None,
        State::Normal(w, h) => Some((w, h)),
    };
    Settings::load(root)?.save_main_window(root, normal)
}

fn current(window: &Window) -> tauri::Result<State> {
    if window.is_minimized()? {
        return Ok(State::Minimized);
    }
    if window.is_maximized()? {
        return Ok(State::Maximized);
    }
    let size = window
        .inner_size()?
        .to_logical::<f64>(window.scale_factor()?);
    Ok(State::Normal(size.width, size.height))
}

// The webview owns the drafts. Only the presence of edits crosses into the
// native close handler, which also handles Alt+F4 and the taskbar close button.
#[derive(Default)]
pub(crate) struct UnsavedEdits(AtomicBool);

#[tauri::command]
pub(crate) fn mark_unsaved_edits(state: tauri::State<'_, UnsavedEdits>, pending: bool) {
    state.0.store(pending, Ordering::Relaxed);
}

fn exit_prompt(language: Language, playing: bool, unsaved: bool) -> Option<(&'static str, String)> {
    let question = if playing {
        language.tr(
            "Закрыть Fluo? Игра продолжит работать. Оверлей и масштабирование отключатся. При следующем запуске Fluo попробует продолжить учёт времени, если игра ещё открыта.",
        )
    } else {
        language.tr("Закрыть Fluo без сохранения?")
    };
    if unsaved {
        let warning =
            language.tr("Несохранённые правки в карточках игр и заметках VNDB будут потеряны.");
        Some((
            language.tr("Несохранённые изменения"),
            format!("{warning}\n\n{question}"),
        ))
    } else if playing {
        Some((language.tr("Игра ещё запущена"), question.to_owned()))
    } else {
        None
    }
}

fn confirm_exit(window: &Window, owner: &Preview) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
    };
    let playing = owner.shortcuts.has_sessions()
        || !owner.resumable_games().is_ok_and(|games| games.is_empty());
    let unsaved = window.state::<UnsavedEdits>().0.load(Ordering::Relaxed);
    if !playing && !unsaved {
        return true;
    }
    let Ok(parent) = window.hwnd() else {
        return false;
    };
    let language = profile::startup_language(&owner.root);
    let Some((title, prompt)) = exit_prompt(language, playing, unsaved) else {
        return true;
    };
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let title = wide(title);
    let prompt = wide(&prompt);
    // SAFETY: this is the main window's close event on the UI thread.
    // The UTF-16 buffers live for the entire synchronous call. Default to No.
    unsafe {
        MessageBoxW(
            parent.0,
            prompt.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}

// Tauri dispatches the main window events and the WebView2 callback on
// the UI thread. Only cache successful requests, so a failed restore retries.
#[derive(Default)]
pub struct WebviewMemory(AtomicBool);

impl WebviewMemory {
    fn needs_change(&self, minimized: bool) -> bool {
        self.0.load(Ordering::Relaxed) != minimized
    }

    fn update(&self, minimized: bool, request: impl FnOnce(bool) -> bool) {
        if self.needs_change(minimized) && request(minimized) {
            self.0.store(minimized, Ordering::Relaxed);
        }
    }
}

fn update_memory(window: &Window) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows::core::Interface;

    let memory = window.state::<WebviewMemory>();
    let Ok(minimized) = window.is_minimized() else {
        return;
    };
    if !memory.needs_change(minimized) {
        return;
    }
    let Some(webview) = window.get_webview_window("main") else {
        return;
    };
    let window = window.clone();
    let _ = webview.with_webview(move |platform| {
        // A quick restore may have overtaken the original resize.
        let Ok(minimized) = window.is_minimized() else {
            return;
        };
        window.state::<WebviewMemory>().update(minimized, |low| {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            // SAFETY: the live controller and COM pointers stay on their UI
            // thread. Older runtimes can reject the optional v19 interface.
            unsafe {
                platform
                    .controller()
                    .CoreWebView2()
                    .and_then(|core| core.cast::<ICoreWebView2_19>())
                    .and_then(|view| view.SetMemoryUsageTargetLevel(level))
                    .is_ok()
            }
        });
    });
}

pub fn on_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    if matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(true)) {
        update_memory(window);
    }
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let Some(owner) = window.try_state::<std::sync::Arc<Preview>>() else {
        return;
    };
    if !confirm_exit(window, &owner) {
        api.prevent_close();
        return;
    }
    // Persisting geometry is best effort. Never replace a busy or invalid profile on exit.
    if let Ok(_guard) = owner.read()
        && let Ok(state) = current(window)
    {
        let _ = persist(&owner.root, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn closing_warns_about_drafts_and_running_games_in_one_question() {
        for language in [
            Language::Russian,
            Language::English,
            Language::Ukrainian,
            Language::Japanese,
        ] {
            assert!(exit_prompt(language, false, false).is_none());
            let (draft_title, draft) = exit_prompt(language, false, true).unwrap();
            let (game_title, game) = exit_prompt(language, true, false).unwrap();
            let (both_title, both) = exit_prompt(language, true, true).unwrap();
            assert_eq!(both_title, draft_title);
            assert_ne!(draft_title, game_title);
            assert!(both.contains(&game));
            assert!(both.contains(draft.lines().next().unwrap()));
            if language != Language::Russian {
                assert_ne!(draft_title, "Несохранённые изменения");
                assert!(!both.contains("правки"));
            }
        }
    }

    #[test]
    fn memory_budget_changes_only_on_successful_transitions() {
        let memory = WebviewMemory::default();
        let mut requests = Vec::new();
        for (minimized, success) in [
            (false, true),
            (true, false),
            (true, true),
            (true, true),
            (false, false),
            (false, true),
            (false, true),
        ] {
            memory.update(minimized, |low| {
                requests.push(low);
                success
            });
        }
        assert_eq!(requests, [true, true, false, false]);
    }

    #[test]
    fn restores_logical_settings_with_limits_for_the_current_work_area() {
        let limits = ((860.0, 560.0), (1280.0, 680.0));
        let p = load(
            &json!({"WindowWidth":1700,"WindowHeight":200,"WindowMaximized":true}),
            (1400.0, 860.0),
            limits,
        );
        assert_eq!(
            p,
            Placement {
                width: 1280.0,
                height: 560.0,
                maximized: true
            }
        );
        let p = load(
            &json!({"WindowWidth":"800","WindowHeight":null,"WindowMaximized":"false"}),
            (1220.0, 780.0),
            limits,
        );
        assert_eq!(
            p,
            Placement {
                width: 1220.0,
                height: 680.0,
                maximized: false
            }
        );
        let p = load(
            &json!({"WindowWidth":920.5,"WindowHeight":625.75}),
            (1400.0, 860.0),
            limits,
        );
        assert_eq!((p.width, p.height), (920.5, 625.75));
        let p = load(
            &json!({}),
            (1400.0, 860.0),
            ((860.0, 560.0), (800.0, 510.0)),
        );
        assert_eq!((p.width, p.height), (860.0, 560.0));
    }

    #[test]
    fn closing_maximized_or_minimized_does_not_replace_the_normal_window_size() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        let path = root.join("settings.json");
        let read =
            || serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        fs::write(&path, br#"{"Theme":"Lagoon","FutureKey":{"keep":true}}"#).unwrap();
        persist(root, State::Normal(1173.5, 671.0)).unwrap();
        let saved = read();
        assert_eq!(saved["WindowWidth"], 1173.5);
        assert_eq!(saved["WindowHeight"], 671.0);
        assert_eq!(saved["WindowMaximized"], false);
        persist(root, State::Maximized).unwrap();
        let mut maximized = saved;
        maximized["WindowMaximized"] = json!(true);
        assert_eq!(read(), maximized);
        persist(root, State::Minimized).unwrap();
        assert_eq!(read(), maximized);
        assert_eq!(read()["FutureKey"]["keep"], true);
        assert_eq!(read()["Theme"], "Lagoon");
        assert!(persist(root, State::Normal(f64::NAN, 0.0)).is_err());
        assert_eq!(read(), maximized);
    }
}
