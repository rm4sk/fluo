//! Fluo .fluobackup v1 archives. No extraction into a live profile.
pub mod schedule;
use crate::{Error, Library, Result, Settings};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};
use tempfile::{NamedTempFile, TempDir};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MANIFEST: &str = "manifest.json";
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
const MAX_TOTAL: u64 = 32 * 1024 * 1024 * 1024;
const MAX_SETTINGS: u64 = 32 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    app: String,
    format_version: u32,
    app_version: String,
    schema_version: u32,
    created_utc: String,
    machine: String,
    games: u32,
    files: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub games: u32,
    pub files: usize,
    pub bytes: u64,
    pub created: String,
    pub version: String,
    pub screenshots: usize,
}

pub(crate) fn valid_name(name: &str) -> bool {
    if matches!(name, "settings.json" | "library.db") {
        return true;
    }
    let Some((folder, path)) = name.split_once('/') else {
        return false;
    };
    if !matches!(folder, "Covers" | "Banners" | "Screenshots") || path.contains("..") {
        return false;
    }
    path.split('/').all(valid_component)
}

pub(crate) fn valid_component(segment: &str) -> bool {
    let base = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        base.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|number| {
            number.chars().count() == 1
                && number
                    .chars()
                    .all(|n| n.is_ascii_digit() || "¹²³".contains(n))
        })
    });
    !device
        && !segment.is_empty()
        && !segment.ends_with(['.', ' '])
        && !segment
            .chars()
            .any(|c| c.is_control() || r#"<>:"\|?*"#.contains(c))
}

// Bound real output even if compressed headers and declared sizes disagree.
fn transfer(mut source: impl Read, mut target: impl Write, limit: u64) -> Result<(u64, String)> {
    let mut buffer = vec![0u8; 64 * 1024];
    let mut hash = Sha256::new();
    let mut size = 0u64;
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > limit {
            return Err(Error::Invalid("Превышен размер файла в резервной копии"));
        }
        hash.update(&buffer[..n]);
        target.write_all(&buffer[..n])?;
    }
    use std::fmt::Write as _;
    let mut digest = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(digest, "{byte:02X}").map_err(|_| Error::Invalid("Ошибка формата SHA-256"))?;
    }
    Ok((size, digest))
}

