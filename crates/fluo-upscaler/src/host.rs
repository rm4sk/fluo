//! Single owner for the GPU and output window. Only the line reader runs on another thread.
use crate::{
    Result,
    gpu::{Gpu, output::dispatch},
    registry,
    session::Session,
};
use fluo_upscale::{Command, Event, read_message, write_message};
use std::io::{self, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

struct Parent(HANDLE);
impl Parent {
    fn new(pid: u32) -> Result<Self> {
        // SAFETY: ask only for synchronization access and keep the handle until shutdown.
        Ok(Self(unsafe {
            OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?
        }))
    }
    fn alive(&self) -> bool {
        // SAFETY: self owns the process handle. Never block the window loop here.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }
}
impl Drop for Parent {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the handle returned by OpenProcess.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Default)]
struct Recovery(u8);
impl Recovery {
    fn retry(&mut self, error: &(dyn std::error::Error + 'static), removed: bool) -> bool {
        use windows::Win32::Graphics::Dxgi::{
            DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
            DXGI_ERROR_DRIVER_INTERNAL_ERROR,
        };
        let reset = error
            .downcast_ref::<windows::core::Error>()
            .is_some_and(|e| {
                matches!(
                    e.code(),
                    DXGI_ERROR_DEVICE_REMOVED
                        | DXGI_ERROR_DEVICE_HUNG
                        | DXGI_ERROR_DEVICE_RESET
                        | DXGI_ERROR_DRIVER_INTERNAL_ERROR
                )
            });
        if self.0 >= 2 || !(removed || reset) {
            return false;
        }
        self.0 += 1;
        true
    }
}

struct Host {
    recovery: Recovery,
    exclusions: Vec<fluo_upscale::Rect>,
    session: Option<Session>,
    gpu: Option<Gpu>,
    events: Vec<Event>,
}
fn failure(message: impl ToString) -> Event {
    Event::Error {
        message: message.to_string(),
        fatal: false,
    }
}
fn stopped(reason: &str) -> Event {
    Event::Stopped {
        reason: reason.into(),
    }
}
impl Host {
    fn init() -> Self {
        let mut events = vec![];
        let mut gpu = Gpu::new().map_err(|e| events.push(failure(e))).ok();
        let algorithms = registry::list(gpu.as_mut(), |message| {
            events.push(Event::Log {
                level: "warn".into(),
                message,
            })
        });
        events.push(Event::Ready {
            version: "1.0".into(),
            algorithms,
        });
        Self {
            recovery: Recovery::default(),
            exclusions: vec![],
            gpu,
            events,
            session: None,
        }
    }

    fn fail_session(&mut self, error: Box<dyn std::error::Error>) {
        self.session = None;
        let message = error.to_string();
        let reason = match message.as_str() {
            "sourceClosed" | "sourceTooLarge" | "sourceMinimized" => message.as_str(),
            _ => {
                self.events.push(failure(&message));
                "error"
            }
        };
        self.events.push(stopped(reason));
    }
    fn stop(&mut self) {
        if self.session.take().is_some() {
            self.events.push(stopped("user"));
        }
    }

    fn command(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Ping => self.events.push(Event::Pong),
            Command::Quit => return false,
            Command::Stop => self.stop(),
            Command::Start(start) => {
                self.stop();
                self.recovery = Recovery::default();
                if self.gpu.as_ref().is_none_or(Gpu::removed) {
                    self.gpu = Gpu::new().ok();
                }
                let result = self
                    .gpu
                    .as_mut()
                    .ok_or_else(|| "D3D11 unavailable".into())
                    .and_then(|gpu| Session::start(gpu, start));
                match result {
                    Ok(session) => {
                        self.events.push(session.info());
                        self.session = Some(session);
                    }
                    Err(e) => self.fail_session(e),
                }
            }
            Command::Update(update) => {
                if let (Some(s), Some(gpu)) = (&mut self.session, &mut self.gpu) {
                    match s.update(gpu, update) {
                        Ok(()) => self.events.push(s.info()),
                        Err(e) => self.events.push(failure(e)),
                    }
                } else {
                    self.events.push(failure("update: no active session"));
                }
            }
            Command::Screenshot { path } => {
                let result = match (&mut self.session, &self.gpu) {
                    (Some(s), Some(gpu)) => s.screenshot(gpu, &path),
                    _ => Err("no active session".into()),
                };
                self.events.push(Event::Screenshot {
                    path,
                    ok: result.is_ok(),
                    error: result.err().map(|e| e.to_string()),
                });
            }
            Command::SetExclusionRects { rects } => self.exclusions = rects,
        }
        true
    }

    fn tick(&mut self, motion: [i32; 2]) {
        if let (Some(session), Some(gpu)) = (&mut self.session, &mut self.gpu)
            && let Err(e) = session.tick(gpu, false, &mut self.events, &self.exclusions, motion)
        {
            self.handle_failure(e);
        }
    }

    fn handle_failure(&mut self, error: Box<dyn std::error::Error>) {
        let removed = self.gpu.as_ref().is_some_and(Gpu::removed);
        if self.recovery.retry(error.as_ref(), removed)
            && let Some(start) = self.session.as_ref().and_then(Session::restart)
        {
            // Drop the window, capture pool and cursor lease before replacing their device.
            self.session = None;
            self.gpu = None;
            self.events.push(Event::Log {
                level: "warn".into(),
                message: format!("Recreating D3D11 device: {error}"),
            });
            let result = Gpu::new().and_then(|mut gpu| {
                let session = Session::start(&mut gpu, start)?;
                Ok((gpu, session))
            });
            match result {
                Ok((gpu, session)) => {
                    self.events.push(session.info());
                    self.gpu = Some(gpu);
                    self.session = Some(session);
                }
                Err(e) => self.fail_session(e),
            }
        } else {
            self.fail_session(error);
        }
    }

    fn flush(&mut self, output: &mut impl Write, log: &mut Option<std::fs::File>) -> Result<()> {
        for event in self.events.drain(..) {
            if let Some(file) = log.as_mut()
                && let Event::Error { message, .. } | Event::Log { message, .. } = &event
            {
                let _ = writeln!(file, "{message}");
            }
            write_message(output, &event)?;
        }
        Ok(())
    }
}

pub fn run(pid: Option<u32>, mut log: Option<std::fs::File>) -> Result<()> {
    let parent = pid.filter(|p| *p > 0).map(Parent::new).transpose()?;
    let (tx, rx) = mpsc::sync_channel(32);
    std::thread::Builder::new()
        .name("scale-commands".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let command = match read_message::<Command>(&mut input) {
                    Ok(Some(c)) => Ok(c),
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => Err(e),
                    _ => break,
                };
                if tx.send(command).is_err() {
                    break;
                }
            }
        })?;
    let mut host = Host::init();
    let mut output = io::stdout().lock();
    host.flush(&mut output, &mut log)?;
    loop {
        if parent.as_ref().is_some_and(|p| !p.alive()) {
            break;
        }
        let motion = dispatch();
        let ms = if host.session.is_some() { 4 } else { 250 };
        match rx.recv_timeout(Duration::from_millis(ms)) {
            Ok(Ok(command)) => {
                if !host.command(command) {
                    break;
                }
            }
            Ok(Err(e)) => host.events.push(failure(e)),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        host.tick(motion);
        host.flush(&mut output, &mut log)?;
    }
    host.stop();
    host.flush(&mut output, &mut log)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_only_for_device_loss_and_at_most_twice() {
        let failed = |hr: u32| -> Box<dyn std::error::Error> {
            windows::core::Error::from_hresult(windows::core::HRESULT(hr as i32)).into()
        };
        let mut r = Recovery::default();
        assert!(!r.retry(&*failed(0x80070057), false));
        assert!(r.retry(&*failed(0x887a0005), false));
        assert!(r.retry(&*failed(0x80004005), true));
        assert!(!r.retry(&*failed(0x887a0007), true));
        assert!(!Recovery::default().retry(&*failed(0x80070005), false));
    }
}
