//! One worker owns the helper and all pipe I/O. No HWND, PID or path crosses the WebView boundary.
use super::{Session, window::Window};
use crate::describe;
use fluo_core::{capture::Frame, scaling::Options};
use fluo_upscale::{Client, Command, Event, Rect, SessionInfo, Start, Update};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use tauri::ipc::Channel;

fn start_settings(o: &Options) -> fluo_upscale::Settings {
    fluo_upscale::Settings {
        algorithm: o.algorithm.clone(),
        sharpness: o.sharpness,
        scale_mode: o.scale_mode.clone(),
        capture_method: o.capture_method.clone(),
        draw_cursor: o.draw_cursor,
        cursor_capture: o.cursor_capture,
        adjust_cursor_speed: o.adjust_cursor_speed,
        vsync: o.v_sync,
        target_width: o.target_width,
        target_height: o.target_height,
        friendly_pids: vec![],
    }
}
fn change(old: &Options, new: &Options, hwnd: i64) -> Option<Command> {
    let a = start_settings(old);
    let b = start_settings(new);
    if a == b {
        return None;
    }
    if a.capture_method != b.capture_method
        || a.draw_cursor != b.draw_cursor
        || a.cursor_capture != b.cursor_capture
        || a.adjust_cursor_speed != b.adjust_cursor_speed
        || a.vsync != b.vsync
    {
        Some(Command::Start(Start { hwnd, settings: b }))
    } else {
        Some(Command::Update(Update {
            algorithm: Some(b.algorithm),
            sharpness: Some(b.sharpness),
            scale_mode: Some(b.scale_mode),
            target_width: Some(b.target_width),
            target_height: Some(b.target_height),
        }))
    }
}

#[derive(Clone, Default)]
pub(super) struct Status {
    info: Option<SessionInfo>,
    paused: bool,
    pub rates: Option<[u32; 3]>,
}
impl Status {
    pub fn bounds(&self) -> Option<[i32; 4]> {
        let i = self.info.as_ref()?;
        (!self.paused).then(|| {
            [
                i.monitor_x,
                i.monitor_y,
                i.monitor_x + i.monitor_width as i32,
                i.monitor_y + i.monitor_height as i32,
            ]
        })
    }
    fn apply(&mut self, event: &Event) {
        match event {
            Event::Started(info) => {
                *self = Self {
                    info: Some(info.clone()),
                    ..Self::default()
                }
            }
            Event::Stats {
                capture_fps,
                present_fps,
                monitor_hz,
                ..
            } if !self.paused => {
                self.rates =
                    Some([*capture_fps, *present_fps, *monitor_hz].map(|v| v.round() as u32));
            }
            Event::Paused { .. } => {
                self.paused = true;
                self.rates = None;
            }
            Event::Resumed => self.paused = false,
            Event::Stopped { .. } => *self = Self::default(),
            _ => {}
        }
    }
}
struct Shared {
    options: Options,
    status: Status,
    panel: Option<Rect>,
}
struct Request {
    path: String,
    reply: SyncSender<bool>,
}
struct Job {
    game: i64,
    window: Window,
    state: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    shots: SyncSender<Request>,
    thread: JoinHandle<()>,
}
impl Job {
    fn running(&self, game: i64) -> bool {
        game == self.game && !self.thread.is_finished() && !self.stop.load(Ordering::Acquire)
    }
}
#[derive(Default)]
pub(super) struct Controller(Mutex<Option<Job>>);
impl Controller {
    fn with<R>(&self, game: i64, f: impl FnOnce(&mut Shared) -> R) -> Option<R> {
        let guard = self.0.lock().ok()?;
        let job = guard.as_ref().filter(|j| j.running(game))?;
        let mut state = job.state.lock().ok()?;
        Some(f(&mut state))
    }
    pub fn status(&self, game: i64) -> Option<Status> {
        self.with(game, |s| s.status.clone())
    }
    pub fn configure(&self, game: i64, options: &Options) {
        self.with(game, |s| s.options = options.clone());
    }
    pub fn exclude(&self, panel: Option<(i64, [i32; 4])>) {
        if let Ok(guard) = self.0.lock()
            && let Some(job) = guard.as_ref()
            && let Ok(mut state) = job.state.lock()
        {
            state.panel = panel
                .filter(|(game, _)| job.game == *game)
                .map(|(_, [x, y, w, h])| Rect {
                    x,
                    y,
                    w: w as u32,
                    h: h as u32,
                });
        }
    }
    pub fn stop(&self, game: i64) -> bool {
        if let Ok(guard) = self.0.lock()
            && let Some(job) = guard.as_ref().filter(|j| j.running(game))
        {
            job.stop.store(true, Ordering::Release);
            return true;
        }
        false
    }
    pub fn shutdown(&self) {
        if let Some(job) = self.0.lock().ok().and_then(|mut slot| slot.take()) {
            job.stop.store(true, Ordering::Release);
            let _ = job.thread.join();
        }
    }
    pub fn shot(&self, game: i64, window: Window) -> Option<Frame> {
        let shots = {
            let guard = self.0.lock().ok()?;
            let job = guard
                .as_ref()
                .filter(|j| j.running(game) && j.window == window)?;
            job.shots.clone()
        };
        let dir = tempfile::tempdir().ok()?;
        let png = dir.path().join("frame.png");
        let (reply, rx) = mpsc::sync_channel(1);
        shots
            .try_send(Request {
                path: png.to_str()?.into(),
                reply,
            })
            .ok()?;
        if rx.recv_timeout(Duration::from_secs(6)).ok()? {
            Frame::from_png(&png).ok()
        } else {
            None
        }
    }

