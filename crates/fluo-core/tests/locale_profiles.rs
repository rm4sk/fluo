use fluo_core::{
    Settings,
    locale::{LocaleChange, LocaleProgram::*, ProfileLanguage::*},
};
use std::fs;
use tempfile::tempdir;

fn configured(path: &std::path::Path) -> Settings {
    let mut prefs = Settings::default();
    for exe in ["LEProc.exe", "LRProc.exe"] {
        fs::write(path.join(exe), []).unwrap();
    }
    let dir = path.display().to_string();
    prefs
        .change_locale(LocaleChange::Emulator(dir.clone()))
        .unwrap();
    prefs.change_locale(LocaleChange::Remulator(dir)).unwrap();
    prefs
}

#[test]
fn plans_are_read_only_and_install_the_four_upstream_profiles_once() {
    let dir = tempdir().unwrap();
    let prefs = configured(dir.path());
    for (tool, file, lang, id, fields) in [
        (
            Emulator,
            "LEConfig.xml",
            Japanese,
            "996a7a79-56da-4413-b6bf-1b8aa52fb492",
            "<Location>ja-JP</Location><Timezone>Tokyo Standard Time</Timezone>",
        ),
        (
            Emulator,
            "LEConfig.xml",
            Russian,
            "85252675-0fc9-4972-9a1a-d0982cb17d7e",
            "<Location>ru-RU</Location><Timezone>Russian Standard Time</Timezone>",
        ),
        (
            Remulator,
            "LRConfig.xml",
            Japanese,
            "faea7520-4608-4256-b9e8-73d3f82f6d41",
            "<CodePage>932</CodePage><LCID>1041</LCID><TimeZone>Tokyo Standard Time</TimeZone><Bias>540</Bias>",
        ),
        (
            Remulator,
            "LRConfig.xml",
            Russian,
            "63ace5a7-0e1c-49f0-b91a-07f92c170b87",
            "<CodePage>1251</CodePage><LCID>1049</LCID><TimeZone>Russian Standard Time</TimeZone><Bias>180</Bias>",
        ),
    ] {
        let path = dir.path().join(file);
        let before = fs::read(&path).ok();
        let plan = prefs.plan_locale_profile(tool, lang).unwrap();
        assert_eq!(plan.config, path);
        assert!(!plan.existing);
        assert_eq!(fs::read(&path).ok(), before);
        assert_eq!(plan.backup.is_some(), before.is_some());
        prefs.add_locale_profile(tool, lang, &plan.stamp).unwrap();
        assert_eq!(plan.backup.map(|file| fs::read(file).unwrap()), before);
        let xml = fs::read_to_string(&path).unwrap();
        assert!(xml.contains(id) && xml.contains(fields));
        assert!(xml.contains("<RunAsAdmin>false</RunAsAdmin>"));
        assert!(xml.contains(if file == "LRConfig.xml" {
            r#"<Profiles Type="exe">"#
        } else {
            r#"MainMenu="false""#
        }));
        assert!(prefs.plan_locale_profile(tool, lang).unwrap().existing);
        assert!(prefs.add_locale_profile(tool, lang, &plan.stamp).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), xml);
    }
}

#[test]
fn install_preserves_custom_xml_and_reuses_an_unprivileged_profile() {
    let dir = tempdir().unwrap();
    let prefs = configured(dir.path());
    let file = dir.path().join("LEConfig.xml");
    let before = concat!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n",
        r#"<LEConfig><!-- 旅 --><Profiles><Profile Guid="11111111-2222-3333-4444-555555555555" Name="Mine &amp; Yours"><Location>ja-JP</Location></Profile><Profile Guid="11111111-2222-3333-4444-777777777777"><Location>ru-RU</Location><RunAsAdmin>true</RunAsAdmin></Profile></Profiles><Extra /></LEConfig>"#
    );
    fs::write(&file, before).unwrap();
    let found = prefs.plan_locale_profile(Emulator, Japanese).unwrap();
    assert!(found.existing && found.backup.is_none());
    let plan = prefs.plan_locale_profile(Emulator, Russian).unwrap();
    assert!(!plan.existing);
    prefs
        .add_locale_profile(Emulator, Russian, &plan.stamp)
        .unwrap();
    let xml = fs::read_to_string(file).unwrap();
    assert!(xml.starts_with(before.split_once("</Profiles>").unwrap().0));
    assert!(xml.ends_with("</Profiles><Extra /></LEConfig>"));
    assert_eq!(fs::read_to_string(plan.backup.unwrap()).unwrap(), before);
}

