//! Disposable Windows rehearsals with the original 1.7.1 ZIP. No production
//! setup, uninstaller or launcher runs. Only the test fixture may install.
#![cfg(windows)]

use fluo_core::{Library, Settings, backup, locations::Layout, updates::portable};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "upstream/reference.rs"]
mod fixture;

#[path = "portable_transition/installed.rs"]
mod installed;

const BASE_ZIP: &str = "A623C1BCB08A5302788DCEFD143A8E844A9F90277735A5EBAC403E0DFDA451ED";

fn hash(mut file: impl Read) -> [u8; 32] {
    let mut sha = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    sha.finalize().into()
}

fn digest(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64);
    std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}

fn input(variable: &str) -> File {
    let path = std::env::var_os(variable).expect("Use scripts/Test-PortableUpgrade.ps1");
    File::options().read(true).share_mode(1).open(path).unwrap()
}

// Hash before parsing. Only the exact official package is accepted here.
fn legacy(dir: &Path) -> PathBuf {
    let mut source = input("FLUO_171_ARCHIVE");
    assert_eq!(hash(&mut source), digest(BASE_ZIP));
    source.rewind().unwrap();
    let mut zip = zip::ZipArchive::new(source).unwrap();
    assert_eq!(zip.len(), 677);
    for i in 0..zip.len() {
        let mut item = zip.by_index(i).unwrap();
        let name = item.name().unwrap().replace('\\', "/");
        assert!(name.starts_with("Fluo/") && !item.is_symlink() && item.is_file());
        assert!(
            name.split('/')
                .all(|part| !matches!(part, "" | "." | "..") && !part.contains(':'))
        );
        let file = dir.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        io::copy(&mut item, &mut File::create_new(file).unwrap()).unwrap();
    }
    dir.join("Fluo")
}

