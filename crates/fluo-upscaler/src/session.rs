use crate::{
    Result,
    gpu::{
        Gpu,
        capture::{Capture, Window},
        output::{Focus, Output, Render, Screen},
    },
    layout::Size,
};
use fluo_upscale::{Event, SessionInfo, Settings, Start, Update};
use std::time::{Duration, Instant};

struct Counters {
    start: Instant,
    captures: u32,
    presents: u32,
    spent: Duration,
}
impl Counters {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            captures: 0,
            presents: 0,
            spent: Duration::ZERO,
        }
    }
    fn report(&mut self, screen: Screen) -> Option<Event> {
        let seconds = self.start.elapsed().as_secs_f64();
        if seconds < 1. {
            return None;
        }
        let fps = |count: u32| (count as f64 / seconds * 10.).round() / 10.;
        let stats = Event::Stats {
            capture_fps: fps(self.captures),
            present_fps: fps(self.presents),
            monitor_hz: screen.hz as f64,
            frame_time_ms: self.spent.as_secs_f64() * 1000. / self.presents.max(1) as f64,
        };
        *self = Self::new();
        Some(stats)
    }
}

pub struct Session {
    pointer: crate::pointer::Pointer,
    painter: Option<crate::gpu::cursor::Painter>,
    previous: Option<crate::pointer::Snapshot>,
    window: Window,
    settings: Settings,
    capture: Capture,
    output: Output,
    render: Render,
    paused: bool,
    dirty: bool,
    last_topmost: Option<Instant>,
    counts: Counters,
}

impl Session {
    pub fn restart(&self) -> Option<Start> {
        self.window.valid().then(|| Start {
            hwnd: self.window.hwnd().0 as i64,
            settings: self.settings.clone(),
        })
    }

    pub fn start(gpu: &mut Gpu, start: Start) -> Result<Self> {
        let window = Window::new(start.hwnd).map_err(|_| "sourceClosed")?;
        let source = window.size()?;
        let screen = Screen::from(window)?;
        check_size(source, screen.size)?;
        let settings = start.settings;
        let painter = (settings.cursor_capture && settings.draw_cursor)
            .then(|| crate::gpu::cursor::Painter::new(gpu))
            .transpose()?;
        let render = Render::new(gpu, source, screen.size, &settings)?;
        let capture = Capture::new(gpu, window, &settings.capture_method)?;
        let output = Output::new(gpu, screen)?;
        Ok(Self {
            painter,
            pointer: Default::default(),
            previous: None,
            window,
            settings,
            capture,
            output,
            render,
            paused: false,
            dirty: true,
            last_topmost: None,
            counts: Counters::new(),
        })
    }

    pub fn info(&self) -> Event {
        let screen = self.output.screen;
        let src = self.render.src;
        let dst = self.render.dst;
        Event::Started(SessionInfo {
            src_width: src.w,
            src_height: src.h,
            dst_x: screen.x + dst.x,
            dst_y: screen.y + dst.y,
            dst_width: dst.size.w,
            dst_height: dst.size.h,
            monitor_x: screen.x,
            monitor_y: screen.y,
            monitor_width: screen.size.w,
            monitor_height: screen.size.h,
            algorithm: self.settings.algorithm.clone(),
            capture_method: self.capture.method().into(),
        })
    }

    pub fn update(&mut self, gpu: &mut Gpu, change: Update) -> Result<()> {
        let mut next = self.settings.clone();
        if let Some(v) = change.algorithm {
            next.algorithm = v;
        }
        if let Some(v) = change.sharpness {
            next.sharpness = v.clamp(0., 1.);
        }
        if let Some(v) = change.scale_mode {
            next.scale_mode = v;
        }
        if let Some(v) = change.target_width {
            next.target_width = v;
        }
        if let Some(v) = change.target_height {
            next.target_height = v;
        }
        // Commit only after compiling. Rejected updates leave a working session intact.
        self.render = Render::new(gpu, self.render.src, self.output.screen.size, &next)?;
        self.settings = next;
        self.dirty = true;
        Ok(())
    }

