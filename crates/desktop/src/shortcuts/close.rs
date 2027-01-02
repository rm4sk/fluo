//! A close request always starts with WM_CLOSE. Only a child we launched
//! directly can be force-closed, and only through its original owned handle.
use super::{Preview, Session, window::Window};
use crate::{profile, windows::DirectGame};
use fluo_core::Settings;
use std::{
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW, PostMessageW, WM_CLOSE,
};

const FAILED: &str = "Игра не приняла запрос на закрытие";
const DELAY: Duration = Duration::from_secs(6);

#[derive(Clone, Default)]
pub(super) struct Controller {
    child: Option<DirectGame>,
    pending: Arc<AtomicBool>,
}

struct Ticket(Arc<AtomicBool>);
impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Controller {
    pub fn new(child: Option<DirectGame>) -> Self {
        Self {
            child,
            ..Self::default()
        }
    }

    fn reserve(&self) -> Option<Ticket> {
        (!self.pending.swap(true, Ordering::AcqRel)).then(|| Ticket(self.pending.clone()))
    }
}

fn confirm(app: &Preview, game: i64) -> bool {
    let language = profile::startup_language(&app.root);
    let text = language.tr("Проверьте, не ждёт ли игра подтверждения выхода или сохранения. Завершить игру принудительно? Несохранённые данные будут потеряны.");
    let prompt = text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut title = language.tr("Игра не закрылась").to_owned();
    if let Ok(opts) = fluo_core::Library::inspect(&app.root).and_then(|db| db.launch_options(game))
        && let Some(file) = std::path::Path::new(&opts.exe).file_name()
    {
        title.push_str(" · ");
        title.push_str(&file.to_string_lossy());
    }
    let title = title.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: unowned native dialog on the worker, with live NUL-terminated
    // buffers and No selected by default. A failed dialog is a refusal.
    unsafe {
        MessageBoxW(
            null_mut(),
            prompt.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}

fn after_grace(
    child: &DirectGame,
    target: u32,
    current: impl Fn() -> bool,
    approve: impl FnOnce() -> bool,
) -> std::io::Result<()> {
    if child.id() == target && current() && child.alive()? && approve() && current() {
        child.finish()?;
    }
    Ok(())
}

pub(super) fn request(owner: &Arc<Preview>, s: &Session, window: Window) -> Result<(), String> {
    let Some(ticket) = s.close.reserve() else {
        return Ok(());
    };
    let game = s.game;
    let active = owner.shortcuts.sessions.lock().map_err(crate::describe)?;
    if !active.iter().any(|entry| {
        Arc::ptr_eq(&entry.close.pending, &ticket.0) && entry.pids.contains(&window.pid)
    }) || !window.matches()
    {
        return Err(FAILED.into());
    }
    // SAFETY: this is the tracked window, validated immediately before sending.
    // The message contains no pointers and never waits on the game thread.
    if unsafe { PostMessageW(window.handle as _, WM_CLOSE, 0, 0) } == 0 {
        return Err(FAILED.into());
    }
    drop(active);
    owner.shortcuts.scaler.stop(game);
    let Some(child) = s.close.child.clone().filter(|c| c.id() == window.pid) else {
        return Ok(());
    };
    let weak = Arc::downgrade(owner);
    thread::Builder::new()
        .name("fluo-close-game".into())
        .spawn(move || {
            thread::sleep(DELAY);
            let Some(app) = weak.upgrade() else { return };
            let current = || {
                app.shortcuts.sessions.lock().is_ok_and(|entries| {
                    entries.iter().any(|s| {
                        Arc::ptr_eq(&s.close.pending, &ticket.0) && s.pids.contains(&child.id())
                    })
                })
            };
            let approve = || {
                // A missing or unreadable preference can never turn off confirmation.
                if Settings::load(&app.root)
                    .is_ok_and(|settings| !settings.tracking().confirm_force_kill)
                {
                    return true;
                }
                if confirm(&app, game) {
                    return true;
                }
                if current() && window.matches() {
                    let _ = window.show(true);
                }
                false
            };
            if after_grace(&child, window.pid, current, approve).is_err() && current() {
                app.shortcuts
                    .report(game, "Не удалось завершить игру".into(), false);
            }
        })
        .map_err(crate::describe)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    #[test]
    fn close_is_single_flight_only_for_the_same_session() {
        let c = Controller::default();
        let other = Controller::default();
        let first = c.reserve().unwrap();
        assert!(c.clone().reserve().is_none());
        assert!(other.reserve().is_some());
        drop(first);
        assert!(c.reserve().is_some());
    }

    fn fixture() -> DirectGame {
        let path = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/sort.exe");
        let child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        DirectGame::new(child)
    }

    #[test]
    fn stale_or_declined_requests_cannot_end_even_the_test_child() {
        let child = fixture();
        let pid = child.id();
        after_grace(&child, 0, || true, || panic!("wrong process")).unwrap();
        after_grace(&child, pid, || false, || panic!("stale session")).unwrap();
        after_grace(&child, pid, || true, || false).unwrap();
        let active = Cell::new(true);
        after_grace(
            &child,
            pid,
            || active.get(),
            || {
                active.set(false);
                true
            },
        )
        .unwrap();
        assert!(child.alive().unwrap());
        let other = fixture();
        after_grace(&child, pid, || true, || true).unwrap();
        for _ in 0..100 {
            if !child.alive().unwrap() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!child.alive().unwrap());
        after_grace(&child, pid, || true, || panic!("already closed")).unwrap();
        assert!(other.alive().unwrap());
        other.finish().unwrap();
    }
}
