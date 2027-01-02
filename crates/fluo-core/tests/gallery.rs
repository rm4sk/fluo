use fluo_core::{ArtKind, Library, backup};
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;
const SAMPLE: &[u8] = include_bytes!("../../../Fluo.App/Assets/fluo.png");

#[test]
fn opening_a_gallery_creates_only_the_known_games_folder() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("A", r"C:\a", "a.exe").unwrap();
    let reader = Library::inspect(root).unwrap();
    assert!(reader.screenshot_folder(root, id + 1).is_err());
    assert!(!root.join("Screenshots").exists());
    let folder = reader.screenshot_folder(root, id).unwrap();
    assert_eq!(folder, root.join(format!("Screenshots/{id}")));
    assert!(folder.is_dir());
    fs::remove_dir(&folder).unwrap();
    fs::write(&folder, b"occupied").unwrap();
    assert!(reader.screenshot_folder(root, id).is_err());
    assert_eq!(fs::read(folder).unwrap(), b"occupied");
}

#[test]
fn import_and_explorer_share_the_capture_folder_and_recheck_local_consent() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("A", r"C:\a", "a.exe").unwrap();
    let input = root.join("source.png");
    fs::write(&input, SAMPLE).unwrap();
    let custom = tempdir().unwrap();
    fluo_core::Settings::load(root)
        .unwrap()
        .choose_capture_directory(root, Some(custom.path()))
        .unwrap();
    assert!(db.import_screenshot(root, id + 1, &input).is_err());
    assert_eq!(fs::read_dir(custom.path()).unwrap().count(), 0);
    let external = db.import_screenshot(root, id, &input).unwrap();
    let folder = db.screenshot_folder(root, id).unwrap();
    assert_eq!(folder, custom.path().join(id.to_string()));
    assert_eq!(
        db.screenshot_for_explorer(root, id, external)
            .unwrap()
            .parent(),
        Some(folder.as_path())
    );
    assert_eq!(
        db.screenshot_bytes(root, id, external, false).unwrap(),
        SAMPLE
    );
    assert!(!root.join("Screenshots").exists());
    fs::remove_file(root.join("screenshots-local.json")).unwrap();
    assert!(db.screenshot_for_explorer(root, id, external).is_err());
    let local = db.import_screenshot(root, id, &input).unwrap();
    let portable = db.screenshot_folder(root, id).unwrap();
    assert_eq!(portable, root.join(format!("Screenshots/{id}")));
    assert_eq!(
        db.screenshot_for_explorer(root, id, local)
            .unwrap()
            .parent(),
        Some(portable.as_path())
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(fs::read(input).unwrap(), SAMPLE);
}

#[test]
fn gallery_tracks_only_the_selected_games_files_in_insertion_order() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("A", r"C:\a", "a.exe").unwrap();
    let other = db.add_game("B", r"C:\b", "b.exe").unwrap();
    let input = root.join("テスト.png");
    fs::write(&input, SAMPLE).unwrap();
    let first = db.import_screenshot(root, id, &input).unwrap();
    let next = db.import_screenshot(root, id, &input).unwrap();
    let shots = db.screenshots(id).unwrap();
    assert_eq!(
        shots.iter().map(|s| s.id).collect::<Vec<_>>(),
        [next, first]
    );
    assert_eq!((shots[0].width, shots[0].height), (512, 512));
    assert_eq!(shots[0].size, SAMPLE.len() as i64);
    assert!(!shots[0].added.is_empty());
    assert!(db.screenshots(other).unwrap().is_empty());
    assert!(db.screenshot_bytes(root, other, first, false).is_err());
    assert_eq!(db.screenshot_bytes(root, id, first, false).unwrap(), SAMPLE);
    let thumb =
        image::load_from_memory(&db.screenshot_bytes(root, id, first, true).unwrap()).unwrap();
    assert!(thumb.width() <= 360 && thumb.height() <= 240);
    let before = db.art_state(id, ArtKind::Banner).unwrap();
    assert!(
        db.screenshot_banner_if_current(root, id, next + 1, &before)
            .is_err()
    );
    db.screenshot_banner_if_current(root, id, first, &before)
        .unwrap();
    assert!(
        db.screenshot_banner_if_current(root, id, next, &before)
            .is_err()
    );
    assert!(db.art_state(id, ArtKind::Banner).unwrap().custom);
    assert_eq!(db.art_bytes(root, id, ArtKind::Banner).unwrap(), SAMPLE);
    assert!(db.remove_screenshot(other, first).is_err());
    db.remove_screenshot(id, first).unwrap();
    assert_eq!(db.screenshots(id).unwrap().len(), 1);
    assert_eq!(fs::read(input).unwrap(), SAMPLE);
    assert_eq!(fs::read_dir(root.join("Screenshots/1")).unwrap().count(), 2);
}

