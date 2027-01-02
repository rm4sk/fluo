//! Native, non-activating overlay. The shortcuts thread owns the HWND and
//! the message queue. No WebView and no system-wide mouse hook are needed.
pub(super) mod scene;
use super::{Session, act};
use crate::{Preview, language::Language};
use fluo_core::{
    Library, Settings,
    capture::Source,
    controls::Action,
    overlay::{Layout, Placement, Prefs, Visibility},
    tracking::Mode,
};
#[cfg(test)]
use scene::BUTTONS;
use scene::{Button, Scene};
use std::{
    cell::RefCell,
    mem::size_of,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            BeginPaint, ClientToScreen, CreateRoundRectRgn, DeleteObject, EndPaint,
            GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow, PAINTSTRUCT, SetWindowRgn,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

pub(super) struct Bar {
    pub prefs: Prefs,
    pub layout: Layout,
    visibility: Visibility,
    start: Instant,
    shot: Option<Instant>,
    scene: Scene,
    expanded: bool,
}
impl Default for Bar {
    fn default() -> Self {
        Self {
            prefs: Prefs {
                enabled: false,
                hide: true,
                show_fps: true,
                seconds: 3,
            },
            layout: Layout::default(),
            visibility: Visibility::default(),
            start: Instant::now(),
            shot: None,
            scene: Scene::default(),
            expanded: false,
        }
    }
}
impl Bar {
    pub fn from_game(root: &std::path::Path, game: i64) -> Self {
        let mut bar = Self::default();
        if let Ok(s) = Settings::load(root) {
            bar.set_language(Language::from_code(&s.appearance().language));
            bar.prefs = s.overlay();
            // A running game's choice survives unrelated settings reloads.
            bar.scene.show_fps = bar.prefs.show_fps;
            if let Ok(layout) = Library::inspect(root).and_then(|db| db.overlay_layout(&s, game)) {
                bar.layout = layout;
            }
        }
        bar
    }
    pub fn set_language(&mut self, language: Language) {
        self.scene.language = language;
    }
    pub fn tick(&mut self, seconds: i64, chars: i64, mode: Mode) {
        self.scene.seconds = seconds;
        self.scene.chars = chars;
        self.scene.paused = !matches!(mode, Mode::Playing | Mode::Text);
    }
    pub fn toggle(&mut self) {
        self.expanded = false;
        self.visibility.toggle(self.start.elapsed())
    }
    fn toggle_fps(&mut self) {
        self.scene.show_fps = !self.scene.show_fps;
    }
    pub fn flash(&mut self) {
        self.shot = Some(Instant::now());
    }
    fn blur(&mut self) {
        self.expanded = false;
        self.visibility
            .update(&self.prefs, self.start.elapsed(), false, false);
    }
}
thread_local! {static SCENE:RefCell<Scene>=RefCell::new(Scene::default());}
const CLASS: *const u16 = w!("Fluo.Native.Overlay");
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: this procedure is registered only for the overlay class.
    // Paint state is a copy on this thread, independent of session locks.
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                SCENE.with(|s| s.borrow().draw(dc));
                EndPaint(hwnd, &paint);
                0
            }
            WM_CLOSE => 0,
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub(super) struct Panel {
    h: HWND,
    game: Option<(i64, Arc<Mutex<Bar>>)>,
    showing: bool,
    timer: bool,
    bounds: [i32; 4],
    alpha: u8,
    drag: Option<[i32; 2]>,
    down: Option<Button>,
    excluded: bool,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.hide(true);
        // SAFETY: the creating thread owns this HWND and no borrowed data is attached to it.
        unsafe {
            DestroyWindow(self.h);
        }
    }
}

