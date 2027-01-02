use fluo_core::scanner::find_game_folders;
use std::{fs, io, path::Path};

fn add(root: &Path, file: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"Not an executable").unwrap();
}

#[test]
fn separates_groups_but_keeps_nested_launchers_together() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    for file in [
        "Studio/First/main.exe",
        "Studio/Second/A.EXE",
        "Solo/bin/win/game.exe",
        "Single/foo.exe",
        "Single/bin/helper.exe",
        "Loose.exe",
        "Other/no.exe.bak",
        "$Trash/a.exe",
        "System Volume Information/b.exe",
    ] {
        add(dir, file);
    }
    let report = find_game_folders(&[dir.into()], &[], 2, || false).unwrap();
    assert!(report.unreadable.is_empty());
    assert_eq!(
        report.folders,
        ["Single", "Solo", "Studio/First", "Studio/Second"].map(|p| dir.join(p))
    );
    let report = find_game_folders(&[dir.into()], &[], 1, || false).unwrap();
    assert!(!report.folders.contains(&dir.join("Solo")));
    assert_eq!(
        fs::read(dir.join("Studio/First/main.exe")).unwrap(),
        b"Not an executable"
    );
}

#[test]
fn nested_exclusions_are_case_insensitive_and_stop_at_path_boundaries() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    for file in ["X/a.exe", "X2/a.exe", "Game/Blocked/a.exe", "旅/start.exe"] {
        add(dir, file);
    }
    let report = find_game_folders(
        &[dir.into(), dir.join("Absent"), dir.into()],
        &[dir.join("x"), dir.join("game/blocked")],
        3,
        || false,
    )
    .unwrap();
    assert_eq!(report.folders, [dir.join("X2"), dir.join("旅")]);
    assert_eq!(report.unreadable, [dir.join("Absent")]);
}

#[test]
fn cancel_during_walk_returns_no_partial_import() {
    let lab = tempfile::tempdir().unwrap();
    for n in 0..15 {
        add(lab.path(), &format!("group/{n}/game.exe"));
    }
    let mut budget = 8;
    let err = find_game_folders(&[lab.path().into()], &[], 3, || {
        budget -= 1;
        budget <= 0
    })
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn moving_an_unchanged_folder_preserves_its_reference_fingerprint() {
    use fluo_core::scanner::fingerprint;
    let first = fingerprint(Path::new("disk1/Café 夏"), Some(r"bin\Play.EXE"), 3000);
    assert_eq!(first, r"cafe 夏|bin\play.exe|3000");
    assert_eq!(
        first,
        fingerprint(Path::new("disk2/Cafe 夏"), Some(r"bin\play.exe"), 3000)
    );
    assert_ne!(
        first,
        fingerprint(Path::new("disk1/Café 夏"), Some(r"bin\play.exe"), 3001)
    );
    assert_eq!(fingerprint(Path::new("VN 2"), None, 0), "vn 2||0");
}
