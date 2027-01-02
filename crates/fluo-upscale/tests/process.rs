//! This test doubles as its own child process. No GPU, user window or system shell required.
use fluo_upscale::{Client, Command, Event, read_message, write_message};
use std::io::{self, Write};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(5);

fn peer() {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    if std::env::var_os("FLUO_TEST_ORPHAN").is_some() {
        write_message(
            &mut output,
            &Event::Ready {
                version: std::process::id().to_string(),
                algorithms: vec![],
            },
        )
        .unwrap();
        // A stuck renderer ignores both stdin EOF and its parent's PID.
        std::thread::sleep(Duration::from_secs(12));
        return;
    }
    write_message(
        &mut output,
        &Event::Ready {
            version: "1.0".into(),
            algorithms: vec![],
        },
    )
    .unwrap();
    while let Some(cmd) = read_message::<Command>(&mut input).unwrap() {
        match cmd {
            Command::Ping => write_message(&mut output, &Event::Pong).unwrap(),
            Command::Screenshot { path } if path == "stall" => {
                std::thread::sleep(Duration::from_secs(10))
            }
            Command::Screenshot { path } if path == "disconnect" => return,
            Command::Screenshot { path } if path == "bad" => {
                output.write_all(b"invalid\n").unwrap();
                output.flush().unwrap();
            }
            Command::Screenshot { path } => {
                write_message(
                    &mut output,
                    &Event::Paused {
                        reason: "focusLost".into(),
                    },
                )
                .unwrap();
                write_message(
                    &mut output,
                    &Event::Screenshot {
                        path,
                        ok: true,
                        error: None,
                    },
                )
                .unwrap();
            }
            Command::Quit => {
                write_message(
                    &mut output,
                    &Event::Stopped {
                        reason: "user".into(),
                    },
                )
                .unwrap();
                return;
            }
            _ => {}
        }
    }
}

fn launch() -> Client {
    Client::launch(&std::env::current_exe().unwrap(), LIMIT).unwrap()
}

#[cfg(windows)]
fn verify_job_cleanup() {
    use std::io::{BufRead, BufReader};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::{Command, Stdio};
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    let mut parent = Command::new(std::env::current_exe().unwrap())
        .arg("--abrupt-parent")
        .env("FLUO_TEST_ORPHAN", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(parent.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let pid = line.trim().parse::<u32>().unwrap();
    // SAFETY: request only wait access to this test's second-generation process.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(!handle.is_null());
    // SAFETY: the successful OpenProcess result is exclusively owned by this scope.
    let helper = unsafe { OwnedHandle::from_raw_handle(handle) };
    // SAFETY: helper remains live across both waits.
    let wait = |ms| unsafe { WaitForSingleObject(helper.as_raw_handle(), ms) };
    assert_eq!(wait(0), WAIT_TIMEOUT);
    drop(parent.stdin.take());
    assert!(parent.wait().unwrap().success());
    assert_eq!(wait(3000), WAIT_OBJECT_0, "upscaler outlived launcher");
}

fn main() {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--abrupt-parent")
    {
        let client = launch();
        println!("{}", client.version);
        io::stdout().flush().unwrap();
        io::stdin().read_line(&mut String::new()).unwrap();
        // Do not run any destructors. Windows must close the client's job.
        std::process::exit(0);
    }
    if std::env::args_os().nth(1).is_some_and(|s| s == "--ipc") {
        assert_eq!(std::env::args().nth(2).unwrap(), "--parent-pid");
        assert_ne!(std::env::args().nth(3).unwrap().parse::<u32>().unwrap(), 0);
        if let Some(flag) = std::env::args().nth(4) {
            assert_eq!(flag, "--shader-cache");
            assert_eq!(std::env::args().nth(5).unwrap(), r"C:\Test Cache\Шейдеры");
        }
        peer();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let mut client = Client::launch_with_cache(
        &exe,
        LIMIT,
        Some(std::path::Path::new(r"C:\Test Cache\Шейдеры")),
    )
    .unwrap();
    assert_eq!(client.version, "1.0");
    assert_eq!(
        client.exchange(&Command::Ping, LIMIT).unwrap(),
        [Event::Pong]
    );
    assert!(client.exchange(&Command::Stop, LIMIT).unwrap().is_empty());
    let path = String::from("Проба\\夏.png");
    assert_eq!(
        client
            .exchange(&Command::Screenshot { path: path.clone() }, LIMIT)
            .unwrap(),
        [
            Event::Paused {
                reason: "focusLost".into()
            },
            Event::Screenshot {
                path,
                ok: true,
                error: None
            }
        ]
    );
    assert!(client.poll().unwrap().is_none());
    assert_eq!(
        client.shutdown(LIMIT).unwrap(),
        [Event::Stopped {
            reason: "user".into()
        }]
    );

    for (name, kind) in [
        ("stall", io::ErrorKind::TimedOut),
        ("disconnect", io::ErrorKind::BrokenPipe),
        ("bad", io::ErrorKind::InvalidData),
    ] {
        let mut client = launch();
        let now = Instant::now();
        let result = client.exchange(
            &Command::Screenshot { path: name.into() },
            Duration::from_millis(500),
        );
        assert_eq!(result.unwrap_err().kind(), kind);
        assert!(
            client.exchange(&Command::Ping, LIMIT).is_err(),
            "late messages must not leak into a later request"
        );
        drop(client);
        assert!(now.elapsed() < LIMIT);
    }
    #[cfg(windows)]
    verify_job_cleanup();
    println!("Passed IPC process lifecycle, telemetry, framing, disconnect and timeout");
}
