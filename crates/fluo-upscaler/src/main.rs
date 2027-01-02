type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
mod effects;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod host;
mod layout;
#[cfg(windows)]
mod offline;
#[cfg(windows)]
mod pointer;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod session;

#[cfg(windows)]
fn main() -> Result<()> {
    use std::{env, path::Path};
    use windows::Win32::{
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
    };
    struct Runtime;
    impl Drop for Runtime {
        fn drop(&mut self) {
            // SAFETY: this guard is local to the initializing main thread.
            unsafe {
                RoUninitialize();
            }
        }
    }
    // SAFETY: called before any window or capture API on this thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _runtime = Runtime;
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let value = |key: &str| {
        args.windows(2)
            .find(|a| a[0] == key)
            .map(|a| a[1].as_os_str())
    };
    let text = |key: &str| value(key).and_then(|v| v.to_str());
    if let Some(dir) = value("--shader-cache") {
        gpu::cache::configure(Path::new(dir));
    }
    if args.iter().any(|a| a == "--cursor-test") {
        return gpu::cursor::diagnostic(Path::new(value("--out").ok_or("Missing --out")?));
    }
    if args.iter().any(|a| a == "--ipc") {
        let parent = text("--parent-pid").map(str::parse).transpose()?;
        let log = value("--log").and_then(|path| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok()
        });
        // Never block on an unread stderr in IPC mode.
        if host::run(parent, log).is_err() {
            std::process::exit(1);
        }
        return Ok(());
    }
    let demo = args.iter().any(|a| a == "--demo");
    if demo || args.iter().any(|a| a == "--capture-test") {
        let handle = text("--hwnd").ok_or("Missing --hwnd")?;
        let hwnd = if let Some(hex) = handle
            .strip_prefix("0x")
            .or_else(|| handle.strip_prefix("0X"))
        {
            i64::from_str_radix(hex, 16)?
        } else {
            handle.parse()?
        };
        if demo {
            return session::demo(
                fluo_upscale::Start {
                    hwnd,
                    settings: fluo_upscale::Settings {
                        algorithm: text("--algorithm").unwrap_or("fsr").into(),
                        capture_method: text("--capture").unwrap_or("auto").into(),
                        scale_mode: text("--scale-mode").unwrap_or("fit").into(),
                        sharpness: text("--sharpness").unwrap_or("0.3").parse()?,
                        ..Default::default()
                    },
                },
                text("--seconds").unwrap_or("3").parse()?,
            );
        }
        let window = gpu::capture::Window::new(hwnd)?;
        let output = Path::new(value("--out").ok_or("Missing --out")?);
        let scale = if let (Some(id), Some(w), Some(h)) =
            (text("--algorithm"), text("--width"), text("--height"))
        {
            Some((
                layout::Size::new(w.parse()?, h.parse()?)?,
                id,
                text("--sharpness").unwrap_or("0.3").parse()?,
                text("--scale-mode").unwrap_or("fit"),
            ))
        } else {
            None
        };
        return offline::capture(
            window,
            output,
            text("--capture").unwrap_or("wgc"),
            text("--count-frames").unwrap_or("0").parse()?,
            scale,
        );
    }
    if args.iter().any(|a| a == "--list-algorithms") {
        let mut device = gpu::Gpu::new().map_err(|e| eprintln!("{e}")).ok();
        let list = registry::list(device.as_mut(), |w| eprintln!("{w}"));
        println!("{}", serde_json::to_string(&list)?);
        return Ok(());
    }
    if let Some(input) = value("--image") {
        let output = value("--out").ok_or("Missing --out")?;
        let canvas = layout::Size::new(
            text("--width").ok_or("Missing --width")?.parse()?,
            text("--height").ok_or("Missing --height")?.parse()?,
        )?;
        return offline::render(
            Path::new(input),
            Path::new(output),
            canvas,
            text("--algorithm").unwrap_or("fsr"),
            text("--sharpness").unwrap_or("0.3").parse()?,
            text("--scale-mode").unwrap_or("fit"),
        );
    }
    Err("Expected --list-algorithms or --image FILE --out FILE --width W --height H".into())
}

#[cfg(not(windows))]
fn main() -> Result<()> {
    Err("D3D11 requires Windows".into())
}
