use fluo_core::{ArtKind, Library};
use rusqlite::Connection;
use std::{fs, path::Path};
use tempfile::tempdir;
const SAMPLE: &[u8] = include_bytes!("../../../Fluo.App/Assets/fluo.png");

fn shot(conn: &Connection, game: i64, path: &str) {
    conn.execute(
        "INSERT INTO screenshots(game_id,file_path,created_utc,added_utc) VALUES(?1,?2,'test','test')",
        rusqlite::params![game, path],
    ).unwrap();
}

fn write(root: &Path, path: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, SAMPLE).unwrap();
}

#[test]
fn explicit_cleanup_keeps_game_files_unrelated_images_and_external_screenshots() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let folder = root.join("Game");
    write(root, "Game/picture.png");
    fs::write(folder.join("game.exe"), b"keep").unwrap();
    let path = folder.to_str().unwrap();
    let id = db.add_game("Demo", path, "game.exe").unwrap();
    let input = folder.join("picture.png");
    db.import_art(root, id, ArtKind::Cover, &input).unwrap();
    db.import_art(root, id, ArtKind::Banner, &input).unwrap();
    db.import_screenshot(root, id, &input).unwrap();
    let conn = Connection::open(root.join("library.db")).unwrap();
    shot(&conn, id, input.to_str().unwrap());
    write(root, "Covers/123_custom.png");
    write(root, "Screenshots/1/untracked.png");
    let result = db.remove_entry_with_media(id, path).unwrap();
    assert_eq!(result.removed, 3);
    assert_eq!(result.failed, 0);
    for item in [
        "Game/game.exe",
        "Game/picture.png",
        "Covers/123_custom.png",
        "Screenshots/1/untracked.png",
    ] {
        assert!(root.join(item).is_file(), "{item}");
    }
    assert!(db.snapshot().unwrap().games.is_empty());
}

#[test]
fn same_path_shared_with_another_game_or_an_untrusted_reference_is_preserved() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Demo", r"C:\a", "a.exe").unwrap();
    let other = db.add_game("Next", r"C:\b", "b.exe").unwrap();
    let conn = Connection::open(root.join("library.db")).unwrap();
    for file in [
        "Covers/1_custom.png",
        "Banners/2.png",
        "Screenshots/1/shared.png",
        "Screenshots/2/other.png",
        "private.png",
        "Screenshots/1/fake.png",
    ] {
        write(root, file);
    }
    fs::write(root.join("Screenshots/1/fake.png"), b"not an image").unwrap();
    conn.execute("UPDATE games SET cover_path='@Covers/1_custom.png', banner_path='@Banners/2.png' WHERE id=?1",[id]).unwrap();
    conn.execute(
        r"UPDATE games SET cover_path='@covers\1_CUSTOM.png' WHERE id=?1",
        [other],
    )
    .unwrap();
    shot(&conn, other, r"@Screenshots\1\shared.png");
    for reference in [
        "@Screenshots/1/shared.png",
        "@Screenshots/2/other.png",
        "@Screenshots/1/../../private.png",
        "@Screenshots/1/fake.png",
        "@library.db",
    ] {
        shot(&conn, id, reference);
    }
    let result = db.remove_entry_with_media(id, r"C:\a").unwrap();
    assert_eq!(result.removed, 0);
    assert!(result.failed > 0);
    for file in [
        "Covers/1_custom.png",
        "Banners/2.png",
        "Screenshots/1/shared.png",
        "Screenshots/2/other.png",
        "private.png",
        "Screenshots/1/fake.png",
        "library.db",
    ] {
        assert!(root.join(file).is_file(), "{file}");
    }
    assert_eq!(db.snapshot().unwrap().games.len(), 1);
}

#[test]
fn no_files_removed_if_identity_changed_or_game_is_running_or_sql_fails() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Demo", r"C:\a", "a.exe").unwrap();
    let conn = Connection::open(root.join("library.db")).unwrap();
    write(root, "Covers/1.png");
    conn.execute(
        "UPDATE games SET cover_path='@Covers/1.png' WHERE id=?1",
        [id],
    )
    .unwrap();
    assert!(db.remove_entry_with_media(id, r"C:\moved").is_err());
    let session = db.start_session(id, "a.exe").unwrap();
    assert!(db.remove_entry_with_media(id, r"C:\a").is_err());
    db.finish_session(session, 10, 5, 1, false).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER stop_delete BEFORE DELETE ON games BEGIN SELECT RAISE(ABORT,'busy'); END;",
    )
    .unwrap();
    assert!(db.remove_entry_with_media(id, r"C:\a").is_err());
    assert_eq!(fs::read(root.join("Covers/1.png")).unwrap(), SAMPLE);
    assert_eq!(db.snapshot().unwrap().games.len(), 1);
    conn.execute_batch("DROP TRIGGER stop_delete").unwrap();
    db.remove_entry(id).unwrap();
    assert!(root.join("Covers/1.png").is_file());
}

#[test]
fn game_directories_take_precedence_over_the_media_location() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let folder = root.join("Screenshots/1");
    let path = folder.to_str().unwrap();
    let id = db.add_game("Demo", path, "game.exe").unwrap();
    let conn = Connection::open(root.join("library.db")).unwrap();
    write(root, "Screenshots/1/asset.png");
    shot(&conn, id, "@Screenshots/1/asset.png");
    let report = db.remove_entry_with_media(id, path).unwrap();
    assert_eq!(report.removed, 0);
    assert_eq!(fs::read(folder.join("asset.png")).unwrap(), SAMPLE);
}