#[test]
fn the_shell_only_receives_verified_images_and_copy_uses_original_dimensions() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let game = db.add_game("A", r"C:\a", "a.exe").unwrap();
    let source = root.join("Фото 旅.jpg");
    let image = image::RgbImage::from_pixel(670, 305, image::Rgb([120, 170, 210]));
    image.save(&source).unwrap();
    let id = db.import_screenshot(root, game, &source).unwrap();
    let path = db.screenshot_for_explorer(root, game, id).unwrap();
    assert!(path.starts_with(root.join("Screenshots/1")));
    let data = db.screenshot_png(root, game, id).unwrap();
    assert_eq!(image::guess_format(&data).unwrap(), image::ImageFormat::Png);
    let png = image::load_from_memory(&data).unwrap();
    assert_eq!((png.width(), png.height()), (670, 305));
    assert!(db.screenshot_for_explorer(root, game + 1, id).is_err());
    assert!(db.screenshot_png(root, game + 1, id).is_err());
    fs::write(&path, "not an image").unwrap();
    assert!(db.screenshot_for_explorer(root, game, id).is_err());
    assert!(db.screenshot_png(root, game, id).is_err());
    let unexpected = root.join("Screenshots/1/shot.png.lnk");
    fs::write(&unexpected, SAMPLE).unwrap();
    Connection::open(root.join("library.db"))
        .unwrap()
        .execute(
            "UPDATE screenshots SET file_path='@Screenshots/1/shot.png.lnk'",
            [],
        )
        .unwrap();
    assert!(db.screenshot_for_explorer(root, game, id).is_err());
}

#[test]
fn restore_can_omit_photos_without_breaking_metadata() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("A", r"C:\a", "a.exe").unwrap();
    let input = root.join("shot.png");
    fs::write(&input, SAMPLE).unwrap();
    let shot = db.import_screenshot(root, id, &input).unwrap();
    for include in [false, true] {
        let archive = root.join(format!("{include}.fluobackup"));
        backup::create(root, &archive, include).unwrap();
        let staged = backup::stage(&archive, root).unwrap();
        let restored = Library::inspect(staged.path()).unwrap();
        assert_eq!(restored.screenshots(id).unwrap().len(), 1);
        assert_eq!(
            restored
                .screenshot_bytes(staged.path(), id, shot, false)
                .is_ok(),
            include
        );
    }
}

#[test]
fn untrusted_references_and_invalid_files_are_never_imported_or_used_as_banners() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("A", r"C:\a", "a.exe").unwrap();
    let input = root.join("bad.png");
    fs::write(&input, "not an image").unwrap();
    assert!(db.import_screenshot(root, id, &input).is_err());
    assert!(db.screenshots(id).unwrap().is_empty());
    fs::write(&input, SAMPLE).unwrap();
    assert!(db.import_screenshot(root, 99, &input).is_err());
    fs::create_dir_all(root.join("Screenshots/2")).unwrap();
    fs::write(root.join("Screenshots/2/copy.png"), SAMPLE).unwrap();
    let shot = db.import_screenshot(root, id, &input).unwrap();
    let writer = Connection::open(root.join("library.db")).unwrap();
    for reference in [
        input.to_str().unwrap(),
        r"@Screenshots\2\copy.png",
        r"@Screenshots\1\..\2\copy.png",
        "@Screenshots/1/../../bad.png",
        "@Covers/1.png",
    ] {
        writer
            .execute("UPDATE screenshots SET file_path=?1", [reference])
            .unwrap();
        assert!(db.screenshot_bytes(root, id, shot, false).is_err());
        assert!(db.screenshot_for_explorer(root, id, shot).is_err());
        assert!(db.screenshot_png(root, id, shot).is_err());
        assert!(db.screenshot_as_banner(root, id, shot).is_err());
    }
}
