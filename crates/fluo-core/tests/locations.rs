use fluo_core::{Library, locations::Location};
use rusqlite::Connection;
use std::fs;

#[test]
fn game_folder_requires_an_existing_local_directory_for_the_selected_game() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let folder = root.join("Лето 旅");
    fs::create_dir(&folder).unwrap();
    let mut db = Library::open(root).unwrap();
    let id = db
        .add_game("Test", folder.to_str().unwrap(), "test.exe")
        .unwrap();
    assert_eq!(db.game_folder(id).unwrap(), folder);
    assert!(db.game_folder(id + 1).is_err());
    let writer = Connection::open(root.join("library.db")).unwrap();
    let file = folder.join("test.exe");
    fs::write(&file, b"test").unwrap();
    for invalid in [
        file.to_str().unwrap(),
        root.join("missing").to_str().unwrap(),
        folder.join("..").to_str().unwrap(),
        "relative",
        r"\\example.invalid\test",
        "https://vndb.org/v42",
        "shell:AppsFolder",
    ] {
        writer
            .execute("UPDATE games SET folder_path=?1", [invalid])
            .unwrap();
        assert!(db.game_folder(id).is_err(), "{invalid}");
    }
}

#[test]
fn display_mode_discloses_no_local_path() {
    use fluo_core::locations::Layout;
    assert_eq!(Layout::Preview.kind(), "preview");
    assert_eq!(Layout::Portable.kind(), "portable");
    let installed = Layout::Installed {
        app: "private".into(),
    };
    assert_eq!(installed.kind(), "installed");
}

#[test]
fn preview_never_consults_stable_storage_or_the_portable_marker() {
    use fluo_core::locations::Layout;
    let lab = tempfile::tempdir().unwrap();
    let app = lab.path().join("Папка 旅");
    fs::create_dir(&app).unwrap();
    // An invalid marker would make a production launch fail closed.
    fs::create_dir(app.join("portable.txt")).unwrap();
    fs::write(app.join("Data"), b"occupied").unwrap();
    let exe = app.join("Fluo.exe");
    let (layout, root) = Layout::preview(&exe).unwrap();
    assert_eq!(root, app.join("PreviewData"));
    assert_eq!(layout.backups(&root), app.join("PreviewBackups"));
    assert_eq!(layout.lock(&root), app.join("Fluo.preview.lock"));
    assert_eq!(layout.previous(&root), app.join("PreviewData.previous"));
    assert!(Layout::stable(&exe, || panic!("invalid marker must not fall through")).is_err());
    assert!(!root.exists());
    assert_eq!(fs::read(app.join("Data")).unwrap(), b"occupied");
}

#[test]
fn stable_paths_match_the_legacy_install_and_follow_a_moved_portable_folder() {
    use fluo_core::locations::Layout;
    let lab = tempfile::tempdir().unwrap();
    let app = lab.path().join("Визуальные новеллы 旅");
    let local = lab.path().join("Local");
    fs::create_dir(&app).unwrap();
    fs::create_dir(&local).unwrap();
    let exe = app.join("Fluo.exe");
    assert!(Layout::stable(&exe, || None).is_err());
    let (installed, root) = Layout::stable(&exe, || Some(local.clone())).unwrap();
    assert_eq!(root, local.join("Fluo"));
    assert!(!root.exists());
    fs::create_dir(&root).unwrap();
    assert_eq!(Location::App.prepare_in(&root, &installed).unwrap(), app);
    assert_eq!(
        Location::Backup.prepare_in(&root, &installed).unwrap(),
        root.join("Backups")
    );
    assert_eq!(
        Location::Automatic
            .display_path_in(&root, &installed)
            .unwrap(),
        root.join("Backups")
    );
    assert!(!app.join("PreviewData").exists());
    fs::write(app.join("portable.txt"), b"").unwrap();
    let moved = lab.path().join("Перенос 旅");
    fs::rename(app, &moved).unwrap();
    let (portable, data) = Layout::stable(&moved.join("Fluo.exe"), || {
        panic!("portable must not consult LocalAppData")
    })
    .unwrap();
    assert_eq!(data, moved.join("Data"));
    assert_eq!(portable.backups(&data), data.join("Backups"));
    assert!(!data.exists());
    assert_ne!(
        portable.lock(&data),
        Layout::Preview.lock(&moved.join("PreviewData"))
    );
    assert_eq!(portable.previous(&data), moved.join("Data.previous"));
    assert_eq!(installed.previous(&root), local.join("Fluo.previous"));
}

