use crate::{Result, layout::Size};
use std::collections::HashMap;
use std::sync::Arc;
mod anime;

macro_rules! source {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../Fluo.Upscaler/Shaders/",
            $file
        ))
    };
}
use source;
pub const COMMON: &str = source!("Common.hlsl");

#[derive(Clone)]
pub struct Shader {
    pub name: String,
    pub entry: &'static str,
    pub source: Arc<str>,
}
impl Shader {
    pub fn cursor(invert: bool) -> Self {
        Self::basic(if invert {
            "CursorInvert"
        } else {
            "CursorNormal"
        })
    }
    pub fn difference() -> Self {
        Self::new(
            "Diff",
            "main",
            source!("Diff.hlsl").replace("#include \"Common.hlsl\"", COMMON),
        )
    }
    fn new(name: &str, entry: &'static str, src: String) -> Self {
        Self {
            name: name.into(),
            entry,
            source: src.into(),
        }
    }
    fn basic(entry: &'static str) -> Self {
        let text = match entry {
            "CursorNormal" | "CursorInvert" => source!("Cursor.hlsl"),
            "CatmullRom" | "Lanczos3" => source!("Resample.hlsl"),
            _ => source!("Basic.hlsl"),
        };
        Self::new(
            entry,
            entry,
            text.replace("#include \"Common.hlsl\"", COMMON),
        )
    }
    fn fsr(name: &str, src: &str) -> Self {
        Self::new(
            name,
            "main",
            src.replace("#include \"Common.hlsl\"", COMMON)
                .replace("#include \"ffx_a.h\"", source!("ffx_a.h"))
                .replace("#include \"ffx_fsr1.h\"", source!("ffx_fsr1.h")),
        )
    }
}

/// Texture 0 is the uploaded image, texture n + 1 is the result of pass n.
pub struct Pass {
    pub shader: Shader,
    pub inputs: Vec<usize>,
    pub size: Size,
    pub constants: [f32; 68],
}
fn dimensions(s: Size) -> [f32; 4] {
    let (w, h) = (s.w as f32, s.h as f32);
    [w, h, 1. / w, 1. / h]
}
struct Plan {
    src: Size,
    passes: Vec<Pass>,
}
impl Plan {
    fn size(&self, slot: usize) -> Size {
        if slot == 0 {
            self.src
        } else {
            self.passes[slot - 1].size
        }
    }
    fn add(&mut self, shader: Shader, inputs: Vec<usize>, size: Size) -> &mut [f32; 68] {
        // PassCB in Common.hlsl. Output, eight input sizes, uint4[4], float4[4].
        let mut constants = [0.0; 68];
        constants[..4].copy_from_slice(&dimensions(size));
        for (i, &slot) in inputs.iter().enumerate() {
            constants[4 + i * 4..8 + i * 4].copy_from_slice(&dimensions(self.size(slot)));
        }
        self.passes.push(Pass {
            shader,
            inputs,
            size,
            constants,
        });
        &mut self.passes.last_mut().unwrap().constants
    }

    fn resize(&mut self, entry: &'static str, dst: Size) {
        let index = self.passes.len();
        let src = self.size(index);
        let entry = if src == dst && entry != "Nearest" {
            "Copy"
        } else {
            entry
        };
        let cb = self.add(Shader::basic(entry), vec![index], dst);
        cb[52] = (src.w as f32 / dst.w as f32).clamp(1., 4.);
        cb[53] = (src.h as f32 / dst.h as f32).clamp(1., 4.);
        cb[54] = if dst.w >= src.w && dst.h >= src.h {
            1.
        } else {
            0.
        };
    }

    fn fsr(&mut self, dst: Size, sharpness: f32) {
        if dst.w < self.src.w || dst.h < self.src.h {
            self.resize("Lanczos3", dst);
            return;
        }
        let [w, h, x, y] = dimensions(self.src);
        let [_, _, dx, dy] = dimensions(dst);
        let cb = self.add(
            Shader::fsr("FSR-EASU", source!("FsrEasu.hlsl")),
            vec![0],
            dst,
        );
        cb[36..52].copy_from_slice(&[
            w * dx,
            h * dy,
            0.5 * w * dx - 0.5,
            0.5 * h * dy - 0.5,
            x,
            y,
            x,
            -y,
            -x,
            2. * y,
            x,
            2. * y,
            0.,
            4. * y,
            0.,
            0.,
        ]);
        if sharpness > 0.001 {
            let cb = self.add(
                Shader::fsr("FSR-RCAS", source!("FsrRcas.hlsl")),
                vec![1],
                dst,
            );
            let gain = 2_f32.powf(-2. * (1. - sharpness.clamp(0., 1.)));
            cb[36] = gain;
            // gain is in [0.25,1]. Convert the normalized value to binary16, ties to even.
            let bits = gain.to_bits() - (112 << 23);
            let half = (bits + 0xfff + ((bits >> 13) & 1)) >> 13;
            cb[37] = f32::from_bits(half | (half << 16));
        }
    }

