//! Exercise the native package reader without network access or running any payload.
use fluo_core::updates::portable;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::{fs, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

const NAMES: [&str; 9] = [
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

fn package(names: &[&str], empty: bool) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (index, name) in names.iter().enumerate() {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        if !empty || index != names.len() - 1 {
            writer.write_all(name.as_bytes()).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

fn stage(bytes: &[u8], dir: &Path) -> fluo_core::Result<portable::Stage> {
    portable::prepare(bytes, bytes.len() as u64, Sha256::digest(bytes).into(), dir)
}

#[test]
fn checks_exact_files_and_detects_a_partial_copy_without_touching_user_files() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let stage = stage(&package(&NAMES, false), dir).unwrap();
    stage.verify(stage.path()).unwrap();
    let dest = dir.join("Fluo 旅");
    fs::create_dir_all(dest.join("Data")).unwrap();
    fs::write(dest.join("Data/settings.json"), b"mine").unwrap();
    fs::write(dest.join("portable.txt"), b"original marker").unwrap();
    fs::create_dir(dest.join("Upscaler")).unwrap();
    for file in NAMES {
        assert!(stage.verify(&dest).is_err());
        fs::copy(stage.path().join(file), dest.join(file)).unwrap();
    }
    stage.verify(&dest).unwrap();
    fs::write(dest.join("Fluo.exe"), b"xxxx.xxx").unwrap();
    assert!(stage.verify(&dest).is_err());
    assert_eq!(fs::read(dest.join("Fluo.exe")).unwrap(), b"xxxx.xxx");
    assert_eq!(fs::read(dest.join("Data/settings.json")).unwrap(), b"mine");
    assert_eq!(
        fs::read(dest.join("portable.txt")).unwrap(),
        b"original marker"
    );
    let extracted = stage.path().to_owned();
    drop(stage);
    assert!(!extracted.exists());
}

#[test]
fn rejects_bad_downloads_and_cleans_up_every_failed_attempt() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let bytes = package(&NAMES, false);
    let len = bytes.len() as u64;
    let digest = Sha256::digest(&bytes).into();
    for declared in [0, len - 1, len + 1, u64::MAX] {
        assert!(portable::prepare(bytes.as_slice(), declared, digest, dir).is_err());
    }
    assert!(portable::prepare(bytes.as_slice(), len, [0; 32], dir).is_err());
    assert!(stage(&bytes[..bytes.len() / 2], dir).is_err());
    assert!(stage(&package(&NAMES, true), dir).is_err());
    assert!(stage(&package(&NAMES[1..], false), dir).is_err());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn rust_delta_rebuilds_an_executable_from_shifted_ranges_and_checks_the_final_hash() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let version = |version: &[u8]| {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for name in NAMES {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(name.as_bytes()).unwrap();
            if name == "Fluo.exe" {
                writer.write_all(version).unwrap();
                writer
                    .write_all(&(0..8192u32).flat_map(u32::to_le_bytes).collect::<Vec<_>>())
                    .unwrap();
            }
        }
        stage(&writer.finish().unwrap().into_inner(), dir).unwrap()
    };
    let base = version(b"old header");
    let next = version(b"new");
    let mut buffer = Cursor::new(Vec::new());
    assert_eq!(base.write_delta(&next, &mut buffer).unwrap(), 1);
    let mut patch = buffer.into_inner();
    assert!(patch.len() < 1024);
    let mut zip = zip::ZipArchive::new(Cursor::new(&patch)).unwrap();
    assert!(zip.by_name("Fluo.exe.blocks").is_ok());
    drop(zip);
    let rebuilt = restore_delta(&base, &patch, dir).unwrap();
    next.verify(rebuilt.path()).unwrap();
    *patch.last_mut().unwrap() ^= 1;
    // Even with a correct outer digest a different claimed target must be rejected.
    assert!(restore_delta(&base, &patch, dir).is_err());
}

fn updated(dir: &Path) -> portable::Stage {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (i, name) in NAMES.into_iter().enumerate() {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        if i == 0 || i == 5 {
            writer.write_all(b"new ").unwrap();
        }
        writer.write_all(name.as_bytes()).unwrap();
    }
    stage(&writer.finish().unwrap().into_inner(), dir).unwrap()
}

fn restore_delta(
    base: &portable::Stage,
    bytes: &[u8],
    dir: &Path,
) -> fluo_core::Result<portable::Stage> {
    base.prepare_delta(bytes, bytes.len() as u64, Sha256::digest(bytes).into(), dir)
}

#[test]
fn rust_delta_is_repeatable_exact_and_reversible() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let base = stage(&package(&NAMES, false), dir).unwrap();
    let next = updated(dir);
    let generate = || {
        let mut output = Cursor::new(Vec::new());
        assert_eq!(base.write_delta(&next, &mut output).unwrap(), 2);
        output.into_inner()
    };
    let bytes = generate();
    assert_eq!(bytes, generate());
    let rebuilt = restore_delta(&base, &bytes, dir).unwrap();
    next.verify(rebuilt.path()).unwrap();
    let app = dir.join("Fluo");
    fs::create_dir_all(app.join("Upscaler")).unwrap();
    fs::write(app.join("portable.txt"), b"").unwrap();
    for file in NAMES {
        fs::copy(base.path().join(file), app.join(file)).unwrap();
    }
    // A mix with no interrupted transaction is not an eligible source.
    fs::copy(next.path().join("Fluo.exe"), app.join("Fluo.exe")).unwrap();
    let old = portable::Original::from(base);
    assert!(
        old.switch(&app, &rebuilt, portable::Target::Update)
            .is_err()
    );
    assert_eq!(fs::read(app.join("Fluo.exe")).unwrap(), b"new Fluo.exe");
    fs::write(app.join("Fluo.exe"), b"Fluo.exe").unwrap();
    old.switch(&app, &rebuilt, portable::Target::Update)
        .unwrap();
    next.verify(&app).unwrap();
    old.switch(&app, &rebuilt, portable::Target::Original)
        .unwrap();
    for file in NAMES {
        assert_eq!(fs::read(app.join(file)).unwrap(), file.as_bytes());
    }
}

#[test]
fn rust_delta_rejects_wrong_base_tampering_and_missing_or_extra_files() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let base = stage(&package(&NAMES, false), dir).unwrap();
    let next = updated(dir);
    let mut output = Cursor::new(Vec::new());
    assert!(base.write_delta(&base, &mut output).is_err());
    base.write_delta(&next, &mut output).unwrap();
    let data = output.into_inner();
    assert!(restore_delta(&next, &data, dir).is_err());
    assert!(
        base.prepare_delta(data.as_slice(), data.len() as u64, [0; 32], dir)
            .is_err()
    );
    assert!(restore_delta(&base, &data[..data.len() - 1], dir).is_err());
    assert!(restore_delta(&base, &package(&NAMES, false), dir).is_err());
    let source = zip::ZipArchive::new(Cursor::new(&data)).unwrap();
    for names in [
        vec![NAMES[0]],
        vec![NAMES[0], NAMES[5]],
        vec![NAMES[0], "Data/settings.json"],
    ] {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .set_raw_comment(source.comment().to_vec().into_boxed_slice())
            .unwrap();
        for name in names {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"unauthorized replacement").unwrap();
        }
        let bytes = writer.finish().unwrap().into_inner();
        assert!(restore_delta(&base, &bytes, dir).is_err());
    }
    fs::write(base.path().join("LICENSE"), b"corrupted cache").unwrap();
    assert!(restore_delta(&base, &data, dir).is_err());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn archive_names_cannot_redirect_extraction_or_change_the_profile() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    for name in [
        "Data/library.db",
        "PreviewData/settings.json",
        "portable.txt",
        "Fluo.EXE",
        "Upscaler\\Fluo.Upscaler.exe",
        "Fluo.exe:stream",
        "../settings.json",
        "Upscaler/../../Fluo.exe",
        "Fluo/Fluo.exe",
        "Fluo.dll",
        "Fluo.exe.",
    ] {
        let mut files = NAMES.to_vec();
        files.push(name);
        assert!(stage(&package(&files, false), dir).is_err(), "{name}");
        files.swap_remove(0);
        assert!(stage(&package(&files, false), dir).is_err(), "{name}");
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn accepts_stable_fluo_prefixed_portable_zip_without_extracting_marker() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for name in NAMES {
        writer
            .start_file(format!("Fluo/{name}"), SimpleFileOptions::default())
            .unwrap();
        writer.write_all(name.as_bytes()).unwrap();
    }
    writer
        .start_file("Fluo/portable.txt", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"portable").unwrap();
    let bytes = writer.finish().unwrap().into_inner();
    let staged = stage(&bytes, dir).unwrap();
    staged.verify(staged.path()).unwrap();
    assert!(!staged.path().join("portable.txt").exists());
    for name in NAMES {
        assert_eq!(fs::read(staged.path().join(name)).unwrap(), name.as_bytes());
    }
}
