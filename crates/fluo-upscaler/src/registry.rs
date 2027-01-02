use crate::{Result, effects, gpu::Gpu, layout::Size};
use fluo_upscale::Algorithm;

// Names and descriptions are part of the v1.7.1 command-line interface.
const ALGORITHMS: [(&str, &str, &str); 8] = [
    (
        "nearest",
        "Nearest / Integer",
        "Pixel-exact nearest-neighbour scaling (best with integer scale mode).",
    ),
    ("bilinear", "Bilinear", "Cheapest smooth scaling."),
    (
        "bicubic",
        "Bicubic (Catmull-Rom)",
        "Sharper than bilinear, mild ringing.",
    ),
    (
        "lanczos",
        "Lanczos3",
        "Sharp 6-tap windowed sinc with anti-ringing clamp.",
    ),
    (
        "fsr",
        "AMD FSR 1.0",
        "AMD FidelityFX Super Resolution 1.0 (EASU upscaling + RCAS sharpening).",
    ),
    (
        "anime4k_s",
        "Anime4K CNN x2 (S)",
        "Anime4K v3.2 CNN x2 upscaler, small/fast; then Lanczos to the target size.",
    ),
    (
        "anime4k_m",
        "Anime4K CNN x2 (M)",
        "Anime4K v3.2 CNN x2 upscaler, medium; then Lanczos to the target size.",
    ),
    (
        "anime4k_l",
        "Anime4K CNN x2 (L)",
        "Anime4K v3.2 CNN x2 upscaler, large/best quality; then Lanczos to the target size.",
    ),
];

pub fn list(mut gpu: Option<&mut Gpu>, mut warn: impl FnMut(String)) -> Vec<Algorithm> {
    ALGORITHMS
        .iter()
        .map(|&(id, name, description)| {
            let available = gpu.as_deref_mut().is_some_and(|gpu| match probe(gpu, id) {
                Ok(()) => true,
                Err(e) => {
                    warn(format!("{id}: {e}"));
                    false
                }
            });
            Algorithm {
                id: id.into(),
                name: name.into(),
                description: description.into(),
                available,
            }
        })
        .collect()
}

fn probe(gpu: &mut Gpu, id: &str) -> Result<()> {
    let size = Size::new(16, 16)?;
    // Identity needs Copy. A 1.5x resize exercises RCAS and CNN + Catmull-Rom,
    // a reduction checks Lanczos for the FSR and CNN fallback paths.
    gpu.shader(&effects::build("bilinear", size, size, 0.)?[0].shader)?;
    for side in [24, 8] {
        for pass in effects::build(id, size, Size::new(side, side)?, 0.3)? {
            gpu.shader(&pass.shader)?;
        }
    }
    Ok(())
}
