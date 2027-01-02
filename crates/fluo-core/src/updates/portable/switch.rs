//! Offline transition between the original 1.7.1 files and a verified Rust ZIP.
//! The caller owns an idle application directory and the Windows instance mutex.
//! Neither archive supplies a write path. Leave Data, the portable marker and
//! unrelated files in place, including edits made since the last switch.
use super::*;
use crate::locations::Layout;
use std::path::PathBuf;
use tempfile::NamedTempFile;

const PENDING: &str = ".fluo-switch.pending";
const ZIP_SIZE: u64 = 127_758_613;
const ZIP_HASH: [u8; 32] = [
    0xa6, 0x23, 0xc1, 0xbc, 0xb0, 0x8a, 0x53, 0x02, 0x78, 0x8d, 0xce, 0xfd, 0x14, 0x3a, 0x8e, 0x84,
    0x4a, 0x9f, 0x90, 0x27, 0x77, 0x35, 0xa5, 0xeb, 0xac, 0x40, 0x3e, 0x0d, 0xfd, 0xa4, 0x51, 0xed,
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Original,
    Update,
}

enum Mode<'a> {
    Portable,
    Installed {
        uninstaller: &'a Path,
        local: &'a Path,
    },
}

// Keep all locks until the launcher has its normal name again.
struct Guards {
    _profile: Option<File>,
    _owner: File,
    _log: Option<File>,
}

impl Mode<'_> {
    fn acquire(&self, app: &Path) -> Result<Guards> {
        let Self::Installed { uninstaller, local } = self else {
            return Ok(Guards {
                _owner: lock(&app.join("portable.txt"))?.ok_or(MISMATCH)?,
                _profile: lock(&Layout::Portable.lock(&app.join("Data")))?,
                _log: None,
            });
        };
        let (layout, root) = Layout::stable(&app.join(FILES[0]), || Some(local.to_path_buf()))?;
        if !matches!(layout, Layout::Installed { .. })
            || regular(&app.join("FluoPreview.id"))?.is_some()
            || regular(&app.join("FluoPreview.build"))?.is_some()
        {
            return Err(MISMATCH);
        }
        let app = app.canonicalize()?;
        let local = local.canonicalize()?;
        for profile in [&root, &layout.previous(&root)] {
            let path = match fs::symlink_metadata(profile) {
                Ok(_) => {
                    local_directory(profile)?;
                    profile.canonicalize()?
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    local.join(profile.file_name().ok_or(MISMATCH)?)
                }
                Err(e) => return Err(e.into()),
            };
            if contains(&app, &path) || contains(&path, &app) {
                return Err(MISMATCH);
            }
        }
        let name = uninstaller
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(MISMATCH)?;
        let lower = name.to_ascii_lowercase();
        let number = lower
            .strip_prefix("unins")
            .and_then(|s| s.strip_suffix(".exe"))
            .ok_or(MISMATCH)?;
        if number.len() != 3 || !number.bytes().all(|n| n.is_ascii_digit()) {
            return Err(MISMATCH);
        }
        Ok(Guards {
            _owner: nonempty_lock(uninstaller)?,
            _log: Some(nonempty_lock(&uninstaller.with_extension("dat"))?),
            _profile: lock(&layout.lock(&root))?,
        })
    }
}

fn contains(parent: &Path, path: &Path) -> bool {
    path.ancestors()
        .any(|p| p.as_os_str().eq_ignore_ascii_case(parent.as_os_str()))
}

fn nonempty_lock(path: &Path) -> Result<File> {
    let file = lock(path)?.ok_or(MISMATCH)?;
    if file.metadata()?.len() == 0 {
        return Err(MISMATCH);
    }
    Ok(file)
}

// Only called on entries from the pinned 1.7.1 ZIP, never on a directory listing.
fn runtime_entry(name: &str) -> bool {
    name.ends_with(".dll")
        || matches!(
            name,
            "createdump.exe"
                | "Fluo.deps.json"
                | "Fluo.runtimeconfig.json"
                | "Upscaler/createdump.exe"
                | "Upscaler/Fluo.Upscaler.deps.json"
                | "Upscaler/Fluo.Upscaler.runtimeconfig.json"
        )
}

/// Previous program files. Stage the three replacements and the old runtime
/// for rollback. Keep the original guide, licenses and notices in place.
pub struct Original {
    folder: TempDir,
    files: [Option<Fingerprint>; FILES.len()],
    retained: Vec<(PathBuf, Fingerprint)>,
    runtime: Vec<(PathBuf, Fingerprint)>,
}

impl From<Stage> for Original {
    fn from(stage: Stage) -> Self {
        Self {
            folder: stage.folder,
            files: std::array::from_fn(|i| Some(stage.files[i])),
            retained: Vec::new(),
            runtime: Vec::new(),
        }
    }
}

impl Original {
    fn empty(folder: TempDir) -> Self {
        Self {
            folder,
            files: [None; FILES.len()],
            retained: Vec::new(),
            runtime: Vec::new(),
        }
    }