fn tree(dir: &Path) -> BTreeMap<PathBuf, [u8; 32]> {
    fn walk(base: &Path, dir: &Path, result: &mut BTreeMap<PathBuf, [u8; 32]>) {
        for entry in fs::read_dir(dir).unwrap() {
            let item = entry.unwrap();
            let path = item.path();
            let kind = item.file_type().unwrap();
            assert!(!kind.is_symlink());
            if kind.is_dir() {
                walk(base, &path, result);
            } else {
                assert!(kind.is_file());
                result.insert(
                    path.strip_prefix(base).unwrap().to_owned(),
                    hash(File::open(path).unwrap()),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(dir, dir, &mut files);
    files
}

fn legacy_copy(source: &Path, app: &Path) {
    // Match UpdateInstaller.cs. No /MIR, process termination or relaunch.
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let result = Command::new(system.join("System32/robocopy.exe"))
        .arg(source)
        .arg(app)
        .args([
            "/E", "/IS", "/IT", "/R:10", "/W:1", "/XD", "Data", "/NFL", "/NDL", "/NJH", "/NJS",
            "/NP",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(result.status.code(), Some(0..=7)),
        "Robocopy failed: {}",
        result.status
    );
}

// Independently account for the original runtime. Only call this on the
// reference tree, never on a profile, current installation or local files.
fn runtime_files(original: &BTreeMap<PathBuf, [u8; 32]>) -> Vec<&PathBuf> {
    let names = original
        .keys()
        .filter(|path| {
            matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("dll" | "json")
            ) || path.file_name().unwrap() == "createdump.exe"
        })
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 665);
    names
}

fn edit(root: &Path) {
    Library::preflight(root).unwrap();
    let mut db = Library::open(root).unwrap();
    let rows = db.snapshot().unwrap();
    assert_eq!(rows.games.len(), 1);
    let game = &rows.games[0];
    assert_eq!(game.notes.as_deref(), Some("До перехода"));
    let patch = serde_json::from_value(serde_json::json!({
        "notes":{"before":"До перехода","after":"Правка Rust 旅"}
    }))
    .unwrap();
    assert!(db.patch_game(game.id, &patch).unwrap());
    let mut settings = Settings::load(root).unwrap();
    settings.set_appearance("Lagoon", Some(true)).unwrap();
    settings.save(root).unwrap();
}

fn seed(dir: &Path, root: &Path) {
    fixture::build_reference(dir);
    fixture::reference(dir, "Seed");
    let archive = dir.join("seed.fluobackup");
    backup::create(&dir.join("Тест Seed 旅"), &archive, true).unwrap();
    let (stage, _) = backup::prepare(&archive, dir).unwrap();
    fs::rename(stage.keep(), root).unwrap();
}

fn read_back(dir: &Path, root: &Path) {
    fs::rename(root, dir.join("Тест ReadRust 旅")).unwrap();
    fixture::reference(dir, "ReadRust");
    fs::rename(dir.join("Тест ReadRust 旅"), root).unwrap();
    let reopened = Library::inspect(root).unwrap().snapshot().unwrap();
    assert_eq!(reopened.games[0].notes.as_deref(), Some("Ответ Fluo.Core"));
    assert_eq!(Settings::load(root).unwrap().appearance().theme, "Iris");
}

#[test]
#[ignore = "requires both local packages, PowerShell 7, .NET 8 SDK and full v1.7.1 history"]
fn portable_overlay_and_rollback() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let app = legacy(&dir.join("Приложение 旅"));
    let original = tree(&app);
    let (layout, root) =
        Layout::stable(&app.join("Fluo.exe"), || panic!("no known folders")).unwrap();
    assert_eq!(layout, Layout::Portable);
    assert_eq!(root, app.join("Data"));
    seed(dir, &root);

    let local = app.join("Мои заметки 旅.txt");
    fs::write(&local, b"unlisted").unwrap();
    let cache = root.join("Temp/Update");
    fs::create_dir_all(&cache).unwrap();
    let source = input("FLUO_PREVIEW_ARCHIVE");
    let size = source.metadata().unwrap().len();
    let expected = digest(&std::env::var("FLUO_PREVIEW_SHA256").unwrap());
    let update = portable::prepare(source, size, expected, &cache).unwrap();
    let payload = tree(update.path());
    assert_eq!(payload.len(), 9);
    assert_eq!(
        payload.keys().filter(|k| original.contains_key(*k)).count(),
        3
    );
    let before = tree(&root);
    // Interrupted after one file. Retry must converge to the same complete package.
    fs::copy(update.path().join("Fluo.exe"), app.join("Fluo.exe")).unwrap();
    assert!(update.verify(&app).is_err());
    legacy_copy(update.path(), &app);
    update.verify(&app).unwrap();
    assert!(tree(&root) == before, "old updater touched Data");
    drop(update);
    let upgraded = tree(&app);
    for (name, old_hash) in &original {
        assert_eq!(
            upgraded.get(name),
            Some(payload.get(name).unwrap_or(old_hash))
        );
    }
    assert_eq!(fs::read(&local).unwrap(), b"unlisted");
    edit(&root);
    fs::write(&local, b"post-update edit").unwrap();
    let snapshot = tree(&root);

    // Rebuild clean program files alongside the old directory, carry the
    // latest data over, then swap directories. Do not copy stale profile bytes.
    let rollback = legacy(&dir.join("Возврат 旅"));
    let previous = dir.join("Previous");
    fs::rename(&app, &previous).unwrap();
    fs::rename(&rollback, &app).unwrap();
    assert!(tree(&app) == original, "rollback changed 1.7.1 files");
    fs::rename(previous.join("Data"), &root).unwrap();
    fs::rename(previous.join(local.file_name().unwrap()), &local).unwrap();
    assert_eq!(fs::read(&local).unwrap(), b"post-update edit");
    assert!(tree(&root) == snapshot, "lost edits during rollback");
    // Exercise the Rust replacement after the legacy path, this time in
    // place and with the staged files kept completely outside the profile.
    let old = portable::Original::from_171(input("FLUO_171_ARCHIVE"), dir).unwrap();
    let update = portable::prepare(input("FLUO_PREVIEW_ARCHIVE"), size, expected, dir).unwrap();
    let installed = tree(&app);
    old.switch(&app, &update, portable::Target::Update).unwrap();
    update.verify(&app).unwrap();
    for path in runtime_files(&original) {
        assert!(!app.join(path).try_exists().unwrap());
    }
    assert!(app.join("Инструкция.html").is_file());
    assert!(tree(&root) == snapshot, "native copy touched Data");
    fs::write(&local, b"after native update").unwrap();
    let extra = root.join("local-file.txt");
    fs::write(&extra, b"latest").unwrap();
    old.switch(&app, &update, portable::Target::Original)
        .unwrap();
    let mut latest = installed;
    latest.insert(
        local.strip_prefix(&app).unwrap().to_owned(),
        hash(b"after native update".as_slice()),
    );
    latest.insert(
        extra.strip_prefix(&app).unwrap().to_owned(),
        hash(b"latest".as_slice()),
    );
    assert!(
        tree(&app) == latest,
        "in-place rollback lost files or edits"
    );
    drop((update, old));
    read_back(dir, &root);
    lab.close().unwrap();
    println!(
        "Verified both rollbacks, interrupted copy, 9 shipped files, 674 retained by Robocopy, 665 retired by Rust, 677 restored files and edited 1.7.1 profile."
    );
}
