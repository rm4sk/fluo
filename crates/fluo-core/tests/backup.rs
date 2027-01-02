use fluo_core::{Library, Settings, backup};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use tempfile::tempdir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn profile(path: &Path) -> Library {
    let mut db = Library::open(path).unwrap();
    let id = db.add_game("Лето 旅", r"Z:\Games\夏", "demo.exe").unwrap();
    let sid = db.start_session(id, "demo.exe").unwrap();
    db.finish_session(sid, 123, 42, 3, false).unwrap();
    let mut settings = Settings::load(path).unwrap();
    settings.set_appearance("Peony", Some(false)).unwrap();
    settings.save(path).unwrap();
    for file in [
        "Covers/Море.jpg",
        "Screenshots/1/旅.png",
        "Banners/one.webp",
        "Cache/not-media",
        "vndb_token.dat",
        "sgdb_key.dat",
    ] {
        let full = path.join(file);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, file.as_bytes()).unwrap();
    }
    db
}

#[test]
fn live_snapshot_roundtrips_games_sessions_media_and_settings_without_secrets() {
    let root = tempdir().unwrap();
    let _writer = profile(root.path());
    let archive = root.path().join("test.fluobackup");
    let report = backup::create(root.path(), &archive, true).unwrap();
    assert_eq!((report.games, report.files), (1, 5));
    let stage = backup::stage(&archive, root.path()).unwrap();
    let view = Library::inspect(stage.path()).unwrap().snapshot().unwrap();
    assert_eq!(view.games[0].title, "Лето 旅");
    assert_eq!(
        (view.sessions[0].seconds, view.sessions[0].chars_read),
        (123, 42)
    );
    assert_eq!(
        Settings::load(stage.path()).unwrap().appearance().theme,
        "Peony"
    );
    for file in [
        "Covers/Море.jpg",
        "Screenshots/1/旅.png",
        "Banners/one.webp",
    ] {
        assert_eq!(fs::read(stage.path().join(file)).unwrap(), file.as_bytes());
    }
    assert!(!stage.path().join("vndb_token.dat").exists());
    assert!(!stage.path().join("sgdb_key.dat").exists());
    assert!(!stage.path().join("Cache/not-media").exists());
}

#[test]
fn archive_can_omit_screenshots_and_never_replaces_an_existing_file() {
    let root = tempdir().unwrap();
    profile(root.path());
    let archive = root.path().join("test.fluobackup");
    backup::create(root.path(), &archive, false).unwrap();
    let bytes = fs::read(&archive).unwrap();
    assert!(backup::create(root.path(), &archive, true).is_err());
    assert_eq!(fs::read(&archive).unwrap(), bytes);
    let restored = backup::stage(&archive, root.path()).unwrap();
    assert!(!restored.path().join("Screenshots/1/旅.png").exists());
    assert_eq!(backup::verify(&archive).unwrap().files, 4);
}

#[test]
fn empty_library_without_settings_is_a_valid_backup() {
    let dir = tempdir().unwrap();
    Library::open(dir.path()).unwrap();
    let path = dir.path().join("empty.fluobackup");
    let report = backup::create(dir.path(), &path, false).unwrap();
    assert_eq!((report.games, report.files), (0, 2));
    assert!(!dir.path().join("settings.json").exists());
}

fn rewrite(src: &Path, dst: &Path, change: impl FnOnce(&mut Value)) {
    let mut archive = ZipArchive::new(File::open(src).unwrap()).unwrap();
    let mut writer = ZipWriter::new(File::create(dst).unwrap());
    let mut manifest = String::new();
    archive
        .by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let mut doc: Value = serde_json::from_str(&manifest).unwrap();
    let paths = doc["Files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["Path"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    change(&mut doc);
    for (entry, old) in doc["Files"].as_array().unwrap().iter().zip(paths) {
        writer
            .start_file(
                entry["Path"].as_str().unwrap(),
                SimpleFileOptions::default(),
            )
            .unwrap();
        std::io::copy(&mut archive.by_name(&old).unwrap(), &mut writer).unwrap();
    }
    writer
        .start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    writer
        .write_all(&serde_json::to_vec(&doc).unwrap())
        .unwrap();
    writer.finish().unwrap();
}

#[test]
fn rejects_broken_manifests_before_switching_profiles() {
    let dir = tempdir().unwrap();
    profile(dir.path());
    let src = dir.path().join("good.fluobackup");
    let bad = dir.path().join("bad.fluobackup");
    backup::create(dir.path(), &src, true).unwrap();
    for bad_path in [
        "Covers/../../escape",
        "Covers/CON.txt",
        "Banners/x:stream",
        "Screenshots/1/../x",
        "vndb_token.dat",
        "sgdb_key.dat",
        "Covers/a\\b",
    ] {
        rewrite(&src, &bad, |d| d["Files"][2]["Path"] = json!(bad_path));
        assert!(backup::stage(&bad, dir.path()).is_err(), "{bad_path}");
    }
    for (key, value) in [("FormatVersion", 7), ("SchemaVersion", 99), ("Games", 0)] {
        rewrite(&src, &bad, |d| d[key] = json!(value));
        assert!(backup::verify(&bad).is_err(), "{key}");
    }
    rewrite(&src, &bad, |d| {
        d["Files"][0]["Sha256"] = json!("0".repeat(64))
    });
    assert!(backup::verify(&bad).is_err());
    rewrite(&src, &bad, |d| d["Files"][1]["Size"] = json!(1));
    assert!(backup::verify(&bad).is_err());
    rewrite(&src, &bad, |d| {
        d["Files"][2]["Sha256"] = json!("0".repeat(64))
    });
    assert!(backup::verify(&bad).is_err());
    rewrite(&src, &bad, |d| {
        d["Files"][2]["Path"] = json!("Covers/Folder/Cover.png");
        d["Files"][3]["Path"] = json!("Covers/folder");
    });
    assert!(backup::verify(&bad).is_err());
    assert!(!dir.path().join("escape").exists());
    assert_eq!(
        Library::inspect(dir.path())
            .unwrap()
            .snapshot()
            .unwrap()
            .games
            .len(),
        1
    );
}
