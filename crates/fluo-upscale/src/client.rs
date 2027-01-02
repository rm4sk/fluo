use crate::{Algorithm, Command, Event, read_message, write_message};
use std::io::{self, BufReader, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

const CAPACITY: usize = 128;
type Incoming = io::Result<Option<Event>>;

/// One owner per helper. Use a worker thread, never the UI thread, for blocking operations.
/// The protocol has no request IDs, so a failed exchange retires the connection.
pub struct Client {
    child: Child,
    outgoing: Option<SyncSender<Vec<u8>>>,
    incoming: Receiver<Incoming>,
    pub version: String,
    pub algorithms: Vec<Algorithm>,
    pub startup_events: Vec<Event>,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
}

fn disconnected() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}
fn expired() -> io::Error {
    io::ErrorKind::TimedOut.into()
}

impl Client {
    /// Only call with a trusted, explicit executable path selected by the launcher.
    pub fn launch(path: &Path, timeout: Duration) -> io::Result<Self> {
        Self::launch_with_cache(path, timeout, None)
    }

    pub fn launch_with_cache(
        path: &Path,
        timeout: Duration,
        cache: Option<&Path>,
    ) -> io::Result<Self> {
        let start = Instant::now();
        let executable = path.canonicalize()?;
        let mut process = std::process::Command::new(&executable);
        process
            .args(["--ipc", "--parent-pid", &std::process::id().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(dir) = cache {
            process.arg("--shader-cache").arg(dir);
        }
        if let Some(dir) = executable.parent() {
            process.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            process.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        let (sender, requests) = mpsc::sync_channel::<Vec<u8>>(1);
        let (events, incoming) = mpsc::sync_channel(CAPACITY);
        let mut client = Self {
            child: process.spawn()?,
            outgoing: Some(sender),
            incoming,
            version: String::new(),
            algorithms: vec![],
            startup_events: vec![],
            #[cfg(windows)]
            job: None,
        };
        #[cfg(windows)]
        {
            client.job = Some(kill_on_close(&client.child)?);
        }
        let mut stdin = client.child.stdin.take().ok_or_else(disconnected)?;
        let stdout = client.child.stdout.take().ok_or_else(disconnected)?;
        let failures = events.clone();
        // Keep OS pipe writes off the caller: a wedged renderer may stop reading entirely.
        thread::Builder::new()
            .name("upscale-stdin".into())
            .spawn(move || {
                for data in requests {
                    if let Err(e) = stdin.write_all(&data).and_then(|_| stdin.flush()) {
                        let _ = failures.send(Err(e));
                        break;
                    }
                }
            })?;
        thread::Builder::new()
            .name("upscale-stdout".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let item = read_message::<Event>(&mut reader);
                    let end = !matches!(item, Ok(Some(_)));
                    if events.send(item).is_err() || end {
                        break;
                    }
                }
            })?;
        loop {
            match client.receive(start, timeout)?.ok_or_else(disconnected)? {
                Event::Ready {
                    version,
                    algorithms,
                } => {
                    client.version = version;
                    client.algorithms = algorithms;
                    return Ok(client);
                }
                Event::Error {
                    message,
                    fatal: true,
                } => return Err(io::Error::other(message)),
                event => push(&mut client.startup_events, event)?,
            }
        }
    }

    fn send(&self, data: Vec<u8>) -> io::Result<()> {
        self.outgoing
            .as_ref()
            .ok_or_else(disconnected)?
            .try_send(data)
            .map_err(|_| disconnected())
    }

    fn receive(&self, start: Instant, timeout: Duration) -> Incoming {
        let remaining = timeout.checked_sub(start.elapsed()).ok_or_else(expired)?;
        self.incoming.recv_timeout(remaining).map_err(|e| match e {
            mpsc::RecvTimeoutError::Disconnected => disconnected(),
            mpsc::RecvTimeoutError::Timeout => expired(),
        })?
    }

    /// Events outside a command, e.g. frame statistics, focus changes or the source closing.
    pub fn poll(&mut self) -> Incoming {
        if self.outgoing.is_none() {
            return Err(disconnected());
        }
        let result = match self.incoming.try_recv() {
            Ok(Ok(None)) | Err(mpsc::TryRecvError::Disconnected) => Err(disconnected()),
            Ok(item) => item,
            Err(mpsc::TryRecvError::Empty) => Ok(None),
        };
        if result.is_err() {
            self.terminate();
        }
        result
    }

    /// The original helper processes commands in order. A trailing ping delimits even
    /// silent commands (exclusions, repeated stop) and preserves interleaved telemetry.
    pub fn exchange(&mut self, command: &Command, timeout: Duration) -> io::Result<Vec<Event>> {
        if matches!(command, Command::Quit) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Use shutdown for quit",
            ));
        }
        let start = Instant::now();
        let mut data = vec![];
        write_message(&mut data, command)?;
        let ping = matches!(command, Command::Ping);
        if !ping {
            write_message(&mut data, &Command::Ping)?;
        }
        let result = (|| {
            self.send(data)?;
            let mut events = vec![];
            loop {
                let event = self.receive(start, timeout)?.ok_or_else(disconnected)?;
                if event == Event::Pong {
                    if ping {
                        events.push(event);
                    }
                    return Ok(events);
                }
                push(&mut events, event)?;
            }
        })();
        if result.is_err() {
            self.terminate();
        }
        result
    }

    /// Drain through EOF so a final stopped event cannot be lost. Drop covers all failures.
    pub fn shutdown(mut self, timeout: Duration) -> io::Result<Vec<Event>> {
        let start = Instant::now();
        let mut data = vec![];
        write_message(&mut data, &Command::Quit)?;
        self.send(data)?;
        self.outgoing.take();
        let mut events = vec![];
        while let Some(event) = self.receive(start, timeout)? {
            push(&mut events, event)?;
        }
        loop {
            if let Some(status) = self.child.try_wait()? {
                if status.success() {
                    return Ok(events);
                }
                return Err(io::Error::other(format!("Upscaler exited with {status}")));
            }
            if start.elapsed() >= timeout {
                return Err(expired());
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn terminate(&mut self) {
        self.outgoing.take();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn push(events: &mut Vec<Event>, event: Event) -> io::Result<()> {
    if events.len() >= CAPACITY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Excessive upscaler events",
        ));
    }
    events.push(event);
    Ok(())
}

impl Drop for Client {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(windows)]
fn kill_on_close(child: &Child) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: the unnamed job is non-inheritable. Its only owning handle lives in Client.
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateJobObjectW returned a fresh, valid handle, transferred exactly once.
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: both handles remain owned and live. info is valid for this exact class and size.
    let assigned = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            std::mem::size_of_val(&info) as u32,
        ) != 0
            && AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0
    };
    if !assigned {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}
