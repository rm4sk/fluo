//! Translation of the three bundled Anime4K v3.2 CNN hook shaders, not a general GLSL parser.
use super::{Shader, source};
use crate::Result;
use regex::Regex;
use std::fmt::Write;
use std::sync::LazyLock;

pub struct Layer {
    pub binds: Vec<String>,
    pub save: String,
    pub shader: Shader,
    pub factor: u32,
}

pub fn layers(id: &str) -> Result<Vec<Layer>> {
    let text = match id {
        "anime4k_s" => source!("Anime4K_Upscale_CNN_x2_S.glsl"),
        "anime4k_m" => source!("Anime4K_Upscale_CNN_x2_M.glsl"),
        "anime4k_l" => source!("Anime4K_Upscale_CNN_x2_L.glsl"),
        _ => return Err("Unknown Anime4K model".into()),
    };
    text.split("//!DESC ")
        .skip(1)
        .map(|block| {
            let mut lines = block.lines();
            let name = lines.next().ok_or("Missing shader name")?.trim();
            let mut binds = Vec::new();
            let mut save = "";
            let mut shape = ["", ""];
            let mut body = String::new();
            for line in lines {
                if let Some(directive) = line.strip_prefix("//!") {
                    let (key, value) = directive
                        .split_once(' ')
                        .ok_or("Malformed hook directive")?;
                    let value = value.trim();
                    match key {
                        "BIND" => binds.push(value.to_owned()),
                        "SAVE" => save = value,
                        "WIDTH" => shape[0] = value,
                        "HEIGHT" => shape[1] = value,
                        "HOOK" | "COMPONENTS" | "WHEN" => {}
                        _ => return Err(format!("Unsupported directive {key}").into()),
                    }
                } else {
                    writeln!(body, "{line}")?;
                }
            }
            // All convolutions keep the original grid. Only depth-to-space doubles both axes.
            let factor = if save == "MAIN" { 2 } else { 1 };
            let suffix = if factor == 2 { " 2 *" } else { "" };
            if save.is_empty()
                || !(1..=8).contains(&binds.len())
                || !shape[0].ends_with(&format!(".w{suffix}"))
                || !shape[1].ends_with(&format!(".h{suffix}"))
            {
                return Err(format!("Unsupported hook geometry {name}").into());
            }
            let shader = Shader::new(name, "main", convert(&body, &binds)?);
            Ok(Layer {
                binds,
                save: save.into(),
                shader,
                factor,
            })
        })
        .collect()
}

fn convert(body: &str, binds: &[String]) -> Result<String> {
    static MATRIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"mat4\(([^()]*)\)\s*\*\s*(go_\d+\([^()]*\)|g_\d+)").unwrap());
    static SPLAT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bvec([234])\(\s*([^,()]+?)\s*\)").unwrap());
    // GLSL stores matrix constructor columns, HLSL rows. Preserve the weights and reverse mul.
    let body = MATRIX.replace_all(body, "mul($2, float4x4($1))");
    if body.contains("mat4(") {
        return Err("Unsupported Anime4K matrix expression".into());
    }
    let body = SPLAT
        .replace_all(&body, "((float$1)($2))")
        .replace("ivec", "int")
        .replace("vec", "float")
        .replace("fract(", "frac(")
        .replace("mix(", "lerp(");
    let mut source = String::from("static float2 g_pos;\n");
    for (i, n) in binds.iter().enumerate() {
        writeln!(
            source,
            "Texture2D {n}_raw : register(t{i});
#define {n}_pos g_pos
#define {n}_size (inSize[{i}].xy)
#define {n}_pt (inSize[{i}].zw)
#define {n}_tex(p) ({n}_raw.SampleLevel(samLinear, (p), 0))
#define {n}_texOff(off) {n}_tex(g_pos + (off) * {n}_pt)"
        )?;
    }
    writeln!(
        source,
        "#define HOOKED_pos g_pos\n{body}\nfloat4 main(VSOut i) : SV_TARGET {{ g_pos = i.uv; return hook(); }}"
    )?;
    Ok(format!("{}\n{source}", super::COMMON))
}