#[test]
fn changed_path_file_language_and_existing_backup_cancel_without_mutation() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    let prefs = configured(dir.path());
    let alt = configured(other.path());
    assert!(
        Settings::default()
            .plan_locale_profile(Emulator, Japanese)
            .is_err()
    );
    let plan = prefs.plan_locale_profile(Remulator, Japanese).unwrap();
    assert!(
        prefs
            .add_locale_profile(Remulator, Russian, &plan.stamp)
            .is_err()
    );
    assert!(
        alt.add_locale_profile(Remulator, Japanese, &plan.stamp)
            .is_err()
    );
    assert!(!other.path().join("LRConfig.xml").exists());
    let original = "<LRConfig><Profiles Type=\"exe\" /></LRConfig>";
    fs::write(&plan.config, original).unwrap();
    assert!(
        prefs
            .add_locale_profile(Remulator, Japanese, &plan.stamp)
            .is_err()
    );
    let next = prefs.plan_locale_profile(Remulator, Japanese).unwrap();
    let backup = next.backup.unwrap();
    fs::write(&backup, "user copy").unwrap();
    assert!(
        prefs
            .add_locale_profile(Remulator, Japanese, &next.stamp)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&backup).unwrap(), "user copy");
    assert_eq!(fs::read_to_string(&plan.config).unwrap(), original);
    fs::remove_file(backup).unwrap();
    prefs
        .add_locale_profile(Remulator, Japanese, &next.stamp)
        .unwrap();
    assert!(
        prefs
            .plan_locale_profile(Remulator, Japanese)
            .unwrap()
            .existing
    );
}

#[test]
fn refuses_damaged_foreign_or_ambiguous_documents_and_colliding_ids() {
    let dir = tempdir().unwrap();
    let prefs = configured(dir.path());
    let path = dir.path().join("LEConfig.xml");
    for original in [
        "",
        "<LEConfig><Profiles>",
        "<LRConfig><Profiles/></LRConfig>",
        "<LEConfig><Profiles/><Profiles/></LEConfig>",
        "<LEConfig><Profiles/></LEConfig><Other/>",
        "<!DOCTYPE LEConfig><LEConfig><Profiles/></LEConfig>",
        "<?xml version=\"1.0\" encoding=\"windows-1251\"?><LEConfig><Profiles/></LEConfig>",
        r#"<LEConfig><Profiles><Profile Guid="{996A7A79-56DA-4413-B6BF-1B8AA52FB492}"><Location>ja-JP</Location><Parameter>--custom</Parameter></Profile></Profiles></LEConfig>"#,
    ] {
        fs::write(&path, original).unwrap();
        assert!(
            prefs.plan_locale_profile(Emulator, Japanese).is_err(),
            "{original}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}

#[test]
fn remulator_adds_missing_type_and_the_launcher_selects_the_new_profile() {
    let dir = tempdir().unwrap();
    let folder = dir.path();
    let prefs = configured(folder);
    let path = folder.join("LRConfig.xml");
    fs::write(
        &path,
        r#"<LRConfig><Profiles Custom="1"><!--keep--></Profiles></LRConfig>"#,
    )
    .unwrap();
    let mut db = fluo_core::Library::open(folder).unwrap();
    fs::write(folder.join("game.exe"), []).unwrap();
    let game = db
        .add_game("Test", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    let mut cmd = db.launch_options(game).unwrap();
    cmd.locale_method = 3;
    cmd.locale = "ru-RU".into();
    assert!(cmd.resolve_with_locale(&prefs.locale_tools()).is_err());
    let plan = prefs.plan_locale_profile(Remulator, Russian).unwrap();
    prefs
        .add_locale_profile(Remulator, Russian, &plan.stamp)
        .unwrap();
    let updated = fs::read_to_string(&path).unwrap();
    assert!(updated.contains(r#"<Profiles Type="exe" Custom="1"><!--keep-->"#));
    let launch = cmd.resolve_with_locale(&prefs.locale_tools()).unwrap();
    assert_eq!(launch.tool, folder.join("LRProc.exe"));
    assert!(
        launch
            .args
            .starts_with("63ace5a7-0e1c-49f0-b91a-07f92c170b87 ")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), updated);
}

#[test]
fn rejects_linked_or_oversized_input_and_symlinks_at_confirmation() {
    let dir = tempdir().unwrap();
    let prefs = configured(dir.path());
    let path = dir.path().join("LEConfig.xml");
    let plan = prefs.plan_locale_profile(Emulator, Japanese).unwrap();
    let file = fs::File::create(&path).unwrap();
    file.set_len(4 * 1024 * 1024 + 1).unwrap();
    drop(file);
    assert!(
        prefs
            .add_locale_profile(Emulator, Japanese, &plan.stamp)
            .is_err()
    );
    assert_eq!(fs::metadata(&path).unwrap().len(), 4 * 1024 * 1024 + 1);
    fs::remove_file(&path).unwrap();
    let other = dir.path().join("external.xml");
    let original = "<LEConfig><Profiles/></LEConfig>";
    fs::write(&other, original).unwrap();
    #[cfg(windows)]
    if let Err(err) = std::os::windows::fs::symlink_file(&other, &path) {
        if err.raw_os_error() == Some(1314) {
            return;
        }
        panic!("{err}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &path).unwrap();
    assert!(prefs.plan_locale_profile(Emulator, Japanese).is_err());
    assert!(
        prefs
            .add_locale_profile(Emulator, Japanese, &plan.stamp)
            .is_err()
    );
    assert_eq!(fs::read_to_string(other).unwrap(), original);
}