fn read_manifest(zip: &mut ZipArchive<File>) -> Result<Manifest> {
    if zip.len() > MAX_ENTRIES + 1 || zip.has_duplicate_names() {
        return Err(Error::Invalid(
            "Слишком много файлов или повторяющиеся имена",
        ));
    }
    let file = zip.by_name(MANIFEST)?;
    if file.size() > MAX_MANIFEST || !file.is_file() {
        return Err(Error::Invalid("Недопустимый manifest.json"));
    }
    let mut buf = Vec::new();
    file.take(MAX_MANIFEST + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_MANIFEST {
        return Err(Error::Invalid("Слишком большой manifest.json"));
    }
    let m: Manifest = serde_json::from_slice(&buf)?;
    if m.app != "Fluo"
        || m.format_version != 1
        || !(1..=crate::database::CURRENT_SCHEMA).contains(&m.schema_version)
    {
        return Err(Error::Invalid("Неизвестный формат или версия базы Fluo"));
    }
    let mut names = HashSet::new();
    let mut remaining = MAX_TOTAL;
    for entry in &m.files {
        if !valid_name(&entry.path) || !names.insert(entry.path.to_lowercase()) {
            return Err(Error::Invalid(
                "Недопустимый или повторяющийся путь в архиве",
            ));
        }
        let item = zip.by_name(&entry.path)?;
        if !item.is_file()
            || item.is_symlink()
            || item.size() != entry.size
            || entry.size > remaining
            || (entry.path == "settings.json" && entry.size > MAX_SETTINGS)
        {
            return Err(Error::Invalid("Неверный размер или тип файла в архиве"));
        }
        remaining -= entry.size;
    }
    if zip.len() != m.files.len() + 1
        || !names.contains("library.db")
        || !names.contains("settings.json")
    {
        return Err(Error::Invalid(
            "Содержимое архива не соответствует манифесту",
        ));
    }
    // Verification streams the media, so Windows will not catch file/directory
    // collisions by creating the files for us until an actual restore.
    for path in &names {
        for (index, _) in path.match_indices('/') {
            if names.contains(&path[..index]) {
                return Err(Error::Invalid("Один путь в архиве указан как файл и папка"));
            }
        }
    }
    Ok(m)
}

fn inspect_db(root: &Path, manifest: &Manifest) -> Result<()> {
    let db =
        Connection::open_with_flags(root.join("library.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")?;
    let version: u32 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if version != manifest.schema_version
        || integrity != "ok"
        || db.prepare("PRAGMA foreign_key_check")?.exists([])?
        || db
            .prepare("SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view')")?
            .exists([])?
    {
        return Err(Error::Invalid("Проверка базы в архиве не пройдена"));
    }
    crate::database::check_layout(&db, version as usize)?;
    let games: u32 = db.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
    if games != manifest.games {
        return Err(Error::Invalid("Число игр не совпадает с манифестом"));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Extract {
    Verify,
    Restore,
}

impl Extract {
    fn writes(self, entry: &Entry) -> bool {
        self == Self::Restore || !entry.path.contains('/')
    }
}

// An estimate can become stale while a ZIP, SQLite snapshot or restore is being
// written. Report the actual failure without guessing a missing byte count.
fn storage_error(error: impl Into<Error>) -> Error {
    let error = error.into();
    let full = match &error {
        Error::Io(e) | Error::Zip(zip::result::ZipError::Io(e)) => {
            matches!(
                e.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
            )
        }
        Error::Database(e) => e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull),
        _ => false,
    };
    if full { Error::StorageFull } else { error }
}

fn require_space(available: Option<u64>, needed: u64) -> Result<()> {
    if let Some(free) = available
        && free < needed
    {
        return Err(Error::Space {
            short_mib: (needed - free).div_ceil(1024 * 1024),
        });
    }
    Ok(())
}

fn unpack(archive: &Path, root: &Path, mode: Extract, available: Option<u64>) -> Result<Report> {
    let mut zip = ZipArchive::new(File::open(archive)?)?;
    let m = read_manifest(&mut zip)?;
    let needed = m
        .files
        .iter()
        .filter(|entry| mode.writes(entry))
        .map(|entry| {
            if m.schema_version < crate::database::CURRENT_SCHEMA && entry.path == "library.db" {
                // Opening an older library also creates a pre-migration snapshot.
                entry.size * 2
            } else {
                entry.size
            }
        })
        .sum();
    require_space(available, needed)?;
    let mut bytes = 0;
    for entry in &m.files {
        let input = zip.by_name(&entry.path)?;
        let (size, digest) = if mode.writes(entry) {
            let path = root.join(&entry.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = File::create_new(&path)?;
            let result = transfer(input, &mut output, entry.size)?;
            if mode == Extract::Restore {
                output.sync_all()?;
            }
            result
        } else {
            transfer(input, io::sink(), entry.size)?
        };
        if size != entry.size || !digest.eq_ignore_ascii_case(&entry.sha256) {
            return Err(Error::Invalid("Файл в архиве повреждён (SHA-256)"));
        }
        bytes += size;
    }
    Settings::load(root)?;
    inspect_db(root, &m)?;
    // Run any compatible older migrations only in the isolated copy.
    Library::open(root)?.snapshot()?;
    Ok(Report {
        games: m.games,
        files: m.files.len(),
        bytes,
        created: m.created_utc,
        version: m.app_version,
        screenshots: m
            .files
            .iter()
            .filter(|e| e.path.starts_with("Screenshots/"))
            .count(),
    })
}

/// Read the whole archive, including checksums and SQLite, in scratch storage.
pub fn verify(archive: &Path) -> Result<Report> {
    let temp = tempfile::tempdir().map_err(storage_error)?;
    unpack(
        archive,
        temp.path(),
        Extract::Verify,
        fs2::available_space(temp.path()).ok(),
    )
    .map_err(storage_error)
}

/// Place a validated profile on the destination volume for an eventual rename.
pub fn stage(archive: &Path, parent: &Path) -> Result<TempDir> {
    prepare(archive, parent).map(|(dir, _)| dir)
}

/// Keep the exact verified bytes for confirmation, even if the source ZIP is replaced.
pub fn prepare(archive: &Path, parent: &Path) -> Result<(TempDir, Report)> {
    stage_from(parent, |stage| {
        unpack(
            archive,
            stage,
            Extract::Restore,
            fs2::available_space(stage).ok(),
        )
    })
}

fn stage_from(
    parent: &Path,
    extract: impl FnOnce(&Path) -> Result<Report>,
) -> Result<(TempDir, Report)> {
    let stage = tempfile::Builder::new()
        .prefix(".fluo-import-")
        .tempdir_in(parent)
        .map_err(storage_error)?;
    let report = extract(stage.path()).map_err(storage_error)?;
    Ok((stage, report))
}

struct Writer<W: Write + io::Seek> {
    zip: ZipWriter<W>,
    entries: Vec<Entry>,
    remaining: u64,
    free: Option<u64>,
}

impl<W: Write + io::Seek> Writer<W> {
    fn append(&mut self, name: &str, data: impl Read) -> Result<()> {
        if !valid_name(name) || self.entries.len() >= MAX_ENTRIES {
            return Err(Error::Invalid("Слишком много файлов или недопустимое имя"));
        }
        let compression = if name.contains('/') {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        self.zip.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(compression)
                .large_file(true),
        )?;
        let (size, sha256) = transfer(data, &mut self.zip, self.remaining)?;
        self.remaining -= size;
        self.entries.push(Entry {
            path: name.to_owned(),
            size,
            sha256,
        });
        Ok(())
    }

    fn media(&mut self, root: &Path, folder: &str) -> Result<()> {
        let mut dirs = vec![folder.to_owned()];
        while let Some(dir) = dirs.pop() {
            let full = root.join(&dir);
            if !full.try_exists()? {
                continue;
            }
            if linked(&full)? {
                return Err(Error::Invalid("Нельзя архивировать ссылку на папку"));
            }
            for entry in fs::read_dir(full)? {
                let entry = entry?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| Error::Invalid("Недопустимое имя медиафайла"))?;
                let key = format!("{dir}/{name}");
                if linked(&entry.path())? {
                    return Err(Error::Invalid("Ссылка внутри папки медиафайлов"));
                }
                if entry.file_type()?.is_dir() {
                    dirs.push(key)
                } else if entry.file_type()?.is_file() {
                    let file = File::open(entry.path())?;
                    // Media is stored without compression. A concurrent change can
                    // invalidate the estimate, so all write errors still abort the ZIP.
                    let size = file.metadata()?.len();
                    require_space(self.free, size)?;
                    self.append(&key, file)?;
                    self.free = self.free.map(|free| free.saturating_sub(size));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn linked(path: &Path) -> io::Result<bool> {
    Ok(is_link(&fs::symlink_metadata(path)?))
}

pub(crate) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes directory junctions as well as symlinks.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

fn archive_directory(archive: &Path) -> &Path {
    archive
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Write only a new archive. A failed operation cannot replace an older backup.
pub fn create(root: &Path, archive: &Path, screenshots: bool) -> Result<Report> {
    let parent = archive_directory(archive);
    if archive.try_exists()? {
        return Err(Error::Invalid("Выберите новое имя для архива"));
    }
    let destination = parent.canonicalize()?;
    for folder in ["Covers", "Banners", "Screenshots"] {
        let dir = root.join(folder);
        if dir.try_exists()? && destination.starts_with(dir.canonicalize()?) {
            return Err(Error::Invalid("Выберите папку вне архива медиафайлов"));
        }
    }
    for path in ["library.db", "settings.json", "settings.json.bak"] {
        let file = root.join(path);
        if file.try_exists()? && linked(&file)? {
            return Err(Error::Invalid("Ссылка вместо файла профиля"));
        }
    }
    publish(archive, |target| {
        write_archive(root, target, screenshots, &destination)
    })
}

fn publish(archive: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<Report> {
    let parent = archive_directory(archive);
    let mut output = NamedTempFile::new_in(parent).map_err(storage_error)?;
    write(output.as_file_mut()).map_err(storage_error)?;
    output.as_file().sync_all().map_err(storage_error)?;
    let report = verify(output.path())?;
    output
        .persist_noclobber(archive)
        .map_err(|e| storage_error(e.error))?;
    Ok(report)
}

fn write_archive<W: Write + io::Seek>(
    root: &Path,
    output: W,
    screenshots: bool,
    destination: &Path,
) -> Result<()> {
    let snapshot = tempfile::tempdir()?;
    let db_path = snapshot.path().join("library.db");
    Library::inspect(root)?
        .0
        .backup(rusqlite::MAIN_DB, &db_path, rusqlite::backup::NO_PROGRESS)?;
    let db = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let games = db.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
    drop(db);
    let doc = serde_json::to_vec_pretty(&Settings::load(root)?.0)?;
    let mut writer = Writer {
        zip: ZipWriter::new(output),
        entries: vec![],
        remaining: MAX_TOTAL,
        free: None,
    };
    writer.append("library.db", File::open(db_path)?)?;
    writer.append("settings.json", &doc[..])?;
    writer.free = fs2::available_space(destination).ok();
    for name in ["Covers", "Banners"] {
        writer.media(root, name)?
    }
    if screenshots {
        writer.media(root, "Screenshots")?
    }
    let manifest = Manifest {
        app: "Fluo".into(),
        format_version: 1,
        app_version: env!("CARGO_PKG_VERSION").into(),
        schema_version: crate::database::CURRENT_SCHEMA,
        created_utc: OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| Error::Invalid("Не удалось записать дату"))?,
        machine: String::new(),
        games,
        files: writer.entries,
    };
    writer.zip.start_file(
        MANIFEST,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )?;
    writer
        .zip
        .write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    writer.zip.finish()?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(root: &Path) -> (std::path::PathBuf, Report) {
        Library::open(root).unwrap();
        fs::create_dir(root.join("Covers")).unwrap();
        fs::write(root.join("Covers/Море.jpg"), [0x2a; 100_000]).unwrap();
        let archive = root.join("sample.fluobackup");
        let report = create(root, &archive, true).unwrap();
        (archive, report)
    }

    #[test]
    fn verification_reads_media_without_an_extra_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, expected) = sample(dir.path());
        let scratch = tempfile::tempdir().unwrap();
        let report = unpack(&archive, scratch.path(), Extract::Verify, None).unwrap();
        assert_eq!(report.bytes, expected.bytes);
        assert!(scratch.path().join("library.db").exists());
        assert!(!scratch.path().join("Covers").exists());
    }

    #[test]
    fn archive_rejects_stored_media_that_exceeds_remaining_space() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("Covers")).unwrap();
        fs::write(dir.path().join("Covers/one.png"), [0; 100]).unwrap();
        fs::write(dir.path().join("Covers/two.png"), [0; 100]).unwrap();
        let mut file = tempfile::tempfile().unwrap();
        let mut writer = Writer {
            zip: ZipWriter::new(&mut file),
            entries: vec![],
            remaining: MAX_TOTAL,
            free: Some(199),
        };
        assert!(matches!(
            writer.media(dir.path(), "Covers"),
            Err(Error::Space { .. })
        ));
        assert_eq!(writer.entries.len(), 1);
    }

    struct FullDisk<'a> {
        target: &'a mut File,
        remaining: usize,
        failed: &'a mut bool,
    }

    impl io::Seek for FullDisk<'_> {
        fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
            self.target.seek(pos)
        }
    }

    impl Write for FullDisk<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if !bytes.is_empty() && self.remaining == 0 {
                *self.failed = true;
                return Err(io::ErrorKind::StorageFull.into());
            }
            let n = self
                .target
                .write(&bytes[..bytes.len().min(self.remaining)])?;
            self.remaining -= n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.target.flush()
        }
    }

    #[test]
    fn short_write_does_not_publish_an_incomplete_archive_and_a_retry_works() {
        let source = tempfile::tempdir().unwrap();
        let (original, report) = sample(source.path());
        let target = tempfile::tempdir().unwrap();
        let next = target.path().join("new.fluobackup");
        let prior = target.path().join("previous.fluobackup");
        fs::copy(&original, &prior).unwrap();
        let previous = fs::read(&prior).unwrap();
        for limit in [17, 72_000] {
            let mut failed = false;
            let result = publish(&next, |target| {
                let output = FullDisk {
                    target,
                    remaining: limit,
                    failed: &mut failed,
                };
                write_archive(source.path(), output, true, next.parent().unwrap())
            });
            assert!(failed);
            assert!(matches!(result, Err(Error::StorageFull)));
            assert!(!next.exists());
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
            assert_eq!(fs::read(&prior).unwrap(), previous);
        }
        let retried = create(source.path(), &next, true).unwrap();
        assert_eq!(retried.files, report.files);
        assert_eq!(verify(&next).unwrap().games, report.games);
        assert_eq!(fs::read(&prior).unwrap(), previous);
    }

    #[test]
    fn partial_restore_is_discarded_on_full_disk_without_replacing_a_profile() {
        let source = tempfile::tempdir().unwrap();
        let (original, report) = sample(source.path());
        let parent = tempfile::tempdir().unwrap();
        let live = parent.path().join("Data");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("settings.json"), b"keep").unwrap();
        let mut failed = false;
        let result = stage_from(parent.path(), |root| {
            let mut archive = ZipArchive::new(File::open(&original)?)?;
            let entry = archive.by_name("library.db")?;
            let mut target = File::create_new(root.join("library.db"))?;
            let sink = FullDisk {
                target: &mut target,
                remaining: 1024,
                failed: &mut failed,
            };
            transfer(entry, sink, MAX_TOTAL)?;
            panic!("expected database copy to fail");
        });
        assert!(failed);
        assert!(matches!(result, Err(Error::StorageFull)));
        assert_eq!(fs::read(live.join("settings.json")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
        let (stage, restored) = prepare(&original, parent.path()).unwrap();
        assert_eq!(restored.games, report.games);
        assert!(stage.path().join("library.db").is_file());
    }

    #[test]
    fn disk_errors_from_zip_and_sqlite_are_actionable_and_distinct_from_corruption() {
        let zip = Error::Zip(zip::result::ZipError::Io(io::ErrorKind::StorageFull.into()));
        let db = Error::Database(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        ));
        for cause in [zip, db, Error::Io(io::ErrorKind::QuotaExceeded.into())] {
            assert!(matches!(storage_error(cause), Error::StorageFull));
        }
        assert!(matches!(
            storage_error(Error::Io(io::ErrorKind::PermissionDenied.into())),
            Error::Io(_)
        ));
        assert!(matches!(
            storage_error(Error::Invalid("bad archive")),
            Error::Invalid("bad archive")
        ));
    }

    #[test]
    fn insufficient_space_aborts_before_writing_files() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, expected) = sample(dir.path());
        let target = tempfile::tempdir().unwrap();
        let available = Some(expected.bytes - 1);
        let error = unpack(&archive, target.path(), Extract::Restore, available).unwrap_err();
        assert!(error.to_string().contains("Недостаточно места"));
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        unpack(&archive, target.path(), Extract::Verify, available).unwrap();
    }
}