impl Panel {
    pub fn exclusion(&self) -> Option<(i64, [i32; 4])> {
        let id = self.game.as_ref()?.0;
        self.showing.then_some((id, self.bounds))
    }
    pub fn new() -> Result<Self, String> {
        // SAFETY: all window parameters and class strings are valid through
        // creation. A process-local class can already exist after a prior game.
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                CLASS,
                w!("Fluo Overlay"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if h.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let excluded = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) != 0;
            Ok(Self {
                h,
                game: None,
                showing: false,
                timer: false,
                bounds: [0; 4],
                alpha: 0,
                down: None,
                drag: None,
                excluded,
            })
        }
    }
    pub fn setup_thread() {
        // SAFETY: only the dedicated window thread uses this DPI setting.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }
    fn hide(&mut self, blur: bool) {
        // SAFETY: all interactions with this panel occur on its thread.
        unsafe {
            if self.showing {
                ShowWindow(self.h, SW_HIDE);
                self.showing = false;
            }
            if GetCapture() == self.h {
                ReleaseCapture();
            }
            self.drag = None;
            self.down = None;
            if blur {
                if let Some((_, bar)) = self.game.take()
                    && let Ok(mut state) = bar.lock()
                {
                    state.blur();
                }
                if self.timer {
                    KillTimer(self.h, 1);
                    self.timer = false;
                }
            }
        }
    }
    fn paint(&mut self, scene: Scene, x: i32, y: i32, alpha: u8) {
        let (w, h) = (scene.width(), scene.height());
        let next = [x, y, w, h];
        let dirty = SCENE.with(|s| {
            if *s.borrow() == scene {
                false
            } else {
                s.replace(scene.clone());
                true
            }
        });
        // SAFETY: SetWindowRgn adopts the region only when it succeeds.
        unsafe {
            if self.bounds[2..] != next[2..] {
                let radius = (scene.scale * 22.) as i32;
                let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius);
                if !rgn.is_null() && SetWindowRgn(self.h, rgn, 0) == 0 {
                    DeleteObject(rgn);
                }
            }
            let buried = scene.scaling && !GetWindow(self.h, GW_HWNDPREV).is_null();
            if self.bounds != next || !self.showing || buried {
                SetWindowPos(
                    self.h,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                self.bounds = next;
            }
            if alpha != self.alpha {
                SetLayeredWindowAttributes(self.h, 0, alpha, LWA_ALPHA);
                self.alpha = alpha;
            }
            if dirty || !self.showing {
                InvalidateRect(self.h, null(), 0);
            }
        }
        self.showing = true;
    }
    pub fn refresh(&mut self, app: &Arc<Preview>, active: Option<&Session>, msg: &MSG) {
        // SAFETY: this is only an input to the window and session checks below.
        self.refresh_for(app, active, msg, unsafe { GetForegroundWindow() });
    }

    fn refresh_for(
        &mut self,
        app: &Arc<Preview>,
        active: Option<&Session>,
        msg: &MSG,
        foreground: HWND,
    ) {
        // Windows can release capture before the matching button-up if the
        // user switches applications while dragging.
        if self.down.is_some() && unsafe { GetCapture() } != self.h {
            self.drag = None;
            self.down = None;
        }
        if msg.hwnd == self.h
            && !matches!(
                msg.message,
                WM_TIMER | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE
            )
        {
            // SAFETY: non-timer messages for this specific window go to its own procedure.
            unsafe {
                DispatchMessageW(msg);
            }
            return;
        }
        let Some(s) = active else {
            self.hide(true);
            return;
        };
        if !self.excluded
            && app
                .shortcuts
                .busy
                .load(std::sync::atomic::Ordering::Acquire)
        {
            self.hide(false);
            return;
        }
        if s.picker.primary_minimized(&s.pids) {
            self.hide(true);
            return;
        }
        let Some(mut client) = Client::from_window(foreground, &s.pids).filter(|c| {
            s.picker
                .pinned()
                .is_none_or(|pin| pin.handle == c.h as isize && pin.pid == c.pid)
        }) else {
            self.hide(true);
            return;
        };
        if self
            .game
            .as_ref()
            .is_none_or(|(_, old)| !Arc::ptr_eq(old, &s.bar))
        {
            self.hide(true);
            self.game = Some((s.game, s.bar.clone()));
        }
        let Ok(mut bar) = s.bar.lock() else {
            self.hide(false);
            return;
        };
        if !bar.prefs.enabled {
            drop(bar);
            self.hide(true);
            return;
        }
        if !self.timer {
            // SAFETY: the timer posts to this window only, without a callback.
            self.timer = unsafe { SetTimer(self.h, 1, 120, None) != 0 };
        }
        let mut scene = bar.scene.clone();
        if bar.expanded {
            if let Ok(live) = &s.live {
                scene.menu = Some(live.menu());
            } else {
                bar.expanded = false;
            }
        }
        if let Some(status) = app.shortcuts.scaler.status(s.game) {
            scene.scaling = true;
            scene.rates = status.rates;
            if let Some(screen) = status.bounds() {
                client.rect = screen;
                client.monitor = screen;
            }
        }
        scene.scale = (client.dpi * bar.layout.scale).clamp(0.65, 4.);
        scene.scale = scene
            .scale
            .min(f64::from(client.monitor[2] - client.monitor[0]) / 414.)
            .min(f64::from(client.monitor[3] - client.monitor[1]) / 304.);
        scene.pinned = bar.visibility.pinned;
        scene.flash = bar
            .shot
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        let size = [scene.width(), scene.height()];
        let [mut x, mut y] = bar.layout.origin(client.rect, size, client.monitor);
        let mut cursor = POINT::default();
        // SAFETY: only the current screen position is used for hover. Nothing is recorded.
        let pointer = unsafe { GetCursorPos(&mut cursor) } != 0;
        if let Some([dx, dy]) = self.drag
            && pointer
        {
            let [l, t, r, b] = client.rect;
            bar.layout.placement = Placement::Custom;
            bar.layout.x =
                (f64::from(cursor.x - dx - l + size[0] / 2) / f64::from(r - l)).clamp(0., 1.);
            bar.layout.y = (f64::from(cursor.y - dy - t) / f64::from(b - t)).clamp(0., 1.);
            [x, y] = bar.layout.origin(client.rect, size, client.monitor);
        }
        let (dx, dy) = (cursor.x - x, cursor.y - y);
        let hover = pointer && (0..size[0]).contains(&dx) && (0..size[1]).contains(&dy);
        scene.hot = if hover { scene.hit(dx, dy) } else { None };
        let prefs = bar.prefs;
        let now = bar.start.elapsed();
        if !bar.visibility.update(
            &prefs,
            now,
            true,
            hover || self.drag.is_some() || scene.menu.is_some(),
        ) {
            drop(bar);
            self.hide(false);
            return;
        }
        let mut command = None;
        if msg.hwnd == self.h && self.showing {
            match msg.message {
                WM_LBUTTONDOWN => {
                    self.down = scene.hot;
                    if scene.hot == Some(Button::Grip) && !bar.visibility.pinned {
                        self.drag = Some([dx, dy]);
                    }
                    // SAFETY: capture is scoped to the current press and released on hide or button-up.
                    unsafe {
                        SetCapture(self.h);
                    }
                }
                WM_LBUTTONUP => {
                    self.drag = None;
                    if unsafe { GetCapture() } == self.h {
                        unsafe {
                            ReleaseCapture();
                        }
                    }
                    if let Some(button) = self.down.take()
                        && scene.hot == Some(button)
                    {
                        match button {
                            Button::Fps => {
                                bar.toggle_fps();
                                scene.show_fps = bar.scene.show_fps;
                            }
                            Button::Pin => {
                                bar.visibility.pinned = !bar.visibility.pinned;
                                scene.pinned = bar.visibility.pinned;
                            }
                            Button::Hide => {
                                bar.toggle();
                                drop(bar);
                                self.hide(false);
                                return;
                            }
                            Button::Settings => {
                                if let Err(message) = &s.live {
                                    app.shortcuts.report(s.game, message.clone(), false);
                                } else {
                                    bar.expanded = !bar.expanded;
                                }
                            }
                            Button::Edit(_)
                            | Button::Scale
                            | Button::Shot
                            | Button::Minimize
                            | Button::Close => command = Some(button),
                            Button::Grip => {}
                        }
                    }
                }
                _ => {}
            }
        }
        let alpha = if hover {
            255
        } else {
            (bar.layout.opacity * 255.) as u8
        };
        drop(bar);
        self.paint(scene, x, y, alpha);
        if let Some(button) = command
            && client.current()
        {
            let result = match button {
                Button::Edit(edit) => super::tuning::apply(app, s, edit),
                Button::Scale => act(app, s.clone(), Action::ToggleUpscale, Source::Overlay),
                Button::Shot => act(app, s.clone(), Action::Screenshot, Source::Overlay),
                Button::Minimize => act(app, s.clone(), Action::MinimizeGame, Source::Overlay),
                Button::Close => super::close::request(
                    app,
                    s,
                    super::window::Window {
                        handle: client.h as isize,
                        pid: client.pid,
                    },
                ),
                _ => Ok(()),
            };
            if let Err(e) = result {
                app.shortcuts.report(s.game, e, false);
            }
        }
    }
}
struct Client {
    h: HWND,
    pid: u32,
    rect: [i32; 4],
    monitor: [i32; 4],
    dpi: f64,
}
impl Client {
    fn current(&self) -> bool {
        let mut pid = 0;
        // SAFETY: a stale handle returns no owner.
        unsafe {
            GetForegroundWindow() == self.h
                && GetWindowThreadProcessId(self.h, &mut pid) != 0
                && pid == self.pid
        }
    }
    fn from_window(h: HWND, pids: &[u32]) -> Option<Self> {
        // SAFETY: these are synchronous queries with stack-owned output buffers.
        unsafe {
            let mut pid = 0;
            if h.is_null()
                || GetWindowThreadProcessId(h, &mut pid) == 0
                || !pids.contains(&pid)
                || IsIconic(h) != 0
                || IsWindowVisible(h) == 0
            {
                return None;
            }
            let mut r = RECT::default();
            let mut at = POINT::default();
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetClientRect(h, &mut r) == 0
                || r.right < 1
                || r.bottom < 1
                || ClientToScreen(h, &mut at) == 0
                || GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) == 0
            {
                return None;
            }
            let monitor = mi.rcMonitor;
            let dpi = GetDpiForWindow(h);
            Some(Self {
                h,
                pid,
                rect: [at.x, at.y, at.x + r.right, at.y + r.bottom],
                monitor: [monitor.left, monitor.top, monitor.right, monitor.bottom],
                dpi: f64::from(dpi.max(96)) / 96.0,
            })
        }
    }
}
/// The isolated renderer test never activates the user's desktop. Supply
/// its owned fixture as the foreground input to the same Win32 panel code.
#[cfg(test)]
pub(super) fn check_panel(app: &Arc<Preview>, session: &Session, window: super::window::Window) {
    let mut panel = Panel::new().unwrap();
    let msg = MSG::default();
    let h = window.handle as HWND;
    let visible = |p: &Panel| {
        // SAFETY: the test thread owns this live panel.
        unsafe { IsWindowVisible(p.h) != 0 }
    };
    panel.refresh_for(app, Some(session), &msg, h);
    assert!(visible(&panel));
    assert_eq!(panel.exclusion().unwrap().0, session.game);
    SCENE.with(|state| {
        assert!(state.borrow().scaling);
        assert!(state.borrow().show_fps);
    });
    session.bar.lock().unwrap().toggle_fps();
    panel.refresh_for(app, Some(session), &msg, h);
    assert!(visible(&panel));
    SCENE.with(|state| assert!(!state.borrow().show_fps));
    session.bar.lock().unwrap().toggle_fps();
    session.bar.lock().unwrap().toggle();
    panel.refresh_for(app, Some(session), &msg, h);
    assert!(!visible(&panel));
    assert!(panel.exclusion().is_none());
    session.bar.lock().unwrap().toggle();
    panel.refresh_for(app, Some(session), &msg, h);
    assert!(visible(&panel));
    panel.refresh_for(app, Some(session), &msg, panel.h);
    assert!(!visible(&panel));
    assert!(panel.exclusion().is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowDisplayAffinity, GetWindowLongW, IsWindow, IsWindowVisible,
        SendMessageW,
    };
    #[test]
    fn language_is_loaded_and_updates_all_running_bars_without_resetting_them() {
        use crate::{language::Language, shortcuts::Hub};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut settings = Settings::load(root).unwrap();
        settings.set_language("uk").unwrap();
        settings.save(root).unwrap();
        let hub = Hub::default();
        for id in 1..=2 {
            hub.began(root, id, tauri::ipc::Channel::new(|_| Ok(())), None);
        }
        let sessions = hub.sessions.lock().unwrap().clone();
        assert_eq!(sessions.len(), 2);
        for session in &sessions {
            let mut bar = session.bar.lock().unwrap();
            bar.scene.hot = Some(Button::Close);
            assert_eq!(bar.scene.hint(), Some("Закрити гру"));
            bar.scene.seconds = 306;
            bar.expanded = true;
        }
        hub.set_language(Language::from_code("ja")).unwrap();
        for session in sessions {
            let bar = session.bar.lock().unwrap();
            assert_eq!(bar.scene.hint(), Some("ゲームを終了"));
            assert!(bar.expanded);
            assert_eq!(bar.scene.seconds, 306);
        }
    }
    #[test]
    fn native_panel_is_non_activating_hidden_on_creation_and_destroyed_with_owner() {
        let panel = Panel::new().unwrap();
        let h = panel.h;
        // SAFETY: this test owns a hidden window on its own thread.
        unsafe {
            assert_eq!(IsWindowVisible(h), 0);
            let flags = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            assert_eq!(
                flags & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW),
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            );
            assert_eq!(
                SendMessageW(h, WM_MOUSEACTIVATE, 0, 0),
                MA_NOACTIVATE as isize
            );
            let mut mode = 0;
            if GetWindowDisplayAffinity(h, &mut mode) != 0 && panel.excluded {
                assert_ne!(mode, 0);
            }
            drop(panel);
            assert_eq!(IsWindow(h), 0);
        }
    }
    #[test]
    fn overlay_rises_above_competing_topmost_window_while_scaling() {
        let mut panel = Panel::new().unwrap();
        let scene = Scene {
            scaling: true,
            ..Scene::default()
        };
        panel.paint(scene.clone(), -30000, -30000, 255);
        // SAFETY: hidden offscreen topmost STATIC window owned by this test thread,
        // simulating the upscaler popup showing after Event::Started.
        let rival = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Fluo Upscaler Rival"),
                WS_POPUP,
                -30000,
                -30000,
                64,
                64,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!rival.is_null());
        unsafe {
            SetWindowPos(
                rival,
                HWND_TOPMOST,
                -30000,
                -30000,
                64,
                64,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            // Repaint with identical bounds while scaling is active; overlay must reclaim top Z-order.
            panel.paint(scene, -30000, -30000, 255);
            let mut cursor = GetWindow(panel.h, GW_HWNDNEXT);
            let mut above_rival = false;
            while !cursor.is_null() {
                if cursor == rival {
                    above_rival = true;
                    break;
                }
                cursor = GetWindow(cursor, GW_HWNDNEXT);
            }
            DestroyWindow(rival);
            assert!(
                above_rival,
                "overlay stayed buried beneath topmost upscaler window"
            );
        }
    }
    #[test]
    fn drawer_targets_are_disjoint_at_all_supported_scales() {
        for scale in [0.65, 1., 1.25, 1.5, 2., 4.] {
            let mut s = Scene {
                scale,
                ..Scene::default()
            };
            let closed = s.height();
            s.menu = Some(scene::Menu::default());
            assert!(s.height() > closed);
            for (edit, rect) in s.menu_targets() {
                assert!(rect.top >= closed && rect.bottom <= s.height());
                assert_eq!(
                    s.hit((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2),
                    Some(Button::Edit(edit))
                );
                assert_ne!(s.hit(rect.right, rect.bottom - 1), Some(Button::Edit(edit)));
            }
            assert_eq!(s.hit(0, closed), None);
            assert_eq!(s.hit(s.width(), s.height() - 1), None);
        }
    }
    #[test]
    fn hit_testing_keeps_danger_and_capture_separate_at_multiple_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let s = Scene {
                scale,
                ..Scene::default()
            };
            for button in BUTTONS {
                let [left, right] = s.edges(button);
                assert_eq!(s.hit((left + right) / 2, s.height() / 2), Some(button));
            }
            assert_eq!(s.hit(-1, 5), None);
            assert_eq!(s.hit(s.width(), s.height()), None);
        }
    }
    #[test]
    fn overlay_fps_switch_is_local_to_each_session_and_respects_the_saved_default() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::write(root.join("settings.json"), r#"{"OverlayShowFps":false}"#).unwrap();
        let mut bar = Bar::from_game(root, 1);
        bar.scene.rates = Some([24, 60, 120]);
        bar.scene.chars = 83;
        assert_eq!(bar.scene.detail(), "83 симв.");
        bar.toggle_fps();
        assert_eq!(bar.scene.detail(), "24→60 FPS");
        assert!(!Bar::from_game(root, 1).scene.show_fps);
        bar.toggle_fps();
        assert_eq!(bar.scene.detail(), "83 симв.");
        assert!(!Settings::load(root).unwrap().overlay().show_fps);
    }
    #[test]
    fn scaling_control_reports_only_measured_fps() {
        let mut scene = Scene {
            hot: Some(Button::Scale),
            ..Scene::default()
        };
        assert_eq!(scene.hint(), Some("Включить масштаб"));
        scene.scaling = true;
        assert_eq!(scene.hint(), Some("Выключить масштаб"));
        assert_eq!(scene.detail(), "В игре");
        scene.rates = Some([15, 59, 144]);
        assert_eq!(scene.detail(), "15→59 FPS");
    }
    #[test]
    fn button_hints_distinguish_game_commands_and_overlay_controls() {
        let mut scene = Scene {
            hot: Some(Button::Close),
            ..Scene::default()
        };
        assert_eq!(scene.hint(), Some("Закрыть игру"));
        scene.hot = Some(Button::Hide);
        assert_eq!(scene.hint(), Some("Скрыть панель"));
        scene.hot = Some(Button::Pin);
        scene.pinned = true;
        assert_eq!(scene.hint(), Some("Открепить панель"));
        scene.hot = None;
        assert_eq!(scene.hint(), None);
    }
    #[test]
    fn render_uses_session_seconds_and_counts_without_fabricated_fps() {
        let scene = Scene {
            seconds: 3673,
            chars: 242,
            ..Scene::default()
        };
        assert_eq!(scene.time(), "1:01:13");
        assert_eq!(scene.detail(), "242 симв.");
        assert_eq!(
            Scene {
                paused: true,
                ..scene
            }
            .detail(),
            "Пауза"
        );
    }
}
