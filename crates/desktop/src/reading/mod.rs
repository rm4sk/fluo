//! One set of locally approved sources per running preview. Nothing is
//! started at app startup. Each update is routed to a single live session.
use crate::describe;
use fluo_core::{
    Settings,
    reading::{Counter, Reading, Update},
    tracking::Clock,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
mod sockets;
pub(crate) use sockets::validate;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Hub {
    service: Mutex<Option<Arc<Input>>>,
}

struct Input {
    prefs: Reading,
    epoch: Instant,
    stopped: AtomicBool,
    failed: AtomicBool,
    connected: AtomicBool,
    clients: AtomicUsize,
    routing: Mutex<Routing>,
}
#[derive(Default)]
struct Routing {
    counter: Counter,
    games: BTreeMap<i64, Target>,
}
struct Target {
    exe: String,
    folder: String,
    foreground: bool,
    alive: bool,
    pending: Vec<Update>,
}
impl Target {
    // A VN can start in bin/ and send text from an engine in another
    // subdirectory. Prefer the most specific library root for nested games.
    fn rank(&self, path: Option<&str>) -> (bool, usize, bool, bool) {
        let Some(path) = path else {
            return (false, 0, false, self.foreground);
        };
        let depth = if path.starts_with(&self.folder) {
            self.folder.len()
        } else {
            0
        };
        (
            path == self.exe,
            depth,
            path.rsplit('\\').next() == self.exe.rsplit('\\').next(),
            self.foreground,
        )
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Status {
    pub enabled: bool,
    pub failed: bool,
    pub connected: bool,
    pub clients: usize,
}

#[derive(Default)]
struct ClipboardSequence(u32);

impl ClipboardSequence {
    fn poll(&mut self, sequence: u32, read: impl FnOnce() -> Option<String>) -> Option<String> {
        if sequence == 0 || sequence == self.0 {
            return None;
        }
        self.0 = sequence;
        read()
    }
}

impl Input {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    fn start(prefs: Reading) -> Arc<Self> {
        let input = Arc::new(Self {
            prefs,
            epoch: Instant::now(),
            stopped: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            connected: AtomicBool::new(false),
            clients: AtomicUsize::new(0),
            routing: Mutex::default(),
        });
        if input.prefs.server {
            sockets::listen(&input);
        }
        if input.prefs.client {
            sockets::connect(&input);
        }
        if input.prefs.clipboard {
            let mut cursor = ClipboardSequence(crate::windows::clipboard_sequence());
            let source = Arc::clone(&input);
            thread::spawn(move || {
                while !source.stopped() {
                    if let Some(line) = cursor.poll(crate::windows::clipboard_sequence(), || {
                        let playing = source.routing.lock().ok()?.games.values().any(|g| g.alive);
                        if playing && !source.stopped() {
                            crate::windows::clipboard_text()
                        } else {
                            None
                        }
                    }) {
                        source.receive(&line, true);
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            });
        }
        input
    }
    fn receive(&self, text: &str, clipboard: bool) {
        let Ok(mut state) = self.routing.lock() else {
            return;
        };
        if self.stopped() || !state.games.values().any(|g| g.alive) {
            return;
        }
        let now = self.epoch.elapsed();
        let event = if clipboard {
            state.counter.clipboard(text, self.prefs.ignore, now)
        } else {
            state.counter.socket(text, self.prefs.ignore, now)
        };
        let Some(mut item) = event else {
            return;
        };
        let path = item.process.take().map(|path| normalized(path.trim()));
        let target = state
            .games
            .values_mut()
            .filter(|g| g.alive)
            .max_by_key(|g| g.rank(path.as_deref()));
        if let Some(game) = target
            && game.pending.len() < 256
        {
            game.pending.push(item);
        }
    }
}

fn normalized(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

pub struct Subscription<'a> {
    hub: &'a Hub,
    id: i64,
    input: Arc<Input>,
}
impl Hub {
    pub fn join<'a>(
        &'a self,
        root: &Path,
        id: i64,
        folder: &str,
        exe: &Path,
    ) -> Option<Subscription<'a>> {
        let mut service = self.service.lock().ok()?;
        let prefs = Settings::load(root).ok()?.local_reading(root)?;
        validate(&prefs).ok()?;
        let target = Target {
            exe: normalized(exe.to_str()?),
            folder: format!("{}\\", normalized(folder).trim_end_matches('\\')),
            foreground: false,
            alive: true,
            pending: Vec::new(),
        };
        let input = service.get_or_insert_with(|| Input::start(prefs));
        input.routing.lock().ok()?.games.insert(id, target);
        Some(Subscription {
            hub: self,
            id,
            input: input.clone(),
        })
    }
    pub fn disable(&self, root: &Path) -> Result<(), String> {
        let mut service = self.service.lock().map_err(describe)?;
        if let Some(old) = service.take() {
            old.stopped.store(true, Ordering::Release);
        }
        let mut doc = Settings::load(root).map_err(describe)?;
        let mut p = doc.reading();
        p.mode = false;
        p.classic = false;
        doc.save_reading(root, &p).map_err(describe)
    }
}
impl Subscription<'_> {
    pub fn configure(&self, clock: &mut Clock) {
        if self.input.prefs.mode {
            clock.enable_reading(self.input.prefs.afk);
        }
    }
    fn status(&self) -> Status {
        if self.input.stopped() {
            return Status::default();
        }
        Status {
            enabled: true,
            failed: self.input.failed.load(Ordering::Relaxed),
            connected: self.input.connected.load(Ordering::Relaxed),
            clients: self.input.clients.load(Ordering::Relaxed),
        }
    }
    pub fn sample(
        &self,
        now: Duration,
        alive: bool,
        foreground: bool,
        clock: &mut Clock,
    ) -> Status {
        let status = self.status();
        if !status.enabled {
            clock.disable_reading(now);
            return status;
        }
        if let Ok(mut routing) = self.input.routing.lock()
            && let Some(game) = routing.games.get_mut(&self.id)
        {
            game.alive = alive;
            game.foreground = foreground;
            for event in game.pending.drain(..) {
                clock.record(now, &event);
            }
        }
        status
    }
}
impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        if let Ok(mut service) = self.hub.service.lock()
            && let Ok(mut routing) = self.input.routing.lock()
        {
            routing.games.remove(&self.id);
            if routing.games.is_empty() {
                self.input.stopped.store(true, Ordering::Release);
                if service
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &self.input))
                {
                    service.take();
                }
            }
        }
    }
}