    /// Accept only the byte-identical Fluo-1.7.1-portable.zip.
    pub fn from_171(source: impl Read, scratch: &Path) -> Result<Self> {
        let mut zip = verified_zip(source, ZIP_SIZE, ZIP_HASH, scratch)?;
        if zip.len() != 677 || zip.has_duplicate_names() {
            return Err(BAD_PACKAGE);
        }
        let mut old = Self::empty(tempfile::tempdir_in(scratch)?);
        fs::create_dir(old.folder.path().join("Upscaler"))?;
        for i in 0..zip.len() {
            let item = zip.by_index(i)?;
            let name = item.name()?.replace('\\', "/");
            let name = name.strip_prefix("Fluo/").ok_or(BAD_PACKAGE)?;
            if !item.is_file()
                || item.is_symlink()
                || name
                    .split('/')
                    .any(|p| matches!(p, "" | "." | "..") || p.contains(':'))
            {
                return Err(BAD_PACKAGE);
            }
            if name == "portable.txt" {
                continue;
            }
            let size = item.size();
            if let Some(index) = FILES.iter().position(|&n| n == name) {
                let out = File::create_new(old.folder.path().join(FILES[index]))?;
                let hash = copy_exact(item, out, size)?;
                old.files[index] = Some(Fingerprint { size, hash });
            } else if runtime_entry(name) {
                let path = old.folder.path().join(name);
                fs::create_dir_all(path.parent().ok_or(BAD_PACKAGE)?)?;
                let hash = copy_exact(item, File::create_new(path)?, size)?;
                old.runtime.push((name.into(), Fingerprint { size, hash }));
            } else {
                let hash = copy_exact(item, io::sink(), size)?;
                old.retained.push((name.into(), Fingerprint { size, hash }));
            }
        }
        if old.retained.len() != 8 || old.runtime.len() != 665 || old.files[0].is_none() {
            return Err(BAD_PACKAGE);
        }
        Ok(old)
    }

    fn runtime_state(&self, app: &Path) -> Result<Vec<bool>> {
        self.runtime
            .iter()
            .map(|(name, expected)| {
                let source = self.folder.path().join(name);
                local_directory(source.parent().ok_or(MISMATCH)?)?;
                expected.verify(&source)?;
                let dest = app.join(name);
                let parent = dest.parent().ok_or(MISMATCH)?;
                match fs::symlink_metadata(parent) {
                    Ok(_) => local_directory(parent)?,
                    Err(e) if e.kind() == io::ErrorKind::NotFound && parent != app => {
                        return Ok(false);
                    }
                    Err(e) => return Err(e.into()),
                }
                match fingerprint(&dest)? {
                    None => Ok(false),
                    Some(found) if found == *expected => Ok(true),
                    Some(_) => Err(MISMATCH),
                }
            })
            .collect()
    }

    /// Supply the same two verified packages to retry after an interruption,
    /// or select the other target to reverse it. Never start either executable.
    /// This does not handle concurrent third-party writes to the app directory.
    pub fn switch(&self, app: &Path, update: &Stage, target: Target) -> Result<()> {
        self.run(app, Mode::Portable, update, target, |_| Ok(()))
    }

    /// Switch program files only. The native caller must verify the registered
    /// AppId, scope, version and uninstall path and supply the known local data
    /// folder. Never take either path from the WebView. This does not register
    /// an upgrade or change the uninstaller's list of owned files.
    pub fn switch_installed(
        &self,
        uninstaller: &Path,
        local: &Path,
        update: &Stage,
        target: Target,
    ) -> Result<()> {
        let app = uninstaller.parent().ok_or(MISMATCH)?;
        self.run(
            app,
            Mode::Installed { uninstaller, local },
            update,
            target,
            |_| Ok(()),
        )
    }