    fn cnn(&mut self, id: &str, dst: Size) -> Result<()> {
        let factor = (dst.w as f64 / self.src.w as f64).max(dst.h as f64 / self.src.h as f64);
        if factor <= 1.2 {
            self.resize("Lanczos3", dst);
            return Ok(());
        }
        let layers = anime::layers(id)?;
        let stages = if factor > 2.4 { 2 } else { 1 };
        for _ in 0..stages {
            let last = self.passes.len();
            let base = self.size(last);
            let mut slots = HashMap::from([("MAIN", last)]);
            for layer in &layers {
                let inputs = layer
                    .binds
                    .iter()
                    .map(|name| {
                        slots
                            .get(name.as_str())
                            .copied()
                            .ok_or("Unknown input texture")
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let size = Size::new(base.w * layer.factor, base.h * layer.factor)?;
                self.add(layer.shader.clone(), inputs, size);
                slots.insert(&layer.save, self.passes.len());
            }
            if slots["MAIN"] != self.passes.len() || layers.is_empty() {
                return Err("Missing depth-to-space pass".into());
            }
        }
        let last = self.size(self.passes.len());
        self.resize(
            if dst.w >= last.w && dst.h >= last.h {
                "Lanczos3"
            } else {
                "CatmullRom"
            },
            dst,
        );
        Ok(())
    }
}

pub fn build(id: &str, src: Size, dst: Size, sharpness: f32) -> Result<Vec<Pass>> {
    let mut plan = Plan {
        src,
        passes: vec![],
    };
    match id {
        "nearest" => plan.resize("Nearest", dst),
        "bilinear" => plan.resize("Bilinear", dst),
        "bicubic" => plan.resize("CatmullRom", dst),
        "lanczos" => plan.resize("Lanczos3", dst),
        "fsr" => plan.fsr(dst, sharpness),
        "anime4k_s" | "anime4k_m" | "anime4k_l" => plan.cnn(id, dst)?,
        _ => return Err(format!("Unknown algorithm {id}").into()),
    }
    Ok(plan.passes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn size(w: u32, h: u32) -> Size {
        Size::new(w, h).unwrap()
    }
    #[test]
    fn anime_binds_only_existing_inputs_and_repeats_above_2_4() {
        for (id, n) in [("anime4k_s", 5), ("anime4k_m", 9), ("anime4k_l", 10)] {
            for (width, count) in [(120, 0), (121, 1), (240, 1), (241, 2)] {
                let passes = build(id, size(100, 75), size(width, 90), 0.3).unwrap();
                assert_eq!(passes.len(), count * n + 1);
                for (i, p) in passes.iter().enumerate() {
                    assert!(!p.shader.source.contains("mat4("));
                    assert!(!p.shader.source.contains("#include"));
                    assert!((1..=8).contains(&p.inputs.len()));
                    assert!(p.inputs.iter().all(|slot| *slot <= i));
                }
                if count == 2 {
                    assert_eq!(passes[n].inputs, [n]);
                    assert_eq!(passes[n * 2 - 1].size, size(400, 300));
                }
            }
        }
    }
    #[test]
    fn shader_parameters_match_the_68_dword_constant_buffer() {
        let src = size(16, 12);
        let dst = size(32, 24);
        let p = build("fsr", src, dst, 0.5).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].inputs, [1]);
        assert_eq!(p[0].constants.len(), 68);
        assert_eq!(&p[0].constants[0..2], &[32.0, 24.0]);
        assert_eq!(&p[0].constants[4..6], &[16.0, 12.0]);
        assert_eq!(&p[0].constants[36..40], &[0.5, 0.5, -0.25, -0.25]);
        assert_eq!(p[1].constants[36], 0.5);
        assert_eq!(p[1].constants[37].to_bits(), 0x38003800);
        assert_eq!(build("fsr", src, dst, 0.0).unwrap().len(), 1);
    }
    #[test]
    fn downscale_and_identity_follow_the_reference_fallbacks() {
        let src = size(200, 40);
        for id in ["fsr", "anime4k_l", "lanczos"] {
            let p = build(id, src, size(30, 40), 1.).unwrap();
            assert_eq!(p[0].shader.entry, "Lanczos3");
            assert_eq!(&p[0].constants[52..55], &[4., 1., 0.]);
        }
        assert_eq!(
            build("bicubic", src, src, 0.).unwrap()[0].shader.entry,
            "Copy"
        );
        assert!(build("missing", src, src, 0.).is_err());
    }
}
