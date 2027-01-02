//! Resolve installed locale tools on blocking workers. Do not write discovered
//! paths to settings or expose the system's registry values to the WebView.
mod luna;
use fluo_core::{
    launch::{LaunchOptions, tool_path},
    locale::LocaleTools,
};
use serde::Serialize;
use std::{
    cell::LazyCell,
    path::{Path, PathBuf},
};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const LE: &str = r"Software\Classes\CLSID\{C52B9871-E5E9-41FD-B84D-C5ACADBEC7AE}\InprocServer32";
const LR: &str = r"Software\Classes\CLSID\{D5D46CFE-9467-3646-BAD1-3534DAA31492}\InprocServer32";

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Manual,
    System,
    Luna,
    Missing,
    Invalid,
}

#[derive(Serialize)]
pub(crate) struct ToolStatus {
    emulator: Source,
    remulator: Source,
    ntleas: Source,
}

struct Discovery {
    tools: LocaleTools,
    emulator: Source,
    remulator: Source,
    ntleas: Source,
}

impl Discovery {
    fn status(&self) -> ToolStatus {
        let checked = |source, found| match (source, found) {
            (Source::Manual, false) => Source::Invalid,
            (_, false) => Source::Missing,
            (source, true) => source,
        };
        ToolStatus {
            emulator: checked(self.emulator, self.tools.emulator_path().is_some()),
            remulator: checked(self.remulator, self.tools.remulator_path().is_some()),
            ntleas: checked(
                self.ntleas,
                self.tools
                    .ntleas_path(false)
                    .or_else(|| self.tools.ntleas_path(true))
                    .is_some(),
            ),
        }
    }
}

fn registered_tool(code_base: &str, name: &str) -> Option<PathBuf> {
    let value = code_base.trim();
    let dll = if Path::new(value).is_absolute() {
        PathBuf::from(value)
    } else {
        let url = url::Url::parse(value).ok()?;
        if url.scheme() != "file"
            || url.host().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        url.to_file_path().ok()?
    };
    if !dll.extension()?.eq_ignore_ascii_case("dll") {
        return None;
    }
    tool_path(&dll.with_file_name(name)).ok()
}

fn discover(
    mut tools: LocaleTools,
    method: i64,
    admin: bool,
    read: impl Fn(HKEY, &str, &str) -> Option<String>,
    luna: impl FnOnce() -> Option<PathBuf>,
) -> Discovery {
    let portable = LazyCell::new(luna);
    let resolve = |field: &mut String, selected, registration, relative: &str| {
        if !field.trim().is_empty() {
            return Source::Manual;
        }
        // Never request elevation for an executable picked through discovery.
        if admin || (method != 1 && method != selected) {
            return Source::Missing;
        }
        if let Some((key, name)) = registration {
            for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                if let Some(path) =
                    read(hive, key, "CodeBase").and_then(|value| registered_tool(&value, name))
                {
                    *field = path.display().to_string();
                    return Source::System;
                }
            }
        }
        if let Some(base) = portable.as_ref() {
            *field = base.join(relative).display().to_string();
            return Source::Luna;
        }
        Source::Missing
    };
    Discovery {
        emulator: resolve(
            &mut tools.emulator,
            2,
            Some((LE, "LEProc.exe")),
            "Locale.Emulator",
        ),
        remulator: resolve(
            &mut tools.remulator,
            3,
            Some((LR, "LRProc.exe")),
            "Locale_Remulator",
        ),
        ntleas: resolve(&mut tools.ntleas, 4, None, "ntleas046_x64"),
        tools,
    }
}

pub(crate) fn for_game(tools: LocaleTools, options: &LaunchOptions) -> LocaleTools {
    discover(
        tools,
        options.locale_method,
        options.admin,
        super::registry::registry_string,
        luna::directory,
    )
    .tools
}

pub(crate) fn status(tools: LocaleTools) -> ToolStatus {
    discover(
        tools,
        1,
        false,
        super::registry::registry_string,
        luna::directory,
    )
    .status()
}

#[cfg(test)]
mod tests;