#[cfg(windows)]
#[test]
fn never_follows_a_junction_to_images_outside_the_profile() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let mut db = Library::open(&profile).unwrap();
    let id = db.add_game("Demo", r"C:\Game", "game.exe").unwrap();
    let conn = Connection::open(profile.join("library.db")).unwrap();
    conn.execute(
        "UPDATE games SET cover_path='@Covers/1.png' WHERE id=?1",
        [id],
    )
    .unwrap();
    write(dir.path(), "other/1.png");
    let status=std::process::Command::new("pwsh")
     .args(["-NonInteractive","-NoProfile","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path ./profile/Covers -Target (Resolve-Path -LiteralPath ./other).Path | Out-Null"])
     .current_dir(dir.path()).status().unwrap();
    assert!(status.success());
    assert!(db.older_art(id, r"C:\Game").unwrap().files.is_empty());
    let report = db.remove_entry_with_media(id, r"C:\Game").unwrap();
    assert_eq!((report.removed, report.failed), (0, 1));
    assert_eq!(fs::read(dir.path().join("other/1.png")).unwrap(), SAMPLE);
}

#[test]
fn older_art_requires_a_separate_opt_in_and_only_matches_known_image_names() {
    for confirmed in [false, true] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut db = Library::open(root).unwrap();
        let path = r"C:\test";
        let id = db.add_game("Demo", path, "game.exe").unwrap();
        let other = db.add_game("Other", r"C:\other", "play.exe").unwrap();
        let conn = Connection::open(root.join("library.db")).unwrap();
        let current = "Covers/1_custom.png";
        write(root, current);
        conn.execute(
            "UPDATE games SET cover_path='@Covers/1_custom.png' WHERE id=?1",
            [id],
        )
        .unwrap();
        let old = [
            "Banners/1.png",
            "Banners/1_custom_aZ09Rm.png",
            "Covers/1.png",
            "Covers/1_vndb_ZTy1J9.png",
        ];
        let keep = [
            "Banners/1_custom.png",
            "Covers/11.png",
            "Screenshots/1/old.png",
            "Covers/1_custom_private.png",
            "Covers/1.bak.png",
            "Covers/1_custom_X.png",
            "Covers/1_vndb_123456.exe",
        ];
        for file in old.iter().chain(keep.iter()) {
            write(root, file);
        }
        fs::write(root.join("Banners/1_custom.jpg"), b"unrelated").unwrap();
        shot(&conn, other, r"@banners\1_CUSTOM.png");
        let preview = db.older_art(id, path).unwrap();
        assert_eq!(preview.files, old);
        assert!(db.older_art(id, "stale folder").is_err());
        let report = if confirmed {
            db.remove_with_older_art(id, path, &preview.stamp).unwrap()
        } else {
            db.remove_entry_with_media(id, path).unwrap()
        };
        assert_eq!(report.removed, if confirmed { 5 } else { 1 });
        assert_eq!(report.failed, 0);
        assert!(!root.join(current).exists());
        for file in old {
            assert_eq!(root.join(file).exists(), !confirmed, "{file}");
        }
        for file in keep {
            assert_eq!(fs::read(root.join(file)).unwrap(), SAMPLE);
        }
        assert!(root.join("Banners/1_custom.jpg").is_file());
    }
}

#[test]
fn changed_media_or_a_failed_database_transaction_prevents_all_cleanup() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let path = r"C:\test";
    let game = db.add_game("A", path, "game.exe").unwrap();
    let conn = Connection::open(root.join("library.db")).unwrap();
    write(root, "Covers/1.png");
    let ticket = db.older_art(game, path).unwrap().stamp;
    let mut changed = SAMPLE.to_vec();
    changed.push(0);
    fs::write(root.join("Covers/1.png"), &changed).unwrap();
    assert!(db.remove_with_older_art(game, path, &ticket).is_err());
    let latest = db.older_art(game, path).unwrap().stamp;
    write(root, "Banners/1.png");
    assert!(db.remove_with_older_art(game, path, &latest).is_err());
    let final_stamp = db.older_art(game, path).unwrap().stamp;
    conn.execute_batch(
        "CREATE TRIGGER stop_delete BEFORE DELETE ON games BEGIN SELECT RAISE(ABORT,'test'); END;",
    )
    .unwrap();
    assert!(db.remove_with_older_art(game, path, &final_stamp).is_err());
    assert_eq!(db.snapshot().unwrap().games.len(), 1);
    assert_eq!(fs::read(root.join("Covers/1.png")).unwrap(), changed);
    assert!(root.join("Banners/1.png").is_file());
}

#[test]
fn older_art_never_includes_images_below_game_roots_or_aliases_in_other_records() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let path = r"C:\test";
    let id = db.add_game("A", path, "game.exe").unwrap();
    write(root, "Covers/1.png");
    write(root, "Banners/1_custom.png");
    let other = db
        .add_game("B", root.join("Covers").to_str().unwrap(), "game.exe")
        .unwrap();
    let conn = Connection::open(root.join("library.db")).unwrap();
    shot(
        &conn,
        other,
        root.join("Banners/1_custom.png").to_str().unwrap(),
    );
    write(root, "Banners/1.png");
    shot(&conn, other, r"@Screenshots\..\Banners\1.png");
    assert!(db.older_art(id, path).unwrap().files.is_empty());
    assert!(db.remove_with_older_art(id, path, "").is_err());
    assert!(root.join("Covers/1.png").is_file());
    assert!(root.join("Banners/1_custom.png").is_file());
}
