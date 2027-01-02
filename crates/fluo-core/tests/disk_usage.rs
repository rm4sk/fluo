use fluo_core::Library;
use std::fs;
use tempfile::tempdir;

#[test]
fn game_size_counts_only_the_selected_tree_and_discards_stale_results() {
    let lab = tempdir().unwrap();
    let root = lab.path();
    let folder = root.join("Game");
    fs::create_dir_all(folder.join("data")).unwrap();
    fs::write(folder.join("game.exe"), [1; 19]).unwrap();
    fs::write(folder.join("data/script"), [1; 31]).unwrap();
    fs::create_dir(root.join("Screenshots")).unwrap();
    fs::write(root.join("Screenshots/file"), [1; 37]).unwrap();
    let mut db = Library::open(root).unwrap();
    let game = db
        .add_game("Game", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    let info = db.game_disk_usage(game, || false).unwrap().unwrap();
    assert_eq!(
        (
            info.roots,
            info.skipped,
            info.game_bytes,
            info.screenshot_bytes
        ),
        (1, 0, 50, 0)
    );
    fs::write(folder.join("extra"), [1; 17]).unwrap();
    assert_eq!(
        db.game_disk_usage(game, || false)
            .unwrap()
            .unwrap()
            .game_bytes,
        67
    );
    assert!(db.game_disk_usage(game + 1, || false).is_err());
    let mut count = 0;
    assert!(
        db.game_disk_usage(game, || {
            count += 1;
            count > 2
        })
        .unwrap()
        .is_none()
    );
    let writer = rusqlite::Connection::open(root.join("library.db")).unwrap();
    let mut visits = 0;
    let stale = db.game_disk_usage(game, || {
        visits += 1;
        if visits == 2 {
            writer
                .execute(
                    "UPDATE games SET folder_path=?1",
                    [root.join("Screenshots").to_str().unwrap()],
                )
                .unwrap();
        }
        false
    });
    assert!(stale.is_err());
    writer.execute("UPDATE games SET is_missing=1", []).unwrap();
    assert!(db.game_disk_usage(game, || false).is_err());
    writer
        .execute("UPDATE games SET is_missing=0,folder_path='..'", [])
        .unwrap();
    assert!(db.game_disk_usage(game, || false).is_err());
}

#[test]
fn sizes_include_only_existing_folders_once_and_count_unindexed_media_separately() {
    let lab = tempdir().unwrap();
    let data = lab.path().join("Data");
    fs::create_dir_all(data.join("Screenshots/1")).unwrap();
    fs::write(data.join("Screenshots/1/unindexed.png"), [1; 13]).unwrap();
    let mut db = Library::open(&data).unwrap();
    let paths = ["Play/route", "Play", "Player", "Hidden", "Missing"];
    for (i, p) in paths.into_iter().enumerate() {
        let path = lab.path().join(p);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("game.exe"), vec![2; 1 << i]).unwrap();
        db.add_game(p, path.to_str().unwrap(), "game.exe").unwrap();
    }
    let writer = rusqlite::Connection::open(data.join("library.db")).unwrap();
    writer
        .execute_batch(
            "UPDATE games SET hidden=1 WHERE title='Hidden';
     UPDATE games SET is_missing=1 WHERE title='Missing'",
        )
        .unwrap();
    let sizes = db.disk_usage(&data, false, || false).unwrap().unwrap();
    assert_eq!(
        (
            sizes.game_bytes,
            sizes.roots,
            sizes.screenshot_bytes,
            sizes.skipped
        ),
        (7, 2, 13, 0)
    );
    let all = db.disk_usage(&data, true, || false).unwrap().unwrap();
    assert_eq!((all.game_bytes, all.roots), (15, 3));
    fs::write(lab.path().join("Play/route/text"), [0; 11]).unwrap();
    assert_eq!(
        db.disk_usage(&data, false, || false)
            .unwrap()
            .unwrap()
            .game_bytes,
        18
    );
}

#[test]
fn disk_usage_is_cancellable_and_ignores_invalid_paths() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    db.add_game("relative", "..", "test.exe").unwrap();
    let inside = dir.path().join("Sample");
    fs::create_dir(&inside).unwrap();
    db.add_game(
        "unavailable",
        inside.join("missing").to_str().unwrap(),
        "game.exe",
    )
    .unwrap();
    assert!(db.disk_usage(dir.path(), true, || true).unwrap().is_none());
    let sizes = db.disk_usage(dir.path(), true, || false).unwrap().unwrap();
    assert_eq!(
        (
            sizes.roots,
            sizes.skipped,
            sizes.game_bytes,
            sizes.screenshot_bytes
        ),
        (0, 2, 0, 0)
    );
}

#[test]
fn disk_usage_stops_inside_a_large_tree() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let folder = dir.path().join("tree");
    fs::create_dir(&folder).unwrap();
    db.add_game("tree", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    for i in 0..50 {
        fs::write(folder.join(i.to_string()), [1; 5]).unwrap();
    }
    let mut checks = 0;
    assert!(
        db.disk_usage(dir.path(), false, || {
            checks += 1;
            checks > 12
        })
        .unwrap()
        .is_none()
    );
    assert!(checks < 50);
}

#[cfg(windows)]
#[test]
fn skip_junction_contents_and_roots_with_a_junction_ancestor() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = dir.path().join("game");
    let other = dir.path().join("other");
    fs::create_dir(&game).unwrap();
    fs::create_dir_all(other.join("nested")).unwrap();
    fs::write(other.join("nested/private"), [1; 50]).unwrap();
    fs::write(game.join("base"), [1; 5]).unwrap();
    let status=std::process::Command::new("pwsh")
     .args(["-NonInteractive","-NoProfile","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path ./game/ignored -Target (Resolve-Path -LiteralPath ./other).Path | Out-Null; New-Item -ItemType Junction -Path ./redirect -Target (Resolve-Path -LiteralPath ./other).Path | Out-Null"])
     .current_dir(dir.path()).status().unwrap();
    assert!(status.success());
    let id = db
        .add_game("game", game.to_str().unwrap(), "game.exe")
        .unwrap();
    let link = db
        .add_game(
            "redirect",
            dir.path().join("redirect/nested").to_str().unwrap(),
            "game.exe",
        )
        .unwrap();
    let sizes = db.disk_usage(dir.path(), false, || false).unwrap().unwrap();
    assert_eq!((sizes.roots, sizes.skipped, sizes.game_bytes), (1, 1, 5));
    assert_eq!(
        db.game_disk_usage(id, || false)
            .unwrap()
            .unwrap()
            .game_bytes,
        5
    );
    assert!(db.game_disk_usage(link, || false).is_err());
}