#[test]
fn scheduled_copies_use_the_layout_default_without_approving_custom_profile_subfolders() {
    use fluo_core::{backup::schedule, locations::Layout};
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().join("Data");
    fs::create_dir(&root).unwrap();
    Library::open(&root).unwrap();
    let layout = Layout::Portable;
    let backups = Location::Backup.prepare_in(&root, &layout).unwrap();
    let unrelated = backups.join("personal.fluobackup");
    fs::write(&unrelated, b"keep").unwrap();
    assert!(schedule::choose_folder(&root, Some(&backups)).is_err());
    schedule::configure(
        &root,
        schedule::Plan {
            enabled: true,
            days: 1,
            keep: 1,
            screenshots: false,
        },
    )
    .unwrap();
    let now = time::OffsetDateTime::now_utc();
    let first = schedule::run_if_due_in(&root, &layout, now)
        .unwrap()
        .unwrap()
        .path;
    assert_eq!(first.parent(), Some(backups.as_path()));
    assert!(first.is_file());
    assert!(
        schedule::run_if_due_in(&root, &layout, now)
            .unwrap()
            .is_none()
    );
    let second = schedule::run_if_due_in(&root, &layout, now + time::Duration::days(2))
        .unwrap()
        .unwrap();
    assert!(second.path.is_file());
    assert!(!first.exists());
    assert_eq!(fs::read(&unrelated).unwrap(), b"keep");
    assert!(!lab.path().join("PreviewBackups").exists());
}

#[cfg(windows)]
#[test]
fn stable_default_archives_cannot_be_redirected_through_a_junction() {
    use fluo_core::{backup::schedule, locations::Layout};
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().join("Data");
    fs::create_dir(&root).unwrap();
    let outside = lab.path().join("outside");
    fs::create_dir(&outside).unwrap();
    Library::open(&root).unwrap();
    let status=std::process::Command::new("pwsh")
        .args(["-NonInteractive","-NoProfile","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path ./Data/Backups -Target (Resolve-Path -LiteralPath ./outside).Path | Out-Null"])
        .current_dir(lab.path()).status().unwrap();
    assert!(status.success());
    assert!(
        Location::Backup
            .prepare_in(&root, &Layout::Portable)
            .is_err()
    );
    schedule::configure(
        &root,
        schedule::Plan {
            enabled: true,
            days: 1,
            keep: 1,
            screenshots: false,
        },
    )
    .unwrap();
    assert!(
        schedule::run_if_due_in(&root, &Layout::Portable, time::OffsetDateTime::now_utc()).is_err()
    );
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    fs::remove_dir(root.join("Backups")).unwrap();
}

#[test]
fn vndb_link_is_derived_from_the_canonical_assigned_id_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut db = Library::open(root).unwrap();
    let id = db.add_game("Test", r"C:\Games\Test", "test.exe").unwrap();
    assert!(db.game_vndb_link(id).is_err());
    let writer = Connection::open(root.join("library.db")).unwrap();
    for invalid in [
        "v0",
        "V012",
        "v4/other",
        "https://other.invalid",
        "v2?test=1",
        "v2#details",
        "v4\n",
        "v42\0.exe",
    ] {
        writer
            .execute("UPDATE games SET vndb_id=?1", [invalid])
            .unwrap();
        assert!(db.game_vndb_link(id).is_err(), "{invalid}");
    }
    writer
        .execute("UPDATE games SET vndb_id='v42'", [])
        .unwrap();
    assert_eq!(db.game_vndb_link(id).unwrap(), "https://vndb.org/v42");
    assert!(db.game_vndb_link(id + 1).is_err());
}

