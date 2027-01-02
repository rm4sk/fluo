//! Profile selection and crash recovery stay native. No script, setting or command-line
//! argument can switch a preview build to a user's installed or portable library.
use crate::describe;
use fluo_core::{Error, Result, launch::local_directory, locations::Layout};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) const RESTORE_MARKER: &str = ".fluo-backup-move.pending";
const INVALID: Error = Error::Invalid("Папка недоступна");

fn directory(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            local_directory(path)?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn file(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.is_symlink() => Ok(Some(meta)),
        Ok(_) => Err(INVALID),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn launch_paths(
    executable: &Path,
    local_data: impl FnOnce() -> Option<PathBuf>,
) -> Result<(Layout, PathBuf)> {
    let (layout, root) = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
        Layout::stable(executable, local_data)?
    } else {
        Layout::preview(executable)?
    };
    // Validate before the first read of window placement or startup language.
    directory(&root)?;
    Ok((layout, root))
}

pub(super) fn acquire(root: &Path, layout: &Layout) -> Result<fs::File> {
    local_directory(root.parent().ok_or(INVALID)?)?;
    // Restoration renames the entire data directory, so the lock must live outside.
    let path = layout.lock(root);
    file(&path)?;
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    lock.try_lock().map_err(|_| Error::Invalid(super::BUSY))?;
    let previous = layout.previous(root);
    if !directory(root)? {
        if directory(&previous)? {
            fs::rename(&previous, root)?;
        } else {
            fs::create_dir(root)?;
        }
    }
    if layout != &Layout::Preview {
        finish_archives(root, &previous)?;
    }
    Ok(lock)
}

// Stable archives belong to the user, not to the archive being restored. Never put
// them inside a temporary directory that could be discarded by TempDir::drop.
fn finish_archives(root: &Path, previous: &Path) -> Result<()> {
    let marker = root.join(RESTORE_MARKER);
    let Some(meta) = file(&marker)? else {
        return Ok(());
    };
    if meta.len() != 0 || !directory(previous)? {
        return Err(INVALID);
    }
    let old = previous.join("Backups");
    let new = root.join("Backups");
    match (directory(&old)?, directory(&new)?) {
        (true, false) => fs::rename(old, new)?,
        (false, true) => {} // Restarted after the move, before removing the marker.
        _ => return Err(INVALID),
    }
    fs::remove_file(marker)?;
    Ok(())
}

pub(super) fn switch(
    root: &Path,
    layout: &Layout,
    staged: &Path,
) -> std::result::Result<(), String> {
    let previous = layout.previous(root);
    local_directory(root).map_err(describe)?;
    local_directory(staged).map_err(describe)?;
    let preserve = if layout == &Layout::Preview {
        false
    } else {
        finish_archives(root, &previous).map_err(describe)?;
        directory(&root.join("Backups")).map_err(describe)?
    };
    if directory(&previous).map_err(describe)? {
        let mut name = previous.as_os_str().to_owned();
        name.push(format!("-{}", super::timestamp()?));
        let history = PathBuf::from(name);
        if history.try_exists().map_err(describe)? {
            return Err("Папка истории уже занята".into());
        }
        fs::rename(&previous, history).map_err(describe)?;
    }
    // A failed attempt can leave a marker in this private, validated staging
    // folder. Refresh it before retrying in case the user's archives changed.
    let marker = staged.join(RESTORE_MARKER);
    if file(&marker).map_err(describe)?.is_some() {
        fs::remove_file(&marker).map_err(describe)?;
    }
    if preserve {
        fs::File::create_new(&marker).map_err(describe)?;
    }
    fs::rename(root, &previous).map_err(describe)?;
    if let Err(e) = fs::rename(staged, root) {
        fs::rename(&previous, root).map_err(describe)?;
        return Err(describe(e));
    }
    if preserve {
        // Roll the profile back on a sharing violation. Once the archives have
        // moved, never rename their destination into a disposable TempDir.
        if let Err(error) = fs::rename(previous.join("Backups"), root.join("Backups")) {
            fs::rename(root, staged).map_err(describe)?;
            fs::rename(&previous, root).map_err(describe)?;
            return Err(describe(error));
        }
        // If a scanner holds the marker open, startup can finish the cleanup.
        let _ = fs::remove_file(root.join(RESTORE_MARKER));
    }
    Ok(())
}