    pub fn begin(
        &self,
        s: &Session,
        window: Window,
        channel: Channel<Value>,
    ) -> Result<(), String> {
        let bin = std::env::current_exe().map_err(describe)?;
        let dir = bin.parent().ok_or("Недоступен каталог Fluo")?;
        let helper = dir.join("Upscaler/Fluo.Upscaler.exe");
        #[cfg(debug_assertions)]
        let helper = if helper.is_file() {
            helper
        } else {
            dir.join("fluo-upscaler.exe")
        };
        if !helper.is_file() {
            return Err("Нет модуля Upscaler. Распакуйте Fluo со всеми папками.".into());
        }
        let cache = dir.join("ShaderCache");
        let options = s.live.as_ref().map_err(Clone::clone)?.options.clone();
        if !s.pids.contains(&window.pid) || !window.matches() {
            return Err("Игра уже закрыта".into());
        }
        self.spawn(s.game, window, options, channel, helper, cache)
    }

    fn spawn(
        &self,
        game: i64,
        window: Window,
        options: Options,
        channel: Channel<Value>,
        helper: PathBuf,
        cache: PathBuf,
    ) -> Result<(), String> {
        let mut guard = self.0.lock().map_err(describe)?;
        if let Some(old) = guard.as_ref()
            && !old.thread.is_finished()
        {
            return Err(if old.game == game {
                "Дождитесь остановки масштабирования"
            } else {
                "Масштабирование уже работает для другой игры"
            }
            .into());
        }
        let state = Arc::new(Mutex::new(Shared {
            options,
            status: Status::default(),
            panel: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (shots, requests) = mpsc::sync_channel(1);
        let worker = Worker {
            window,
            state: state.clone(),
            stop: stop.clone(),
            channel,
            requests,
        };
        let thread = thread::Builder::new()
            .name("fluo-scale".into())
            .spawn(move || {
                let result = worker.run(&helper, &cache);
                let _ = worker
                    .channel
                    .send(json!({"kind":"scaling","active":false,"error":result.err()}));
            })
            .map_err(describe)?;
        *guard = Some(Job {
            game,
            window,
            state,
            stop,
            shots,
            thread,
        });
        Ok(())
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.shutdown();
    }
}
struct Worker {
    window: Window,
    state: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    channel: Channel<Value>,
    requests: mpsc::Receiver<Request>,
}

const LIMIT: Duration = Duration::from_secs(5);
impl Worker {
    fn events(&self, events: impl IntoIterator<Item = Event>) -> Result<bool, String> {
        let mut last = None;
        let mut stopped = false;
        for event in events {
            let mut s = self.state.lock().map_err(describe)?;
            s.status.apply(&event);
            match event {
                Event::Error { message, .. } => return Err(message),
                Event::Stopped { reason } => {
                    if reason == "sourceTooLarge" {
                        return Err("Размер окна больше области вывода".into());
                    }
                    stopped = true;
                }
                Event::Started(_) | Event::Resumed | Event::Paused { .. } => {
                    stopped = false;
                    last = Some(
                        json!({"kind":"scaling","active":true,"paused":s.status.paused,"info":s.status.info}),
                    );
                }
                _ => {}
            }
        }
        if !stopped && let Some(message) = last {
            let _ = self.channel.send(message);
        }
        Ok(!stopped)
    }
    fn run(&self, helper: &Path, cache: &Path) -> Result<(), String> {
        let mut client = Client::launch_with_cache(helper, Duration::from_secs(15), Some(cache))
            .map_err(describe)?;
        let result = self.render(&mut client);
        let _ = client.shutdown(Duration::from_secs(2));
        result
    }
    fn render(&self, client: &mut Client) -> Result<(), String> {
        let hwnd = self.window.handle as i64;
        let mut current = None;
        let mut exclusion = None;
        while !self.stop.load(Ordering::Acquire) && self.window.matches() {
            let (options, panel) = {
                let s = self.state.lock().map_err(describe)?;
                (s.options.clone(), s.panel.clone())
            };
            let command = match &current {
                None => Some(Command::Start(Start {
                    hwnd,
                    settings: start_settings(&options),
                })),
                Some(old) => change(old, &options, hwnd),
            };
            if let Some(cmd) = command
                && !self.events(client.exchange(&cmd, LIMIT).map_err(describe)?)?
            {
                break;
            }
            current = Some(options);
            if panel != exclusion {
                let cmd = Command::SetExclusionRects {
                    rects: panel.clone().into_iter().collect(),
                };
                if !self.events(client.exchange(&cmd, LIMIT).map_err(describe)?)? {
                    break;
                }
                exclusion = panel;
            }
            while let Some(event) = client.poll().map_err(describe)? {
                if !self.events([event])? {
                    return Ok(());
                }
            }
            match self.requests.recv_timeout(Duration::from_millis(32)) {
                Ok(Request { path, reply }) => {
                    let events = client
                        .exchange(&Command::Screenshot { path: path.clone() }, LIMIT)
                        .map_err(describe)?;
                    let saved = events
                        .iter()
                        .any(|e| matches!(e,Event::Screenshot{path:p,ok:true,..} if p==&path));
                    let _ = reply.send(saved);
                    if !self.events(events)? {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the isolated FluoIPCFixture desktop, helper beside test binary and D3D11"]
    fn tracked_launcher_session_controls_renderer_and_gallery() {
        use crate::{Preview, shortcuts::act};
        use fluo_core::{
            Library, Settings, capture::Source, controls::Action, scaling::Destination,
        };
        use windows_sys::{
            Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId},
            core::w,
        };
        let mut pid = 0;
        // SAFETY: this test is run only on a private desktop with the named synthetic fixture.
        let handle = unsafe {
            let h = FindWindowW(w!("FluoIPCFixture"), w!("FluoIPCFixture"));
            assert!(!h.is_null());
            GetWindowThreadProcessId(h, &mut pid);
            h as isize
        };
        let window = Window { handle, pid };
        let temp = tempfile::tempdir().unwrap();
        let app = Arc::new(Preview::open(temp.path().join("PreviewData")).unwrap());
        let root = &app.root;
        let mut db = Library::open(root).unwrap();
        let game = db.add_game("Fixture", r"Z:\Fake", "test.exe").unwrap();
        let mut prefs = Settings::load(root).unwrap();
        let mut shots = prefs.capture();
        shots.sound = false;
        prefs.save_capture(root, &shots).unwrap();
        let mut o = Options {
            auto_start: true,
            algorithm: "nearest".into(),
            scale_mode: "stretch".into(),
            target_width: 768,
            target_height: 430,
            capture_method: "gdi".into(),
            cursor_capture: false,
            draw_cursor: false,
            adjust_cursor_speed: false,
            ..Options::default()
        };
        db.save_scaling(1, &o, Destination::Edit).unwrap();
        let hub = &app.shortcuts;
        hub.began(root, game, Channel::new(|_| Ok(())), None);
        hub.sample(game, vec![pid]);
        let wait = |ok: &dyn Fn() -> bool| {
            let start = std::time::Instant::now();
            while !ok() {
                assert!(
                    start.elapsed() < Duration::from_secs(12),
                    "timed out waiting for fixture"
                );
                thread::sleep(Duration::from_millis(80));
            }
        };
        let current = |width| {
            hub.scaler
                .status(game)
                .and_then(|s| s.info)
                .is_some_and(|i| i.dst_width == width)
        };
        wait(&|| current(768));
        assert!(hub.scaler.shot(game + 1, window).is_none());
        hub.scaler.exclude(Some((game, [0, 0, 180, 60])));
        o.target_width = 640;
        o.target_height = 360;
        o.algorithm = "bilinear".into();
        db.save_scaling(1, &o, Destination::Edit).unwrap();
        hub.refresh(root).unwrap();
        wait(&|| current(640));
        wait(&|| {
            hub.scaler.shot(game, window).is_some_and(|f| {
                f.width == 640
                    && f.height == 360
                    && f.rgb.as_chunks::<3>().0.iter().all(|p| *p == [28, 92, 181])
            })
        });
        let session = hub.active().unwrap();
        act(&app, session.clone(), Action::Screenshot, Source::Overlay).unwrap();
        wait(&|| !hub.busy.load(Ordering::Acquire));
        let stored = db.screenshots(game).unwrap().remove(0);
        assert_eq!(
            (stored.width, stored.height, stored.source.as_deref()),
            (640, 360, Some("upscaled"))
        );
        o.v_sync = false;
        o.target_width = 768;
        o.target_height = 430;
        db.save_scaling(1, &o, Destination::Edit).unwrap();
        hub.refresh(root).unwrap();
        wait(&|| current(768));
        use crate::shortcuts::{overlay::scene::Edit, tuning};
        use fluo_core::overlay::Placement;
        let visible_algorithm = |name: &str| {
            hub.scaler
                .status(game)
                .and_then(|s| s.info)
                .is_some_and(|i| i.algorithm == name)
        };
        tuning::apply(&app, &session, Edit::Algorithm(7)).unwrap();
        wait(&|| visible_algorithm("nearest"));
        assert_eq!(db.game_scaling(&prefs, game).unwrap().algorithm, "bilinear");
        tuning::apply(&app, &session, Edit::Reset).unwrap();
        wait(&|| visible_algorithm("bilinear"));
        tuning::apply(&app, &session, Edit::Algorithm(4)).unwrap();
        wait(&|| visible_algorithm("lanczos"));
        {
            let mut bar = session.bar.lock().unwrap();
            bar.layout.placement = Placement::Custom;
            bar.layout.x = 0.25;
            bar.layout.y = 0.75;
        }
        tuning::apply(&app, &session, Edit::Save).unwrap();
        wait(&|| hub.active().unwrap().live.unwrap().menu().saved);
        let stored = db.overlay_layout(&prefs, game).unwrap();
        assert_eq!(
            (stored.placement, stored.x, stored.y),
            (Placement::Custom, 0.25, 0.75)
        );
        assert_eq!(db.game_scaling(&prefs, game).unwrap().algorithm, "lanczos");
        let globals = db.scaling(&prefs, None).unwrap();
        assert_eq!(
            globals
                .items
                .iter()
                .find(|p| p.id == 1)
                .unwrap()
                .options
                .algorithm,
            "bilinear"
        );
        act(&app, session.clone(), Action::ToggleUpscale, Source::Hotkey).unwrap();
        hub.scaler.shutdown();
        hub.sample(game, vec![pid]);
        assert!(hub.scaler.status(game).is_none());
        // Pin the fixture after automatic scaling has stopped. A later
        // process sample must preserve the choice until the owner disappears.
        {
            let mut rows = hub.sessions.lock().unwrap();
            let row = rows.iter_mut().find(|row| row.game == game).unwrap();
            let menu = row.picker.list(&row.pids);
            let index = menu
                .rows
                .iter()
                .position(|entry| entry.title == "FluoIPCFixture")
                .unwrap();
            assert!(
                row.picker
                    .choose(&row.pids, menu.revision, Some(index))
                    .unwrap()
            );
        }
        hub.sample(game, vec![pid]);
        let session = hub.active().unwrap();
        assert!(session.picker.pinned() == Some(window));
        let original_hotkey = session.controls.keys[&Action::ToggleUpscale].enabled;
        act(&app, session, Action::ToggleUpscale, Source::Overlay).unwrap();
        wait(&|| current(768));
        // The global switch applies even to a pinned, actively scaled game.
        let mut settings = Settings::load(root).unwrap();
        settings.save_upscaler_enabled(root, false).unwrap();
        hub.refresh(root).unwrap();
        wait(&|| hub.scaler.status(game).is_none());
        hub.sample(game, vec![pid]);
        let disabled = hub.active().unwrap();
        assert!(!disabled.auto_pending);
        assert!(!disabled.controls.keys[&Action::ToggleUpscale].enabled);
        for source in [Source::Manual, Source::Overlay, Source::Hotkey] {
            let error = act(&app, disabled.clone(), Action::ToggleUpscale, source).unwrap_err();
            assert!(error.contains("отключено"));
        }
        assert!(hub.scaler.status(game).is_none());
        settings.save_upscaler_enabled(root, true).unwrap();
        hub.refresh(root).unwrap();
        assert_eq!(
            hub.active().unwrap().controls.keys[&Action::ToggleUpscale].enabled,
            original_hotkey
        );
        act(
            &app,
            hub.active().unwrap(),
            Action::ToggleUpscale,
            Source::Manual,
        )
        .unwrap();
        wait(&|| current(768));
        crate::shortcuts::overlay::check_panel(&app, &hub.active().unwrap(), window);
        hub.sample(game, Vec::new());
        assert!(hub.sessions.lock().unwrap()[0].picker.pinned().is_none());
        wait(&|| hub.scaler.status(game).is_none());
        hub.sample(game, vec![pid]);
        let active = hub.active().unwrap();
        crate::shortcuts::close::request(&app, &active, window).unwrap();
        wait(&|| !window.matches());
        hub.finished(game);
        hub.scaler.shutdown();
        assert!(hub.scaler.status(game).is_none());
    }

    #[test]
    fn only_render_parameters_can_change_without_replacing_capture() {
        let old = Options::default();
        let mut new = old.clone();
        let start = start_settings(&old);
        assert!(start.friendly_pids.is_empty());
        assert_eq!(start, fluo_upscale::Settings::default());
        new.auto_start = true;
        assert!(change(&old, &new, 42).is_none());
        new.target_width = 1080;
        new.target_height = 720;
        new.sharpness = 0.8;
        assert!(matches!(
            change(&old, &new, 42),
            Some(Command::Update(Update {
                target_width: Some(1080),
                ..
            }))
        ));
        assert!(matches!(
            change(&new, &old, 42),
            Some(Command::Update(Update {
                target_width: Some(0),
                ..
            }))
        ));
        new.capture_method = "gdi".into();
        assert!(matches!(
            change(&old, &new, 42),
            Some(Command::Start(Start { hwnd: 42, .. }))
        ));
    }
    #[test]
    fn status_remembers_display_origin_and_resets_stale_fps_on_pause() {
        let mut current = Status::default();
        current.apply(&Event::Started(SessionInfo {
            src_width: 640,
            src_height: 480,
            dst_x: -1800,
            dst_y: 0,
            dst_width: 1440,
            dst_height: 1080,
            monitor_x: -1920,
            monitor_y: 0,
            monitor_width: 1920,
            monitor_height: 1080,
            capture_method: "gdi".into(),
            algorithm: "fsr".into(),
        }));
        assert_eq!(current.bounds(), Some([-1920, 0, 0, 1080]));
        current.apply(&Event::Stats {
            capture_fps: 43.1,
            present_fps: 59.78,
            monitor_hz: 60.,
            frame_time_ms: 16.68,
        });
        assert_eq!(current.rates, Some([43, 60, 60]));
        current.apply(&Event::Paused {
            reason: "focus".into(),
        });
        assert_eq!(current.bounds(), None);
        assert_eq!(current.rates, None);
        current.apply(&Event::Resumed);
        assert!(current.bounds().is_some());
        current.apply(&Event::Stopped {
            reason: "user".into(),
        });
        assert_eq!(current.bounds(), None);
    }
}