#[test]
fn listing_folders_is_read_only_and_opening_uses_only_fixed_destinations() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().join("PreviewData");
    fs::create_dir(&root).unwrap();
    Library::open(&root).unwrap();
    for (kind, path) in [
        (Location::App, lab.path().to_owned()),
        (Location::Data, root.clone()),
        (Location::Backup, lab.path().join("PreviewBackups")),
        (Location::Automatic, lab.path().join("PreviewBackups")),
        (Location::Covers, root.join("Covers")),
        (Location::Banners, root.join("Banners")),
        (Location::Screenshots, root.join("Screenshots")),
    ] {
        let existed = path.exists();
        assert_eq!(kind.display_path(&root).unwrap(), path);
        assert_eq!(path.exists(), existed);
        assert_eq!(kind.prepare(&root).unwrap(), path);
        assert!(path.is_dir());
    }
    for value in ["../secret", "screenshots/42", "file:///test", r"C:\Windows"] {
        assert!(serde_json::from_value::<Location>(serde_json::json!(value)).is_err());
    }
}

#[test]
fn only_a_local_choice_may_open_external_media_or_automatic_backups() {
    use fluo_core::{Settings, backup::schedule};
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().join("PreviewData");
    fs::create_dir(&root).unwrap();
    Library::open(&root).unwrap();
    let external = tempfile::tempdir().unwrap();
    let images = external.path().join("images");
    let archives = external.path().join("archives");
    fs::create_dir(&images).unwrap();
    fs::create_dir(&archives).unwrap();
    Settings::load(&root)
        .unwrap()
        .choose_capture_directory(&root, Some(&images))
        .unwrap();
    schedule::choose_folder(&root, Some(&archives)).unwrap();
    assert_eq!(Location::Screenshots.prepare(&root).unwrap(), images);
    assert_eq!(Location::Automatic.prepare(&root).unwrap(), archives);
    assert_ne!(Location::Backup.prepare(&root).unwrap(), archives);
    fs::remove_dir(&images).unwrap();
    fs::remove_dir(&archives).unwrap();
    assert!(Location::Screenshots.prepare(&root).is_err());
    assert!(Location::Automatic.prepare(&root).is_err());
    assert!(!images.exists() && !archives.exists());
    fs::remove_file(root.join("screenshots-local.json")).unwrap();
    fs::remove_file(root.join("backup-local.json")).unwrap();
    assert_eq!(
        Location::Screenshots.prepare(&root).unwrap(),
        root.join("Screenshots")
    );
    assert_eq!(
        Location::Automatic.prepare(&root).unwrap(),
        lab.path().join("PreviewBackups")
    );
}

#[test]
fn blocked_folders_never_overwrite_an_existing_file_or_follow_a_junction() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path().join("PreviewData");
    fs::create_dir(&root).unwrap();
    Library::open(&root).unwrap();
    let file = root.join("Banners");
    fs::write(&file, b"keep").unwrap();
    assert!(Location::Banners.prepare(&root).is_err());
    assert_eq!(fs::read(file).unwrap(), b"keep");
    #[cfg(windows)]
    {
        fs::create_dir(lab.path().join("outside")).unwrap();
        let status=std::process::Command::new("pwsh")
            .args(["-NonInteractive","-NoProfile","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path ./PreviewData/Covers -Target (Resolve-Path -LiteralPath ./outside).Path | Out-Null"])
            .current_dir(lab.path()).status().unwrap();
        assert!(status.success());
        assert!(Location::Covers.display_path(&root).is_err());
        assert!(Location::Covers.prepare(&root).is_err());
    }
}
