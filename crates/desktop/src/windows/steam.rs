//! Detect Steam without reading or executing shell commands from the WebView.
use super::registry::registry_string;
use fluo_core::launch::SteamRequest;
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
};

#[derive(serde::Serialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub(crate) enum SteamClient {
    Client {
        #[serde(skip)]
        path: PathBuf,
    },
    Protocol,
    Unavailable,
}

pub(crate) fn steam_target(path: &Path, directory: bool) -> Option<PathBuf> {
    let target = if directory {
        path.join("steam.exe")
    } else {
        path.to_owned()
    };
    let name = target.file_name()?.to_str()?;
    if !name.eq_ignore_ascii_case("steam.exe") {
        return None;
    }
    fluo_core::launch::tool_path(&target).ok()
}

pub(crate) fn steam_client() -> SteamClient {
    detect_steam(registry_string)
}

fn detect_steam(read: impl Fn(HKEY, &str, &str) -> Option<String>) -> SteamClient {
    let user = r"Software\Valve\Steam";
    let machine = r"SOFTWARE\WOW6432Node\Valve\Steam";
    for (root, subkey, value, directory) in [
        (HKEY_CURRENT_USER, user, "SteamExe", false),
        (HKEY_CURRENT_USER, user, "SteamPath", true),
        (HKEY_LOCAL_MACHINE, machine, "InstallPath", true),
    ] {
        if let Some(raw) = read(root, subkey, value)
            && let Some(path) = steam_target(Path::new(&raw.replace('/', "\\")), directory)
        {
            return SteamClient::Client { path };
        }
    }
    // Only check whether a handler exists. Windows resolves the URI at launch.
    if read(HKEY_CLASSES_ROOT, r"steam\shell\open\command", "")
        .is_some_and(|s| !s.trim().is_empty())
    {
        SteamClient::Protocol
    } else {
        SteamClient::Unavailable
    }
}

/// Steam can hand off to another process. Only track the game's own image.
pub(crate) fn start_steam(request: SteamRequest) -> bool {
    match steam_client() {
        SteamClient::Client { path } => {
            let Some(folder) = path.parent() else {
                return false;
            };
            Command::new(&path)
                .current_dir(folder)
                .raw_arg(request.client_args())
                .spawn()
                .is_ok()
        }
        SteamClient::Protocol => super::shell_view("open", request.protocol_url().as_ref()).is_ok(),
        SteamClient::Unavailable => false,
    }
}

#[cfg(test)]
mod steam_tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn protocol_only_installation_is_detected_without_exposing_the_command() {
        let client = detect_steam(|root, key, value| {
            (root == HKEY_CLASSES_ROOT && key == r"steam\shell\open\command" && value.is_empty())
                .then(|| r#""D:\Portable\Steam.exe" "%1""#.into())
        });
        assert_eq!(to_value(client).unwrap(), json!({"method":"protocol"}));
    }

    #[test]
    fn prefer_verified_executable_and_keep_its_location_native() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Steam.exe");
        std::fs::write(&path, []).unwrap();
        let client = detect_steam(|root, _, value| {
            assert_ne!(root, HKEY_CLASSES_ROOT);
            (root == HKEY_CURRENT_USER && value == "SteamExe")
                .then(|| path.to_string_lossy().into_owned())
        });
        assert_eq!(to_value(client).unwrap(), json!({"method":"client"}));
    }

    #[test]
    fn missing_or_empty_handler_does_not_start_a_steam_wait() {
        for handler in [None, Some(""), Some("   ")] {
            let client = detect_steam(|root, _, _| {
                if root == HKEY_CLASSES_ROOT {
                    handler.map(str::to_owned)
                } else {
                    None
                }
            });
            assert_eq!(to_value(client).unwrap(), json!({"method":"unavailable"}));
        }
    }
}
