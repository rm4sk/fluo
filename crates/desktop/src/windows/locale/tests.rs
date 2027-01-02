use super::*;
use std::fs;
use tempfile::tempdir;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

fn no_registry(_: HKEY, _: &str, _: &str) -> Option<String> {
    None
}

fn empty() -> LocaleTools {
    LocaleTools::default()
}

#[test]
fn registered_tool_wins_over_luna_and_supports_unicode_file_uris() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("Эмулятор #1 旅");
    fs::create_dir(&dir).unwrap();
    let exe = dir.join("LEProc.exe");
    fs::write(&exe, []).unwrap();
    let dll = url::Url::from_file_path(dir.join("shell.dll")).unwrap();
    let result = discover(
        empty(),
        2,
        false,
        |hive, key, value| {
            assert_eq!(hive, HKEY_CURRENT_USER);
            assert_eq!(
                key,
                r"Software\Classes\CLSID\{C52B9871-E5E9-41FD-B84D-C5ACADBEC7AE}\InprocServer32"
            );
            assert_eq!(value, "CodeBase");
            Some(dll.to_string())
        },
        || panic!("a registered LE should avoid the portable search"),
    );
    assert_eq!(result.tools.emulator_path(), Some(exe));
}

#[test]
fn stale_user_registration_falls_back_to_machine_and_uses_only_lrproc() {
    let tmp = tempdir().unwrap();
    let exe = tmp.path().join("LRProc.exe");
    fs::write(&exe, []).unwrap();
    let result = discover(
        empty(),
        3,
        false,
        |hive, key, _| {
            assert!(key.contains("{D5D46CFE-9467-3646-BAD1-3534DAA31492}"));
            let dll = if hive == HKEY_LOCAL_MACHINE {
                "shell.dll"
            } else {
                "absent/shell.dll"
            };
            Some(tmp.path().join(dll).display().to_string())
        },
        || None,
    );
    assert_eq!(result.tools.remulator_path(), Some(exe));
}

#[test]
fn fixed_paths_take_precedence_even_if_invalid_and_admin_requires_manual_paths() {
    let tmp = tempdir().unwrap();
    let missing = tmp.path().join("absent").display().to_string();
    for (method, admin) in [(0, false), (1, true), (2, false)] {
        let manual = LocaleTools {
            emulator: missing.clone(),
            ..empty()
        };
        let result = discover(
            manual,
            method,
            admin,
            |_, _, _| panic!("unexpected registry read"),
            || panic!("unexpected portable lookup"),
        );
        assert_eq!(result.tools.emulator, missing);
        assert!(result.tools.emulator_path().is_none());
    }
}

#[test]
fn portable_installation_provides_three_tools_without_saving_or_exposing_paths() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("files/Locale");
    for relative in [
        "Locale.Emulator/LEProc.exe",
        "Locale_Remulator/LRProc.exe",
        "ntleas046_x64/x64/ntleas.exe",
    ] {
        let file = base.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, []).unwrap();
    }
    let result = discover(empty(), 1, false, no_registry, || Some(base.clone()));
    assert_eq!(
        result.tools.emulator_path(),
        Some(base.join("Locale.Emulator/LEProc.exe"))
    );
    assert_eq!(
        result.tools.remulator_path(),
        Some(base.join("Locale_Remulator/LRProc.exe"))
    );
    assert_eq!(
        result.tools.ntleas_path(true),
        Some(base.join("ntleas046_x64/x64/ntleas.exe"))
    );
    assert_eq!(result.tools.ntleas_path(false), None);
    assert_eq!(
        serde_json::to_value(result.status()).unwrap(),
        serde_json::json!({"emulator":"luna","remulator":"luna","ntleas":"luna"})
    );
}

#[test]
fn candidates_must_be_local_files_and_not_web_addresses_or_commands() {
    let tmp = tempdir().unwrap();
    fs::write(tmp.path().join("LEProc.exe"), []).unwrap();
    for bad in [
        "https://host/share/shell.dll",
        "file://host/share/shell.dll",
        r"\\host\share\shell.dll",
        r"relative\file.dll",
        r"C:\Folder\..\bad.dll",
    ] {
        let result = discover(empty(), 2, false, |_, _, _| Some(bad.into()), || None);
        assert!(result.tools.emulator.is_empty(), "{bad}");
    }
    let raw = format!("\"{}\" --argument", tmp.path().join("shell.dll").display());
    assert!(
        discover(empty(), 2, false, |_, _, _| Some(raw.clone()), || None)
            .tools
            .emulator
            .is_empty()
    );
}

#[test]
fn launch_and_draft_choose_the_same_discovered_tool_for_a_64_bit_game() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let mut image = [0u8; 70];
    image[0..2].copy_from_slice(b"MZ");
    image[60] = 64;
    image[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    fs::write(dir.join("game.exe"), image).unwrap();
    let mut library = fluo_core::Library::open(dir).unwrap();
    let game = library
        .add_game("Demo", dir.to_str().unwrap(), "game.exe")
        .unwrap();
    let mut draft = library.launch_options(game).unwrap();
    draft.locale_method = 1;
    let nt = dir.join("ntleas046_x64/x64/ntleas.exe");
    fs::create_dir_all(nt.parent().unwrap()).unwrap();
    fs::write(&nt, []).unwrap();
    let tools = discover(empty(), draft.locale_method, false, no_registry, || {
        Some(dir.to_owned())
    })
    .tools;
    assert_eq!(
        library.preview_locale(game, &draft, &tools).unwrap().tool,
        Some("Ntleas")
    );
    assert_eq!(draft.resolve_with_locale(&tools).unwrap().tool, nt);
    fs::remove_file(nt).unwrap();
    assert!(draft.resolve_with_locale(&tools).is_err());
}

#[test]
fn status_distinguishes_invalid_configuration_and_absence_from_a_valid_manual_tool() {
    let tmp = tempdir().unwrap();
    fs::write(tmp.path().join("LRProc.exe"), []).unwrap();
    let dir = tmp.path().display().to_string();
    let tools = LocaleTools {
        emulator: dir.clone(),
        remulator: dir,
        ..empty()
    };
    let result = discover(tools, 1, false, no_registry, || None);
    assert_eq!(
        serde_json::to_value(result.status()).unwrap(),
        serde_json::json!({"emulator":"invalid","remulator":"manual","ntleas":"missing"})
    );
}
