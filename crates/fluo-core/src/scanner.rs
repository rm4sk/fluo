//! Read-only discovery and transactional library updates.
mod steam;
pub(crate) use steam::releases;
pub use steam::{ReleaseQuery, SteamSummary};
mod folder;
mod relocation;
pub use relocation::{PathChange, Relocation};
mod import;
pub use folder::FolderPlan;
pub(crate) use import::local;
pub use import::{Change, Proposal, ScanOptions, ScanPlan, Selection, executable_path};
mod candidates;
pub use candidates::{Candidate, Detection, detect_executables};
mod engine;
pub use engine::{Engine, detect_engine};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Discovery {
    pub folders: Vec<PathBuf>,
    pub unreadable: Vec<PathBuf>,
}

fn key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_owned())
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_lowercase()
}

fn skip(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Hidden, system and reparse points (junctions included).
        meta.file_attributes() & (0x2 | 0x4 | 0x400) != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

#[derive(Default, Clone)]
struct Entries {
    exe: bool,
    children: Vec<PathBuf>,
}

struct Walk<F> {
    excluded: BTreeSet<String>,
    cancelled: F,
    cache: BTreeMap<PathBuf, Entries>,
    found: BTreeMap<String, PathBuf>,
    unreadable: BTreeSet<PathBuf>,
}

impl<F: FnMut() -> bool> Walk<F> {
    fn check(&mut self) -> io::Result<()> {
        if (self.cancelled)() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        Ok(())
    }

    fn excluded(&self, path: &Path) -> bool {
        path.ancestors()
            .any(|parent| self.excluded.contains(&key(parent)))
    }

    fn read(&mut self, path: &Path) -> io::Result<Entries> {
        self.check()?;
        if let Some(known) = self.cache.get(path) {
            return Ok(known.clone());
        }
        let mut entries = Entries::default();
        let Ok(dir) = fs::read_dir(path) else {
            self.unreadable.insert(path.to_owned());
            return Ok(entries);
        };
        for entry in dir {
            self.check()?;
            let Ok(entry) = entry else {
                self.unreadable.insert(path.to_owned());
                continue;
            };
            let child = entry.path();
            let Ok(meta) = entry.metadata() else {
                self.unreadable.insert(child);
                continue;
            };
            if skip(&meta) {
                continue;
            }
            if meta.is_file()
                && child
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                entries.exe = true;
            } else if meta.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with('$')
                    && !name.eq_ignore_ascii_case("System Volume Information")
                    && !self.excluded.contains(&key(&child))
                {
                    entries.children.push(child);
                }
            }
        }
        self.cache.insert(path.to_owned(), entries.clone());
        Ok(entries)
    }

    fn has_exe(&mut self, dir: &Path, depth: u8) -> io::Result<bool> {
        let entries = self.read(dir)?;
        if entries.exe {
            return Ok(true);
        }
        if depth > 0 {
            for child in entries.children {
                if self.has_exe(&child, depth - 1)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn is_group(&mut self, children: &[PathBuf]) -> io::Result<bool> {
        let mut direct = 0;
        for sub in children {
            if self.read(sub)?.exe {
                direct += 1;
            } else if self.has_exe(sub, 1)? {
                return Ok(false);
            }
        }
        Ok(direct >= 2)
    }

    fn visit(&mut self, root: &Path, depth: u8, groups: u8) -> io::Result<()> {
        for dir in self.read(root)?.children {
            let entries = self.read(&dir)?;
            if groups > 0 && !entries.exe && self.is_group(&entries.children)? {
                self.visit(&dir, depth, groups - 1)?;
            } else if self.has_exe(&dir, depth)? {
                self.found.insert(key(&dir), dir);
            }
        }
        Ok(())
    }
}

/// Follow the 1.7.1 game/group distinction. Restrict traversal to the supplied roots.
/// An interrupted scan never returns a partial list for import.
pub fn find_game_folders(
    roots: &[PathBuf],
    excluded: &[PathBuf],
    depth: u8,
    cancelled: impl FnMut() -> bool,
) -> io::Result<Discovery> {
    let mut walk = Walk {
        excluded: excluded.iter().map(|p| key(p)).collect(),
        cancelled,
        cache: BTreeMap::new(),
        found: BTreeMap::new(),
        unreadable: BTreeSet::new(),
    };
    for root in roots {
        walk.check()?;
        if walk.excluded(root) {
            continue;
        }
        if !fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir() && !skip(&meta)) {
            walk.unreadable.insert(root.clone());
            continue;
        }
        walk.visit(root, depth.min(8), 2)?;
    }
    Ok(Discovery {
        folders: walk.found.into_values().collect(),
        unreadable: walk.unreadable.into_iter().collect(),
    })
}

/// Match the Fluo 1.7.1 move heuristic. This is a hint, not a unique identifier.
pub fn fingerprint(folder: &Path, exe_relative: Option<&str>, size: u64) -> String {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let title = crate::titles::normalize(&name);
    let executable = exe_relative.unwrap_or_default().to_lowercase();
    format!("{title}|{executable}|{size}")
}
