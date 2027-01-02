use fluo_core::{
    Library, Settings,
    locale::{LocaleChange, LocaleTools},
};
use std::fs;
use tempfile::tempdir;

fn write_game(file: &std::path::Path, machine: u16) {
    let mut bytes = [0u8; 144];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 128;
    bytes[128..132].copy_from_slice(b"PE\0\0");
    bytes[132..134].copy_from_slice(&machine.to_le_bytes());
    fs::write(file, bytes).unwrap();
}

#[test]
fn configured_profiles_choose_by_architecture_and_ignore_privileged_or_parameterized_entries() {
    let dir = tempdir().unwrap();
    let folder = dir.path();
    let mut db = Library::open(folder).unwrap();
    let game = db
        .add_game("Demo", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    let mut opts = db.launch_options(game).unwrap();
    opts.locale_method = 1;
    opts.locale = "ru-RU".into();
    opts.args = "--lang ru".into();
    opts.wrapper = "unused.exe".into();
    for tool in ["LEProc.exe", "LRProc.exe"] {
        fs::write(folder.join(tool), []).unwrap();
    }
    let xml = r#"<Profiles>
      <Profile Guid="11111111-2222-3333-4444-555555555555"><Location>ru-RU</Location><RunAsAdmin>true</RunAsAdmin></Profile>
      <Profile Guid="11111111-2222-3333-4444-777777777777"><Location>ru-RU</Location><Parameter>--extra</Parameter></Profile>
      <Profile Guid="{aaaaaAAA-bbbb-cccc-DDDD-EEEEEEEEEEEE}"><Location>ru-RU</Location><RunAsAdmin>false</RunAsAdmin></Profile>
    </Profiles>"#;
    let le = folder.join("LEConfig.xml");
    fs::write(&le, format!("<LEConfig>{xml}</LEConfig>")).unwrap();
    let lr = folder.join("LRConfig.xml");
    fs::write(&lr, format!("<LRConfig>{xml}</LRConfig>")).unwrap();
    let paths = LocaleTools {
        emulator: folder.display().to_string(),
        remulator: folder.join("LRProc.exe").display().to_string(),
        ..Default::default()
    };
    let exe = folder.join("game.exe");
    write_game(&exe, 0x14c);
    let command = opts.resolve_with_locale(&paths).unwrap();
    assert_eq!(
        db.preview_locale(game, &opts, &paths).unwrap().tool,
        Some("Locale Emulator")
    );
    assert_eq!(command.tool, folder.join("LEProc.exe"));
    assert_eq!(
        command.args,
        format!(
            "-runas aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee \"{}\" --lang ru",
            exe.display()
        )
    );
    for bits in [0x8664, 0xaa64] {
        write_game(&exe, bits);
        let command = opts.resolve_with_locale(&paths).unwrap();
        assert_eq!(
            db.preview_locale(game, &opts, &paths).unwrap().tool,
            Some("Locale Remulator")
        );
        assert_eq!(command.tool, folder.join("LRProc.exe"));
        assert_eq!(
            command.args,
            format!(
                "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee \"{}\" --lang ru",
                exe.display()
            )
        );
    }
    opts.locale_method = 2;
    assert!(opts.resolve_with_locale(&paths).is_err());
    assert_eq!(
        fs::read_to_string(&lr).unwrap(),
        format!("<LRConfig>{xml}</LRConfig>")
    );
    opts.locale_method = 3;
    fs::write(&lr, "<broken").unwrap();
    let info = db.preview_locale(game, &opts, &paths).unwrap();
    assert!(info.warning.unwrap().contains("профиля локали"));
    assert_eq!(fs::read_to_string(&lr).unwrap(), "<broken");
    assert!(opts.resolve_with_locale(&paths).is_err());
}

#[test]
fn configured_tools_validate_the_expected_executable_and_ntleas_bitness() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("x64")).unwrap();
    fs::write(root.join("x64/ntleas.exe"), []).unwrap();
    fs::write(root.join("LEProc.exe"), []).unwrap();
    let tools = LocaleTools {
        emulator: format!("\"{}\"", root.display()),
        remulator: root.join("LEProc.exe").display().to_string(),
        ntleas: root.display().to_string(),
        ..Default::default()
    };
    assert_eq!(tools.emulator_path(), Some(root.join("LEProc.exe")));
    assert_eq!(tools.remulator_path(), None);
    assert_eq!(tools.ntleas_path(true), Some(root.join("x64/ntleas.exe")));
    assert_eq!(tools.ntleas_path(false), None);
}

