//! Exercise the v1.7.1 client contract. Use an isolated TEMP and a trusted test build.
//! An optional fixture window must be on a disposable desktop: scaling covers its monitor.
use fluo_upscale::{Client, Command, Event, Rect, Settings, Start, Update};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

const WAIT: Duration = Duration::from_secs(10);
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let exe = args
        .next()
        .ok_or("Pass a trusted build of Fluo.Upscaler.exe")?;
    let mut client = Client::launch(Path::new(&exe), Duration::from_secs(30))?;
    let available: Vec<_> = client
        .algorithms
        .iter()
        .filter(|a| a.available)
        .map(|a| a.id.as_str())
        .collect();
    println!(
        "ready {}: {}/{} {:?}",
        client.version,
        available.len(),
        client.algorithms.len(),
        available
    );
    for id in [
        "nearest",
        "bilinear",
        "bicubic",
        "lanczos",
        "fsr",
        "anime4k_s",
        "anime4k_m",
        "anime4k_l",
    ] {
        assert!(client.algorithms.iter().any(|a| a.id == id), "Missing {id}");
    }
    assert!(
        client
            .exchange(&Command::Ping, WAIT)?
            .contains(&Event::Pong)
    );
    println!("pong");
    if let Some(flag) = args.next() {
        if flag != "--fixture" {
            return Err("Expected --fixture HWND NEW_OUTPUT_DIR".into());
        }
        let hwnd = args
            .next()
            .ok_or("Missing HWND")?
            .to_string_lossy()
            .parse::<i64>()?;
        let dir = args.next().ok_or("Missing output dir")?;
        if hwnd == 0 || args.next().is_some() {
            return Err("Expected a nonzero test HWND and fresh directory".into());
        }
        fs::create_dir(&dir)?;
        run_fixture(&mut client, hwnd, Path::new(&dir))?;
    }
    client.shutdown(WAIT)?;
    println!("quit");
    Ok(())
}

fn run_fixture(client: &mut Client, hwnd: i64, dir: &Path) -> Result<()> {
    let settings = Settings {
        algorithm: "nearest".into(),
        capture_method: "gdi".into(),
        scale_mode: "stretch".into(),
        cursor_capture: false,
        draw_cursor: false,
        adjust_cursor_speed: false,
        target_width: 768,
        target_height: 430,
        ..Settings::default()
    };
    let events = client.exchange(&Command::Start(Start { hwnd, settings }), WAIT)?;
    assert!(
        events.iter().any(
            |e| matches!(e,Event::Started(i) if i.algorithm=="nearest" &&
        i.capture_method=="gdi" && (i.dst_width,i.dst_height)==(768,430))
        ),
        "{events:?}"
    );
    let exclusions = Command::SetExclusionRects {
        rects: vec![Rect {
            x: -30,
            y: 0,
            w: 240,
            h: 52,
        }],
    };
    let events = client.exchange(&exclusions, WAIT)?;
    assert!(
        !events.iter().any(|e| matches!(e, Event::Error { .. })),
        "{events:?}"
    );
    let events = client.exchange(
        &Command::Update(Update {
            algorithm: Some("bilinear".into()),
            target_width: Some(640),
            target_height: Some(360),
            ..Update::default()
        }),
        WAIT,
    )?;
    assert!(
        events.iter().any(
            |e| matches!(e,Event::Started(i) if i.algorithm=="bilinear" &&
        (i.dst_width,i.dst_height)==(640,360))
        ),
        "{events:?}"
    );
    println!("start, exclusions and partial update passed");
    let file = std::path::absolute(dir.join("Кадр-夏.png"))?;
    let path = file.to_str().ok_or("Expected UTF-8 test path")?.to_owned();
    let start = Instant::now();
    loop {
        let events = client.exchange(&Command::Screenshot { path: path.clone() }, WAIT)?;
        let Some(Event::Screenshot { ok, error, .. }) = events
            .iter()
            .find(|e| matches!(e,Event::Screenshot{path:p,..} if p==&path))
        else {
            return Err(format!("Missing screenshot response: {events:?}").into());
        };
        if *ok {
            break;
        }
        if start.elapsed() >= Duration::from_secs(3)
            || error.as_deref() != Some("No frame has been rendered yet")
        {
            return Err(format!("Screenshot failed: {events:?}").into());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let png = fs::read(file)?;
    assert_eq!(png.get(..8), Some(&b"\x89PNG\r\n\x1a\n"[..]));
    assert_eq!(png.get(16..20), Some(&640u32.to_be_bytes()[..]));
    assert_eq!(png.get(20..24), Some(&360u32.to_be_bytes()[..]));
    let events = client.exchange(&Command::Stop, WAIT)?;
    assert!(
        events.contains(&Event::Stopped {
            reason: "user".into()
        }),
        "{events:?}"
    );
    let events = client.exchange(&Command::Stop, WAIT)?;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Stopped { .. } | Event::Error { .. }))
    );
    println!("PNG 640x360, stop and repeated stop passed");
    Ok(())
}
