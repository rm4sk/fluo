use fluo_core::{
    Library, Settings,
    capture::{Frame, Source, base_name},
};
use std::fs;
use tempfile::tempdir;
const STAMP: &str = "2026-12-28_12-34-56";
fn shot() -> Frame {
    Frame {
        width: 3,
        height: 2,
        rgb: [80, 30, 240].repeat(6),
    }
}

#[test]
fn naming_supports_case_insensitive_game_placeholders_sanitization_and_utf16_limit() {
    assert_eq!(base_name("", "Sample", STAMP).unwrap(), STAMP);
    assert_eq!(
        base_name("  {GaMe}-  ", "Привет: 旅?", STAMP).unwrap(),
        format!("Привет_ 旅_-{STAMP}")
    );
    let name = base_name("{game}", &"😀".repeat(90), STAMP).unwrap();
    assert_eq!(name.encode_utf16().count(), 100);
    assert!(base_name("", "", r"..\escaped").is_err());
    let name = base_name("../{game}", "..\u{002f}.", STAMP).unwrap();
    assert!(!name.contains("..") && !name.contains('/'));
}

#[test]
fn hotkey_capture_registers_both_formats_and_never_replaces_a_previous_frame() {
    let dir = tempdir().unwrap();
    let r = dir.path();
    let mut db = Library::open(r).unwrap();
    let id = db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
    let mut settings = Settings::load(r).unwrap();
    let mut prefs = settings.capture();
    assert_eq!(prefs.quality, 92);
    prefs.prefix = "{game}".into();
    settings.save_capture(r, &prefs).unwrap();
    for _ in 0..2 {
        let n = db.save_frame(r, id, shot(), Source::Hotkey, STAMP).unwrap();
        let data = db.screenshot_bytes(r, id, n, false).unwrap();
        assert_eq!(
            image::load_from_memory(&data).unwrap().to_rgb8().into_raw(),
            shot().rgb
        );
    }
    assert!(
        r.join(format!("Screenshots/{id}/Sample_{STAMP}_2.png"))
            .exists()
    );
    prefs.format = "jpg".into();
    prefs.quality = 80;
    settings.save_capture(r, &prefs).unwrap();
    let n = db.save_frame(r, id, shot(), Source::Manual, STAMP).unwrap();
    let rows = db.screenshots(id).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].source.as_deref(), Some("manual"));
    assert_eq!((rows[0].width, rows[0].height), (3, 2));
    assert_eq!(rows[1].source.as_deref(), Some("hotkey"));
    assert!(
        db.screenshot_bytes(r, id, n, false)
            .unwrap()
            .starts_with(&[255, 216, 255])
    );
    assert!(!db.screenshot_bytes(r, id, n, true).unwrap().is_empty());
}
#[test]
fn external_folder_requires_an_explicit_local_choice_even_after_restore() {
    let dir = tempdir().unwrap();
    let r = dir.path();
    let custom = tempdir().unwrap();
    let mut db = Library::open(r).unwrap();
    let id = db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
    let mut settings = Settings::load(r).unwrap();
    settings
        .choose_capture_directory(r, Some(custom.path()))
        .unwrap();
    let n = db.save_frame(r, id, shot(), Source::Hotkey, STAMP).unwrap();
    assert!(custom.path().join(format!("{id}/{STAMP}.png")).exists());
    assert!(db.screenshot_bytes(r, id, n, false).is_ok());
    fs::remove_file(r.join("screenshots-local.json")).unwrap();
    assert!(db.screenshot_bytes(r, id, n, false).is_err());
    let next = db.save_frame(r, id, shot(), Source::Manual, STAMP).unwrap();
    assert!(r.join(format!("Screenshots/{id}/{STAMP}.png")).exists());
    assert!(db.screenshot_bytes(r, id, next, false).is_ok());
    assert!(
        settings
            .choose_capture_directory(r, Some(&custom.path().join("missing")))
            .is_err()
    );
}

#[test]
fn invalid_pixels_options_and_unavailable_folder_do_not_leave_records() {
    let dir = tempdir().unwrap();
    let r = dir.path();
    let mut db = Library::open(r).unwrap();
    let id = db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
    let mut settings = Settings::load(r).unwrap();
    let mut prefs = settings.capture();
    prefs.quality = 49;
    assert!(settings.save_capture(r, &prefs).is_err());
    let mut frame = shot();
    frame.rgb.pop();
    assert!(db.save_frame(r, id, frame, Source::Manual, STAMP).is_err());
    assert!(
        db.save_frame(r, id + 1, shot(), Source::Hotkey, STAMP)
            .is_err()
    );
    fs::write(r.join("Screenshots"), b"occupied").unwrap();
    assert!(db.save_frame(r, id, shot(), Source::Manual, STAMP).is_err());
    assert!(db.screenshots(id).unwrap().is_empty());
}
#[test]
fn rendered_png_is_checked_before_gallery_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("frame.png");
    std::fs::write(&file, b"broken").unwrap();
    assert!(fluo_core::capture::Frame::from_png(&file).is_err());
    let img = image::RgbaImage::from_pixel(19, 10, image::Rgba([1, 100, 255, 255]));
    img.save(&file).unwrap();
    let frame = fluo_core::capture::Frame::from_png(&file).unwrap();
    assert_eq!((frame.width, frame.height), (19, 10));
    assert_eq!(frame.rgb, [1, 100, 255].repeat(190));
}
