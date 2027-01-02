//! Run via cargo test -p fluo-core --test large_media -- --ignored --nocapture
use fluo_core::{Library, backup};
use std::fs;
use std::time::Instant;

#[test]
#[ignore = "writes 64 MiB of synthetic screenshot payloads plus the ZIP and restored copy"]
fn large_media_streams_and_roundtrips_with_optional_screenshots() {
    let source = tempfile::tempdir().unwrap();
    let root = source.path();
    Library::open(root)
        .unwrap()
        .add_game("Лето 旅", r"Z:\Test", "demo.exe")
        .unwrap();
    let dir = root.join("Screenshots/1");
    fs::create_dir_all(&dir).unwrap();
    let mut buffer = vec![0; 512 * 1024];
    for index in 0..128u8 {
        buffer.fill(index);
        fs::write(dir.join(format!("旅-{index}.png")), &buffer).unwrap();
    }
    let no_images = root.join("small.fluobackup");
    let small = backup::create(root, &no_images, false).unwrap();
    assert_eq!(small.screenshots, 0);
    let all = root.join("full.fluobackup");
    let start = Instant::now();
    let full = backup::create(root, &all, true).unwrap();
    assert_eq!(full.screenshots, 128);
    assert_eq!(full.bytes - small.bytes, 64 * 1024 * 1024);
    let (copy, report) = backup::prepare(&all, root).unwrap();
    assert_eq!(report.bytes, full.bytes);
    assert_eq!(report.files, 130);
    for index in 0..128u8 {
        buffer.fill(index);
        assert!(
            fs::read(copy.path().join(format!("Screenshots/1/旅-{index}.png"))).unwrap() == buffer
        );
    }
    println!(
        "Verified all 128 payloads, {} bytes, elapsed {:?}",
        report.bytes,
        start.elapsed()
    );
}
