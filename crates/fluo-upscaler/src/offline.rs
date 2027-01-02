use crate::{
    Result,
    gpu::Gpu,
    layout::{Size, layout},
};
use image::{ImageReader, Rgba, RgbaImage};
use std::path::Path;

pub fn render(
    input: &Path,
    output: &Path,
    canvas: Size,
    id: &str,
    sharpness: f32,
    mode: &str,
) -> Result<()> {
    if !sharpness.is_finite() {
        return Err("Non-finite sharpness".into());
    }
    let mut reader = ImageReader::open(input)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let source = reader.decode()?.into_rgba8();
    let src = Size::new(source.width(), source.height())?;
    let dst = layout(src, canvas, [0, 0], mode)?;
    let mut gpu = Gpu::new()?;
    if let Ok(name) = gpu.adapter() {
        eprintln!("D3D11: {name}");
    }
    let pixels = gpu.scale(&source, src, dst.size, id, sharpness)?;
    save(output, canvas, dst, pixels)
}

pub fn capture(
    window: crate::gpu::capture::Window,
    output: &Path,
    method: &str,
    count_ms: u32,
    scale: Option<(Size, &str, f32, &str)>,
) -> Result<()> {
    use crate::gpu::capture::Capture;
    use std::time::{Duration, Instant};
    let mut gpu = Gpu::new()?;
    let mut source = Capture::new(&mut gpu, window, method)?;
    let started = Instant::now();
    while !source.poll(&gpu)? {
        if started.elapsed() >= Duration::from_secs(3) {
            return Err("Capture timed out".into());
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let mut changes = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(count_ms.into()) {
        if source.poll(&gpu)? {
            changes += 1;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let frame = source.frame().ok_or("Missing frame")?;
    let src = frame.size();
    eprintln!("{} {}x{} changes={changes}", source.method(), src.w, src.h);
    if let Some((canvas, id, sharpness, mode)) = scale {
        let dst = layout(src, canvas, [0, 0], mode)?;
        save(
            output,
            canvas,
            dst,
            frame.scaled(&mut gpu, dst.size, id, sharpness)?,
        )
    } else {
        save(
            output,
            src,
            layout(src, src, [0, 0], "fit")?,
            frame.pixels(&gpu)?,
        )
    }
}

fn save(
    output: &Path,
    canvas: Size,
    dst: crate::layout::Destination,
    pixels: Vec<u8>,
) -> Result<()> {
    let [w, h] = dst.size.pair();
    let image = RgbaImage::from_raw(w, h, pixels).ok_or("Unexpected frame size")?;
    let result = if dst.size == canvas {
        image
    } else {
        let mut bg = RgbaImage::from_pixel(canvas.w, canvas.h, Rgba([0, 0, 0, 255]));
        image::imageops::replace(&mut bg, &image, dst.x.into(), dst.y.into());
        bg
    };
    if let Some(dir) = output.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    result.save_with_format(output, image::ImageFormat::Png)?;
    Ok(())
}
