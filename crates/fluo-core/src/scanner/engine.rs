use super::skip;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Engine {
    pub name: &'static str,
    /// Lowercase executable stems, without ".exe". These are hints, not launch instructions.
    pub hints: BTreeSet<String>,
}

impl Engine {
    fn new(name: &'static str, hints: &[&str]) -> Self {
        Self {
            name,
            hints: hints.iter().map(|s| s.to_string()).collect(),
        }
    }
}

#[derive(Default)]
struct Markers {
    files: BTreeSet<String>,
    dirs: BTreeMap<String, PathBuf>,
}

impl Markers {
    fn read(path: &Path) -> io::Result<Self> {
        let mut result = Self::default();
        for entry in fs::read_dir(path)? {
            let item = entry?;
            let meta = item.metadata()?;
            if skip(&meta) {
                continue;
            }
            let key = item.file_name().to_string_lossy().to_lowercase();
            if meta.is_dir() {
                result.dirs.insert(key, item.path());
            } else if meta.is_file() {
                result.files.insert(key);
            }
        }
        Ok(result)
    }

    fn child(&self, name: &str) -> Self {
        self.dirs
            .get(name)
            .and_then(|path| Self::read(path).ok())
            .unwrap_or_default()
    }

    fn matches(&self, prefix: &str, suffix: &str) -> bool {
        self.files
            .iter()
            .any(|v| v.starts_with(prefix) && v.ends_with(suffix))
    }
}

/// Keep more specific marker sets ahead of generic runtimes and archive types.
/// In particular Scene.pck belongs to SiglusEngine, not the general Godot rule.
pub fn detect_engine(folder: &Path) -> io::Result<Engine> {
    if skip(&fs::symlink_metadata(folder)?) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unsupported game directory",
        ));
    }
    let root = Markers::read(folder)?;
    let file = |s: &str| root.files.contains(s);
    let dir = |s: &str| root.dirs.contains_key(s);
    let suffix = |s: &str| root.matches("", s);
    let exe = |s: &str| root.matches(s, ".exe");
    if dir("renpy") && dir("game") {
        let hints = root
            .files
            .iter()
            .filter_map(|s| s.strip_suffix(".py"))
            .map(str::to_owned)
            .collect();
        return Ok(Engine {
            name: "Ren'Py",
            hints,
        });
    }

    let mut unity = file("unityplayer.dll");
    let mut hints = BTreeSet::new();
    for name in root.dirs.keys() {
        if let Some(stem) = name.strip_suffix("_data") {
            hints.insert(stem.to_owned());
            if !unity {
                let data = root.child(name);
                unity =
                    data.files.contains("globalgamemanagers") || data.files.contains("maindata");
            }
        }
    }
    if unity {
        return Ok(Engine {
            name: "Unity",
            hints,
        });
    }
    if suffix(".xp3") {
        return Ok(Engine::new(
            "KiriKiri",
            &["krkr", "krkrz", "tvpwin32", "kirikiri"],
        ));
    }
    if file("nscript.dat") || suffix(".nsa") || file("0.txt") || file("00.txt") {
        let name = if exe("onscripter") {
            "ONScripter"
        } else {
            "NScripter"
        };
        return Ok(Engine::new(
            name,
            &[
                "nscr",
                "nscripter",
                "onscripter",
                "onscripter-en",
                "onscripter-ru",
            ],
        ));
    }

    let mz = root.child("js").files.contains("rmmz_core.js");
    if mz
        || (dir("www")
            && (file("nw.dll") || root.child("www").child("js").files.contains("rpg_core.js")))
    {
        return Ok(Engine::new(
            if mz { "RPG Maker MZ" } else { "RPG Maker MV" },
            &["game"],
        ));
    }
    if suffix(".rgss3a")
        || suffix(".rgss2a")
        || suffix(".rgssad")
        || root.matches("rgss", ".dll")
        || (file("game.ini") && file("game.exe"))
    {
        return Ok(Engine::new("RPG Maker (RGSS)", &["game"]));
    }
    if file("rpg_rt.ldb") || file("rpg_rt.exe") {
        return Ok(Engine::new("RPG Maker 2000/2003", &["rpg_rt"]));
    }
    let resources = root.child("resources");
    Ok(
        if dir("tyrano")
            || resources
                .child("app")
                .child("tyrano")
                .files
                .contains("tyrano.js")
            || (file("package.nw") && file("nw.dll"))
        {
            Engine::new("TyranoBuilder", &[])
        } else if resources.files.contains("app.asar") || resources.dirs.contains_key("app") {
            Engine::new("Electron", &[])
        } else if file("nw.dll") || file("package.nw") {
            Engine::new("NW.js", &[])
        } else if file("scene.pck") || exe("siglusengine") {
            Engine::new("SiglusEngine", &["siglusengine"])
        } else if file("seen.txt") || exe("reallive") {
            Engine::new("RealLive", &["reallive"])
        } else if file("cs2.exe") || file("cs2conf.dll") || (suffix(".int") && file("startup.xml"))
        {
            Engine::new("CatSystem2", &[])
        } else if file("bgi.exe") || file("bgi.gdb") || file("sysgrp.arc") {
            Engine::new("BGI / Ethornell", &["bgi"])
        } else if suffix(".pfs") || suffix(".pfs.000") {
            Engine::new("Artemis", &[])
        } else if file("data.wolf") || root.child("data").matches("", ".wolf") {
            Engine::new("WOLF RPG Editor", &["game"])
        } else if suffix(".vndat") || exe("lightapp") {
            Engine::new("Light.vn", &[])
        } else if suffix(".pck") {
            Engine::new("Godot", &[])
        } else if suffix(".ypf") {
            Engine::new("YU-RIS", &[])
        } else if root.child("engine").dirs.contains_key("binaries") {
            Engine::new("Unreal Engine", &[])
        } else if suffix(".arc") && file("advhd.exe") {
            Engine::new("AdvHD (WillPlus)", &["advhd"])
        } else if suffix(".arc") && suffix(".mjo") {
            Engine::new("Majiro", &[])
        } else if suffix(".pack") && dir("gamedata") {
            Engine::new("QLIE", &[])
        } else if suffix(".lib") && exe("malie") {
            Engine::new("Malie", &[])
        } else {
            Engine::new("Неизвестно", &[])
        },
    )
}
