use fluo_core::{ArtKind, Library, Settings, backup};
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;

const SAMPLE: &[u8] = include_bytes!("../../../Fluo.App/Assets/fluo.png");

#[test]
fn clearing_one_slot_preserves_files_and_rejects_stale_clear_and_import() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let src = root.join("image.png");
    fs::write(&src, SAMPLE).unwrap();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Sample", r"C:\Demo", "demo.exe").unwrap();
    let empty = db.art_state(id, ArtKind::Cover).unwrap();
    db.import_art_if_current(root, id, ArtKind::Cover, &src, &empty)
        .unwrap();
    db.import_art(root, id, ArtKind::Banner, &src).unwrap();
    let before = db.art_state(id, ArtKind::Cover).unwrap();
    assert!(db.snapshot().unwrap().games[0].custom_banner);
    assert!(
        db.import_art_if_current(root, id, ArtKind::Cover, &src, &empty)
            .is_err()
    );
    assert!(db.clear_art(id, ArtKind::Cover, &empty).is_err());
    assert!(db.clear_art(id, ArtKind::Banner, &before).is_err());
    db.clear_art(id, ArtKind::Cover, &before).unwrap();
    assert_eq!(db.art_state(id, ArtKind::Cover).unwrap(), empty);
    assert!(!db.snapshot().unwrap().games[0].custom_cover);
    assert!(db.clear_art(id, ArtKind::Cover, &before).is_err());
    assert_eq!(db.art_bytes(root, id, ArtKind::Banner).unwrap(), SAMPLE);
    assert_eq!(fs::read_dir(root.join("Covers")).unwrap().count(), 1);
    assert_eq!(fs::read(src).unwrap(), SAMPLE);
}
#[test]
fn restores_custom_art_with_portable_paths_and_settings() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let src = root.join("my-icon.png");
    fs::write(&src, SAMPLE).unwrap();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Sample", r"C:\Demo", "demo.exe").unwrap();
    for kind in [ArtKind::Cover, ArtKind::Banner] {
        db.import_art(root, id, kind, &src).unwrap();
        assert_eq!(db.art_bytes(root, id, kind).unwrap(), SAMPLE);
    }
    let mut settings = Settings::load(root).unwrap();
    let mut opts = settings.library_options();
    assert!(opts.grid && opts.blur);
    assert_eq!(opts.width, 180.);
    opts.grid = false;
    opts.width = 500.;
    settings.set_library_options(&opts);
    settings.save(root).unwrap();
    let archive = root.join("backup.fluobackup");
    backup::create(root, &archive, false).unwrap();
    let staged = backup::stage(&archive, root).unwrap();
    let other = Library::inspect(staged.path()).unwrap();
    let data = other.snapshot().unwrap();
    let game = &data.games[0];
    assert!(game.custom_cover && game.cover.as_ref().unwrap().starts_with("@Covers\\"));
    assert!(game.banner.as_ref().unwrap().starts_with("@Banners\\"));
    for kind in [ArtKind::Cover, ArtKind::Banner] {
        assert_eq!(other.art_bytes(staged.path(), id, kind).unwrap(), SAMPLE);
    }
    let prefs = Settings::load(staged.path()).unwrap().library_options();
    assert_eq!(prefs.width, 320.);
    assert!(!prefs.grid);
}

#[test]
fn rejects_broken_files_and_references_outside_the_selected_art_folder() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Demo", r"C:\Test", "demo.exe").unwrap();
    let src = root.join("example.png");
    fs::write(&src, b"<svg></svg>").unwrap();
    assert!(db.import_art(root, id, ArtKind::Cover, &src).is_err());
    fs::write(&src, SAMPLE).unwrap();
    db.import_art(root, id, ArtKind::Banner, &src).unwrap();
    let writer = Connection::open(root.join("library.db")).unwrap();
    let banner = db.snapshot().unwrap().games[0].banner.clone().unwrap();
    for path in [
        src.to_str().unwrap(),
        r"@Covers\..\example.png",
        r"@Covers\demo.jpg:stream",
        &banner,
    ] {
        writer
            .execute("UPDATE games SET cover_path=?1", [path])
            .unwrap();
        assert!(db.art_bytes(root, id, ArtKind::Cover).is_err());
    }
    assert!(db.import_art(root, id + 1, ArtKind::Cover, &src).is_err());
    // Unknown games are rejected before creating any staging directory.
    assert!(!root.join("Covers").exists());
}