    fn run(
        &self,
        app: &Path,
        mode: Mode<'_>,
        update: &Stage,
        target: Target,
        checkpoint: impl Fn(usize) -> Result<()>,
    ) -> Result<()> {
        local_directory(app)?;
        local_directory(&app.join("Upscaler"))?;
        let _guards = mode.acquire(app)?;
        update.verify(update.path())?;
        local_directory(self.folder.path())?;
        local_directory(&self.folder.path().join("Upscaler"))?;
        for (name, fp) in FILES.iter().zip(&self.files) {
            if let Some(fp) = fp {
                fp.verify(&self.folder.path().join(name))?;
            }
        }
        for (name, fp) in &self.retained {
            let path = app.join(name);
            local_directory(path.parent().ok_or(MISMATCH)?)?;
            fp.verify(&path)?;
        }

        // A parked launcher is the only persistent transaction marker. The
        // hashes in the supplied archives tell us how far the copy progressed.
        let exe = app.join(FILES[0]);
        let parked = app.join(PENDING);
        let pending = regular(&parked)?.is_some();
        if pending == regular(&exe)?.is_some() {
            return Err(MISMATCH);
        }
        let path = |i| {
            if i == 0 && pending {
                parked.clone()
            } else {
                app.join(FILES[i])
            }
        };
        let mut changed = [false; FILES.len()];
        let mut original_matches = true;
        let mut update_matches = true;
        for (i, flag) in changed.iter_mut().enumerate() {
            let before = self.files[i];
            let after = Some(update.files[i]);
            let found = fingerprint(&path(i))?;
            if found != before && found != after {
                return Err(MISMATCH);
            }
            original_matches &= found == before;
            update_matches &= found == after;
            *flag = found
                != if target == Target::Update {
                    after
                } else {
                    before
                };
        }
        let present = self.runtime_state(app)?;
        let desired = target == Target::Original;
        if !pending {
            // Only 1.7.1 portable used robocopy without a marker.
            let legacy_copy = matches!(mode, Mode::Portable) && !self.retained.is_empty();
            let old = (original_matches || legacy_copy) && !present.contains(&false);
            let new = update_matches && !present.contains(&true);
            if !old && !new {
                return Err(MISMATCH);
            }
            if !changed.contains(&true) && !present.contains(&!desired) {
                return Ok(());
            }
            fs::rename(&exe, &parked)?;
        }
        checkpoint(0)?;
        for (i, ((name, fp), exists)) in self.runtime.iter().zip(present).enumerate() {
            if exists != desired {
                let dest = app.join(name);
                let parent = dest.parent().ok_or(MISMATCH)?;
                if desired && parent != app {
                    ensure_local_subdir(app, parent)?;
                }
                let source = self.folder.path().join(name);
                let wanted = desired.then_some(*fp);
                replace(&dest, &source, wanted, exists.then_some(*fp))?;
                if fingerprint(&dest)? != wanted {
                    return Err(MISMATCH);
                }
                // Remove now-empty legacy .NET locale folders; non-empty folders stay intact.
                if !desired {
                    prune_empty_subdirs(app, parent);
                }
            }
            checkpoint(i + 1)?;
        }
        // Change the launcher last. If any step fails the two versions may
        // be mixed on disk, but the normal launcher path is unavailable.
        for step in 1..=FILES.len() {
            let i = step % FILES.len();
            let dest = if i == 0 {
                parked.clone()
            } else {
                app.join(FILES[i])
            };
            let (source, wanted, other) = match target {
                Target::Update => (update.path(), Some(update.files[i]), self.files[i]),
                Target::Original => (self.folder.path(), self.files[i], Some(update.files[i])),
            };
            if changed[i] {
                replace(&dest, &source.join(FILES[i]), wanted, other)?;
            }
            if fingerprint(&dest)? != wanted {
                return Err(MISMATCH);
            }
            checkpoint(self.runtime.len() + step)?;
        }
        if regular(&exe)?.is_some() {
            return Err(MISMATCH);
        }
        fs::rename(parked, exe)?;
        Ok(())
    }
}

fn ensure_local_subdir(app: &Path, dir: &Path) -> Result<()> {
    let rel = dir.strip_prefix(app).map_err(|_| MISMATCH)?;
    let mut current = app.to_path_buf();
    for part in rel.components() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(_) => local_directory(&current)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
                local_directory(&current)?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn prune_empty_subdirs(app: &Path, dir: &Path) {
    let upscaler = app.join("Upscaler");
    let mut current = dir;
    while current != app && current != upscaler {
        if fs::remove_dir(current).is_err() {
            break;
        }
        let Some(parent) = current.parent() else {
            break;
        };
        current = parent;
    }
}

fn lock(path: &Path) -> Result<Option<File>> {
    if regular(path)?.is_none() {
        return Ok(None);
    }
    let file = File::open(path)?;
    file.try_lock()
        .map_err(|_| Error::Invalid("Закройте Fluo перед обновлением"))?;
    Ok(Some(file))
}

fn fingerprint(path: &Path) -> Result<Option<Fingerprint>> {
    let Some(size) = regular(path)? else {
        return Ok(None);
    };
    if size > MAX_FILE {
        return Err(MISMATCH);
    }
    let hash = copy_exact(File::open(path)?, io::sink(), size)?;
    Ok(Some(Fingerprint { size, hash }))
}

fn replace(
    dest: &Path,
    source: &Path,
    wanted: Option<Fingerprint>,
    other: Option<Fingerprint>,
) -> Result<()> {
    let Some(fp) = wanted else {
        // Only a byte-identical Rust-only payload can be removed on rollback.
        other.ok_or(MISMATCH)?.verify(dest)?;
        fs::remove_file(dest)?;
        return Ok(());
    };
    let mut temp = NamedTempFile::new_in(dest.parent().ok_or(MISMATCH)?)?;
    if copy_exact(File::open(source)?, &mut temp, fp.size)? != fp.hash {
        return Err(MISMATCH);
    }
    temp.as_file().sync_all()?;
    if let Some(expected) = other {
        expected.verify(dest)?;
        temp.persist(dest).map_err(|e| e.error)?;
    } else {
        temp.persist_noclobber(dest).map_err(|e| e.error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