#[test]
fn ntleas_uses_per_language_arguments_and_never_takes_game_parameters() {
    let dir = tempdir().unwrap();
    let folder = dir.path();
    let mut db = Library::open(folder).unwrap();
    let game = db
        .add_game("Demo", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    let mut opts = db.launch_options(game).unwrap();
    opts.locale_method = 4;
    opts.args = "--not-for-ntleas".into();
    let exe = folder.join("game.exe");
    write_game(&exe, 0x8664);
    let nt = folder.join("x64/ntleas.exe");
    fs::create_dir(nt.parent().unwrap()).unwrap();
    fs::write(&nt, []).unwrap();
    let mut prefs = Settings::load(folder).unwrap();
    prefs
        .change_locale(LocaleChange::Ntleas(folder.display().to_string()))
        .unwrap();
    prefs
        .change_locale(LocaleChange::RuArgs("\"C1251\"".into()))
        .unwrap();
    prefs.save(folder).unwrap();
    let tools = Settings::load(folder).unwrap().locale_tools();
    let jp = opts.resolve_with_locale(&tools).unwrap();
    assert_eq!(jp.tool, nt);
    assert!(jp.args.ends_with(r#""C932" "L1041" "FMS PGothic" "P4""#));
    opts.locale = "ru-RU".into();
    let ru = opts.resolve_with_locale(&tools).unwrap();
    assert_eq!(ru.args, format!("\"{}\" \"C1251\"", exe.display()));
    db.set_launch_options(game, &opts).unwrap();
    let saved = db.launch_options(game).unwrap();
    assert_eq!(saved.locale_method, 4);
    assert_eq!(saved.locale, "ru-RU");
    assert!(opts.resolve_with_locale(&LocaleTools::default()).is_err());
}

#[test]
fn steam_link_contains_only_the_checked_app_id_even_with_custom_arguments() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = db
        .add_game("Demo", dir.path().to_str().unwrap(), "game.exe")
        .unwrap();
    let mut opts = db.launch_options(game).unwrap();
    opts.steam_id = Some(42);
    opts.via_steam = true;
    opts.args = "  --profile \"読書 /?x=7#1\"  ".into();
    let request = opts.steam_request().unwrap();
    assert_eq!(request.protocol_url(), "steam://rungameid/42");
    assert_eq!(
        request.client_args(),
        "-silent -applaunch 42 --profile \"読書 /?x=7#1\""
    );
    opts.args = "\0".into();
    assert!(opts.steam_request().is_none());
}

#[test]
fn steam_routing_requires_positive_id_and_never_overrides_an_explicit_tool() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let game = db
        .add_game("Demo", dir.path().to_str().unwrap(), "game.exe")
        .unwrap();
    let mut opts = db.launch_options(game).unwrap();
    opts.via_steam = true;
    opts.args = " -windowed ".into();
    assert!(opts.steam_request().is_none());
    opts.steam_id = Some(-42);
    assert!(opts.steam_request().is_none());
    opts.steam_id = Some(i64::from(i32::MAX) + 1);
    assert!(opts.steam_request().is_none());
    opts.steam_id = Some(42);
    opts.args = "a".repeat(32766 - "-silent -applaunch 42 ".len());
    assert!(opts.steam_request().is_some());
    opts.args.push('a');
    assert!(opts.steam_request().is_none());
    opts.args = " -windowed ".into();
    assert_eq!(
        opts.steam_request().unwrap().client_args(),
        "-silent -applaunch 42 -windowed"
    );
    opts.admin = true;
    assert!(opts.steam_request().is_none());
    opts.admin = false;
    opts.locale_method = 1;
    assert!(opts.steam_request().is_none());
    opts.locale_method = 0;
    opts.wrapper = "wrapper.exe".into();
    assert!(opts.steam_request().is_none());
    opts.wrapper.clear();
    opts.via_steam = false;
    assert!(opts.steam_request().is_none());
}

#[test]
fn preview_uses_the_draft_pe_and_fallback_without_saving_or_starting_a_game() {
    let dir = tempdir().unwrap();
    let folder = dir.path();
    let mut db = Library::open(folder).unwrap();
    let id = db
        .add_game("Demo", folder.to_str().unwrap(), "old.exe")
        .unwrap();
    let saved = db.launch_options(id).unwrap();
    let mut draft = saved.clone();
    draft.exe = "new.exe".into();
    draft.locale_method = 1;
    draft.wrapper = "does-not-exist.exe".into();
    let file = folder.join("new.exe");
    let tools = LocaleTools {
        ntleas: folder.display().to_string(),
        ..Default::default()
    };
    fs::write(folder.join("ntleas.exe"), []).unwrap();
    for (machine, arch) in [
        (0x014c, Some("x86")),
        (0x8664, Some("x64")),
        (0xaa64, Some("ARM64")),
        (0x1234, None),
    ] {
        write_game(&file, machine);
        let info = db.preview_locale(id, &draft, &tools).unwrap();
        assert_eq!(info.architecture, arch);
        assert_eq!(info.tool, Some("Ntleas"));
        assert!(info.warning.is_none());
        let command = draft.resolve_with_locale(&tools).unwrap();
        assert_eq!(command.tool, folder.join("ntleas.exe"));
    }
    fs::write(&file, [0; 8]).unwrap();
    assert_eq!(
        db.preview_locale(id, &draft, &tools).unwrap().architecture,
        None
    );
    assert_eq!(db.launch_options(id).unwrap(), saved);
}

#[test]
fn preview_rejects_stale_paths_and_explains_incompatible_tools_before_launch() {
    let dir = tempdir().unwrap();
    let folder = dir.path();
    let mut db = Library::open(folder).unwrap();
    let id = db
        .add_game("Demo", folder.to_str().unwrap(), "game.exe")
        .unwrap();
    let tools = LocaleTools::default();
    let mut draft = db.launch_options(id).unwrap();
    write_game(&folder.join("game.exe"), 0x8664);
    assert!(db.preview_locale(id, &draft, &tools).is_err());
    draft.locale_method = 2;
    let info = db.preview_locale(id, &draft, &tools).unwrap();
    assert_eq!(info.architecture, Some("x64"));
    assert!(info.tool.is_none());
    assert!(info.warning.unwrap().contains("64-битной"));
    draft.locale_method = 3;
    let info = db.preview_locale(id, &draft, &tools).unwrap();
    assert!(info.warning.unwrap().contains("Укажите путь"));
    draft.locale = "unsupported".into();
    assert!(db.preview_locale(id, &draft, &tools).is_err());
    draft.locale = "ru-RU".into();
    draft.exe = "..\\game.exe".into();
    assert!(db.preview_locale(id, &draft, &tools).is_err());
    draft.exe = "game.exe".into();
    draft.folder = folder.join("stale").display().to_string();
    assert!(db.preview_locale(id, &draft, &tools).is_err());
}