    pub fn screenshot(&mut self, gpu: &Gpu, path: &str) -> Result<()> {
        if path.trim().is_empty() {
            return Err("path is required".into());
        }
        let frame = self
            .capture
            .frame()
            .ok_or("No frame has been rendered yet")?;
        if self.dirty {
            self.render.draw(gpu, frame)?;
        }
        self.render.save(gpu, std::path::Path::new(path))
    }

    pub fn tick(
        &mut self,
        gpu: &mut Gpu,
        demo: bool,
        events: &mut Vec<Event>,
        exclusions: &[fluo_upscale::Rect],
        motion: [i32; 2],
    ) -> Result<()> {
        if !self.window.valid() {
            return Err("sourceClosed".into());
        }
        let minimized = self.window.minimized();
        let screen = Screen::from(self.window)?;
        let focus = if demo {
            Focus::Game
        } else {
            screen.focus(self.window, &self.settings.friendly_pids, self.paused)
        };
        if minimized || focus == Focus::Lost {
            if !self.paused {
                self.paused = true;
                self.last_topmost = None;
                self.pointer.release();
                self.previous = None;
                self.output.hide();
                events.push(Event::Paused {
                    reason: if minimized {
                        "sourceMinimized"
                    } else {
                        "focusLost"
                    }
                    .into(),
                });
            }
            return Ok(());
        }
        if self.paused {
            self.paused = false;
            self.dirty = true;
            self.last_topmost = None;
            self.counts = Counters::new();
            events.push(Event::Resumed);
        }
        if focus == Focus::OtherMonitor {
            // Focus is on another display: free any captured pointer so the user
            // can move freely, and keep the taskbar from covering the output window.
            self.pointer.release();
            if self.previous.take().is_some() {
                self.dirty = true;
            }
            if self
                .last_topmost
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(350))
            {
                self.last_topmost = Some(Instant::now());
                self.output.ensure_topmost();
            }
        } else {
            self.last_topmost = None;
        }
        if self.capture.poll(gpu)? {
            self.counts.captures += 1;
            self.dirty = true;
        }
        let Some(frame) = self.capture.frame() else {
            return Ok(());
        };
        let size = frame.size();
        if self.output.screen != screen || size != self.render.src {
            check_size(size, screen.size)?;
            if self.output.screen != screen {
                self.pointer.release();
                self.previous = None;
                self.output = Output::new(gpu, screen)?;
            }
            self.render = Render::new(gpu, size, screen.size, &self.settings)?;
            self.dirty = true;
            events.push(self.info());
        }
        let cursor = if self.settings.cursor_capture && focus != Focus::OtherMonitor {
            self.pointer.update(
                self.render.geometry(self.window, screen)?,
                exclusions,
                motion,
                self.output.hwnd(),
                &self.settings,
            )?
        } else {
            None
        };
        if self.dirty || cursor != self.previous {
            let time = Instant::now();
            if self.dirty {
                self.render.draw(gpu, frame)?;
            }
            self.counts.spent += time.elapsed();
            self.output.present(
                gpu,
                &self.render,
                self.settings.vsync,
                self.painter.as_mut().zip(cursor),
            )?;
            self.previous = cursor;
            self.counts.presents += 1;
            self.dirty = false;
        }
        if let Some(stats) = self.counts.report(screen) {
            if gpu.removed() {
                return Err("GPU device lost".into());
            }
            events.push(stats);
        }
        Ok(())
    }
}

fn check_size(src: Size, screen: Size) -> Result<()> {
    if src.w >= screen.w && src.h >= screen.h {
        return Err("sourceTooLarge".into());
    }
    Ok(())
}

pub fn demo(mut start: Start, seconds: u32) -> Result<()> {
    if !(1..=10).contains(&seconds) {
        return Err("Demo must be between 1 and 10 seconds".into());
    }
    start.settings.cursor_capture = false;
    start.settings.adjust_cursor_speed = false;
    start.settings.draw_cursor = false;
    let mut gpu = Gpu::new()?;
    let mut session = Session::start(&mut gpu, start)?;
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(seconds.into()) {
        crate::gpu::output::dispatch();
        session.tick(&mut gpu, true, &mut vec![], &[], [0; 2])?;
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
