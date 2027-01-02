use super::{Engine, detect_engine, key, skip};
use crate::titles::{clean_folder_name, similarity};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub relative: String,
    pub size: u64,
    pub score: i32,
    pub reasons: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct Detection {
    pub engine: &'static str,
    pub candidates: Vec<Candidate>,
    pub confident: bool,
}

const EXCLUDED_PREFIXES: &[&str] = &[
    "unins",
    "setup",
    "install",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dxwebsetup",
    "directx",
    "dotnet",
    "crashhandler",
    "crashreport",
    "crashpad",
    "unitycrashhandler",
    "notification_helper",
    "update",
    "redist",
    "physx",
    "oalinst",
    "easyanticheat",
    "be_service",
    "7z",
    "winrar",
    "unrar",
    "python",
    "zsync",
    "nwjc",
    "payload",
    "chromedriver",
    "cefsharp.browsersubprocess",
    "vcruntime",
];
const PENALTIES: &[&str] = &[
    "config",
    "setting",
    "launcher",
    "patch",
    "tool",
    "editor",
    "regist",
    "lang",
    "manual",
    "readme",
    "benchmark",
    "debug",
    "server",
    "test",
    "sdk",
    "helper",
    "createshortcut",
    "dxtory",
];

fn support_dir(name: &str) -> bool {
    name.ends_with("_data")
        || matches!(
            name,
            "redist"
                | "_commonredist"
                | "directx"
                | "vcredist"
                | "__redist"
                | "lib"
                | "renpy"
                | "python"
                | "locales"
                | "swiftshader"
                | "monobleedingedge"
                | "mono"
                | "il2cpp_data"
                | "crashpad"
                | "savedata"
                | "save"
                | "saves"
                | "system volume information"
        )
        || name.starts_with('$')
}

fn rank(relative: &Path, depth: u8, size: u64, title: &str, engine: &Engine) -> Option<Candidate> {
    if !relative.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    let name = relative.file_stem()?.to_str()?.to_lowercase();
    if EXCLUDED_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
    {
        return None;
    }
    let mut reasons = Vec::new();
    let mut score = if depth == 0 {
        reasons.push("в корне папки");
        30
    } else {
        15 - i32::from(depth) * 5
    };
    if engine.hints.contains(&name) {
        score += 60;
        reasons.push("файл движка");
    }
    let resemblance = similarity(&name, title);
    if resemblance > 0.6 {
        score += (resemblance * 30.) as i32;
        reasons.push("похож на название папки");
    }
    if PENALTIES.iter().any(|term| name.contains(term)) {
        score -= 40;
        reasons.push("возможно, служебная программа");
    }
    if ["-32", "_32", "x86"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
    {
        score -= 10;
    }
    if matches!(name.as_str(), "game" | "start" | "play") {
        score += 10;
    }
    score += match size {
        20_000_001.. => 10,
        2_000_001.. => 6,
        0..150_000 => -5,
        _ => 0,
    };
    Some(Candidate {
        relative: relative.to_str()?.replace('/', "\\"),
        size,
        score,
        reasons,
    })
}

/// Rank local executable names and file metadata without opening or starting the executables.
pub fn detect_executables(
    folder: &Path,
    depth: u8,
    excluded: &[PathBuf],
    mut cancelled: impl FnMut() -> bool,
) -> io::Result<Detection> {
    let mut check = || {
        if cancelled() {
            Err(io::Error::from(io::ErrorKind::Interrupted))
        } else {
            Ok(())
        }
    };
    check()?;
    let excluded: BTreeSet<_> = excluded.iter().map(|p| key(p)).collect();
    if folder.ancestors().any(|p| excluded.contains(&key(p))) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let engine = detect_engine(folder)?;
    let title = clean_folder_name(&folder.file_name().unwrap_or_default().to_string_lossy());
    let mut todo = vec![(folder.to_owned(), 0)];
    let mut candidates = Vec::new();
    while let Some((dir, level)) = todo.pop() {
        check()?;
        for entry in fs::read_dir(dir)? {
            check()?;
            let entry = entry?;
            let metadata = entry.metadata()?;
            if skip(&metadata) {
                continue;
            }
            let path = entry.path();
            if metadata.is_dir() {
                if level < depth.min(8)
                    && !support_dir(&entry.file_name().to_string_lossy().to_lowercase())
                    && !excluded.contains(&key(&path))
                {
                    todo.push((path, level + 1));
                }
            } else if metadata.is_file()
                && let Ok(relative) = path.strip_prefix(folder)
                && let Some(candidate) = rank(relative, level, metadata.len(), &title, &engine)
            {
                candidates.push(candidate);
            }
        }
    }
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                a.relative
                    .encode_utf16()
                    .count()
                    .cmp(&b.relative.encode_utf16().count())
            })
            .then_with(|| a.relative.cmp(&b.relative))
    });
    let confident = match candidates.as_slice() {
        [] => false,
        [_] => true,
        [first, second, ..] => first.score - second.score >= 25,
    };
    Ok(Detection {
        engine: engine.name,
        candidates,
        confident,
    })
}
