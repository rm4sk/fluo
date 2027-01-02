use fluo_core::scanner::detect_executables;
use std::{fs, io, path::Path};

fn put(root: &Path, file: &str, size: u64) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::File::create(path).unwrap().set_len(size).unwrap();
}

#[test]
fn prefers_the_engine_entry_point_and_ignores_support_programs() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("Summer [ENG]");
    for file in [
        "Summer.exe",
        "Summer_Data/globalgamemanagers",
        "Summer_Data/auxiliary.exe",
        "UnityCrashHandler64.exe",
        "Setup-x64.exe",
        "unins000.exe",
        "Redist/run.exe",
        "Config.exe",
        "lib/Starter.exe",
    ] {
        put(&game, file, 12);
    }
    let report = detect_executables(&game, 3, &[], || false).unwrap();
    assert_eq!(report.engine, "Unity");
    assert!(report.confident);
    let list = report
        .candidates
        .iter()
        .map(|c| (c.relative.as_str(), c.score))
        .collect::<Vec<_>>();
    assert_eq!(list, [("Summer.exe", 115), ("Config.exe", -15)]);
}

#[test]
fn equal_rank_is_ambiguous_and_shorter_name_wins_tie() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("Unknown");
    put(&game, "longer.exe", 2_000_000);
    put(&game, "A.exe", 150_000);
    let report = detect_executables(&game, 3, &[], || false).unwrap();
    assert!(!report.confident);
    assert_eq!(report.candidates[0].relative, "A.exe");
    assert_eq!(report.candidates[0].score, 30);
}

#[test]
fn depth_exclusions_size_thresholds_and_cancellation_apply_to_every_entry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Novel");
    put(&root, "Bin/Alt/Play.exe", 20_000_001);
    put(&root, "Ignore/Bad.exe", 120);
    put(&root, "Bin/other_32.exe", 2_000_001);
    put(&root, "Bin/Alt/Extra/bad.exe", 50);
    let report = detect_executables(&root, 2, &[root.join("ignore")], || false).unwrap();
    assert_eq!(report.candidates.len(), 2);
    assert_eq!(report.candidates[0].relative, r"Bin\Alt\Play.exe");
    assert_eq!(report.candidates[0].score, 25);
    assert_eq!(report.candidates[1].score, 6);
    assert!(!report.confident);
    assert_eq!(
        detect_executables(&root, 3, &[], || true)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn no_candidates_for_an_installer_only_folder() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "install64.exe", 1);
    let report = detect_executables(dir.path(), 2, &[], || false).unwrap();
    assert!(report.candidates.is_empty());
    assert!(!report.confident);
}
#[test]
fn margin_of_exactly_twenty_five_is_confident() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("Novel");
    put(&game, "a.exe", 150_000);
    put(&game, "bin/b.exe", 50);
    let result = detect_executables(&game, 1, &[], || false).unwrap();
    assert!(result.confident);
    assert_eq!(result.candidates[0].score - result.candidates[1].score, 25);
}
