//! Offline staging for a portable update. The caller must obtain the expected
//! digest from a trusted source. A checksum alone does not establish authorship.
//! No input path ever becomes an extraction destination.
use crate::{Error, Result, backup, launch::local_directory};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use tempfile::TempDir;
use zip::ZipArchive;

mod blocks;
mod delta;
mod switch;
pub use switch::{Original, Target};

// Keep this list in sync with Get-FluoPreviewFiles. Neither the marker nor a
// profile belongs to the update. They already exist in a portable installation.
const FILES: [&str; 9] = [
    "Fluo.exe",
    "WebView2Loader.dll",
    "README.md",
    "LICENSE",
    "NOTICES.txt",
    "Upscaler/Fluo.Upscaler.exe",
    "Upscaler/FSR_LICENSE.txt",
    "Upscaler/ANIME4K_LICENSE.txt",
    "Upscaler/UPSCALER_IPC.md",
];
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;
const MAX_FILE: u64 = 256 * 1024 * 1024;
const BAD_PACKAGE: Error = Error::Invalid("Неверный состав обновления Fluo");
const MISMATCH: Error = Error::Invalid("Файлы обновления не прошли проверку");

fn regular(path: &Path) -> Result<Option<u64>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !backup::is_link(&meta) => Ok(Some(meta.len())),
        Ok(_) => Err(MISMATCH),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Fingerprint {
    size: u64,
    hash: [u8; 32],
}

impl Fingerprint {
    fn verify(&self, path: &Path) -> Result<()> {
        if regular(path)? != Some(self.size)
            || copy_exact(File::open(path)?, io::sink(), self.size)? != self.hash
        {
            return Err(MISMATCH);
        }
        Ok(())
    }
}

pub struct Stage {
    folder: TempDir,
    files: Vec<Fingerprint>,
}

impl Stage {
    pub fn path(&self) -> &Path {
        self.folder.path()
    }

    /// Check only shipped files. A profile, backups and local files may be
    /// present, and must never be enumerated or changed by this check.
    pub fn verify(&self, destination: &Path) -> Result<()> {
        local_directory(destination)?;
        local_directory(&destination.join("Upscaler"))?;
        for (name, expected) in FILES.iter().zip(&self.files) {
            expected.verify(&destination.join(name))?;
        }
        Ok(())
    }
}

fn copy_exact(mut from: impl Read, mut to: impl Write, size: u64) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    let mut remaining = size;
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        from.read_exact(&mut buffer[..n])?;
        to.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        remaining -= n as u64;
    }
    // Read through the ZIP CRC check, without accepting an unbounded stream.
    if from.read(&mut buffer[..1])? != 0 {
        return Err(MISMATCH);
    }
    Ok(hash.finalize().into())
}

/// Copy into a private, bounded spool before parsing the ZIP. A short download,
/// failed CRC or mismatched digest leaves no published files.
pub fn prepare(source: impl Read, size: u64, expected: [u8; 32], scratch: &Path) -> Result<Stage> {
    let zip = verified_zip(source, size, expected, scratch)?;
    let prefix = if zip.len() == FILES.len() {
        ""
    } else if zip.len() == FILES.len() + 1 && zip.index_for_name("Fluo/portable.txt").is_some() {
        "Fluo/"
    } else {
        return Err(BAD_PACKAGE);
    };
    extract(zip, scratch, None, prefix)
}

fn extract(
    mut zip: ZipArchive<File>,
    scratch: &Path,
    base: Option<&Stage>,
    prefix: &str,
) -> Result<Stage> {
    if zip.has_duplicate_names() {
        return Err(BAD_PACKAGE);
    }
    let folder = tempfile::tempdir_in(scratch)?;
    fs::create_dir(folder.path().join("Upscaler"))?;
    let mut files = Vec::with_capacity(FILES.len());
    let mut remaining = MAX_PACKAGE;
    let mut consumed = 0;
    if !prefix.is_empty() {
        if base.is_some() {
            return Err(BAD_PACKAGE);
        }
        let marker = format!("{prefix}portable.txt");
        let index = zip.index_for_name(&marker).ok_or(BAD_PACKAGE)?;
        let entry = zip.by_index(index)?;
        let size = entry.size();
        if entry.name_raw() != marker.as_bytes()
            || !entry.is_file()
            || entry.is_symlink()
            || !(1..=4096).contains(&size)
        {
            return Err(BAD_PACKAGE);
        }
        copy_exact(entry, io::sink(), size)?;
        consumed += 1;
    }
    for (i, name) in FILES.into_iter().enumerate() {
        let mut out = File::create_new(folder.path().join(name))?;
        let patch = format!("{name}.blocks");
        let delta = base.is_some() && zip.index_for_name(&patch).is_some();
        let entry_name = if delta {
            patch
        } else if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}{name}")
        };
        let fp = if let Some(index) = zip.index_for_name(&entry_name) {
            let entry = zip.by_index(index)?;
            let size = entry.size();
            if entry.name_raw() != entry_name.as_bytes()
                || !entry.is_file()
                || entry.is_symlink()
                || !(1..=MAX_FILE.min(remaining)).contains(&size)
            {
                return Err(BAD_PACKAGE);
            }
            let fp = if delta {
                blocks::rebuild(
                    base.ok_or(BAD_PACKAGE)?,
                    i,
                    entry,
                    size,
                    remaining,
                    &mut out,
                )?
            } else {
                let hash = copy_exact(entry, &mut out, size)?;
                Fingerprint { size, hash }
            };
            if base.is_some_and(|old| old.files[i] == fp) {
                return Err(BAD_PACKAGE);
            }
            consumed += 1;
            fp
        } else {
            let old = base.ok_or(BAD_PACKAGE)?;
            let fp = old.files[i];
            if fp.size > remaining
                || copy_exact(File::open(old.path().join(name))?, &mut out, fp.size)? != fp.hash
            {
                return Err(MISMATCH);
            }
            fp
        };
        remaining -= fp.size;
        out.sync_all()?;
        files.push(fp);
    }
    if consumed != zip.len() {
        return Err(BAD_PACKAGE);
    }
    Ok(Stage { folder, files })
}

fn verified_zip(
    source: impl Read,
    size: u64,
    expected: [u8; 32],
    scratch: &Path,
) -> Result<ZipArchive<File>> {
    if !(1..=MAX_PACKAGE).contains(&size) {
        return Err(BAD_PACKAGE);
    }
    local_directory(scratch)?;
    let mut spool = tempfile::tempfile_in(scratch)?;
    if copy_exact(source, &mut spool, size)? != expected {
        return Err(MISMATCH);
    }
    spool.rewind()?;
    Ok(ZipArchive::new(spool)?)
}
