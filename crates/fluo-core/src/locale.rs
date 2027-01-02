//! Launch through installed locale tools using their existing profiles.
//! Reading a launch configuration never edits a third-party XML file.
mod provision;
use crate::{
    Error, Library, Result, Settings, backup,
    launch::{CommandLine, LaunchOptions, check_args, tool_path},
    scanner,
};
pub use provision::{LocaleProgram, ProfileLanguage, ProfilePlan};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

#[derive(Default, Serialize)]
pub struct LocaleTools {
    pub emulator: String,
    pub remulator: String,
    pub ntleas: String,
    pub ja_args: String,
    pub ru_args: String,
}

impl LocaleTools {
    pub fn emulator_path(&self) -> Option<PathBuf> {
        find(&self.emulator, "LEProc.exe", None)
    }

    pub fn remulator_path(&self) -> Option<PathBuf> {
        find(&self.remulator, "LRProc.exe", None)
    }

    pub fn ntleas_path(&self, wide: bool) -> Option<PathBuf> {
        find(
            &self.ntleas,
            "ntleas.exe",
            Some(if wide { "x64" } else { "x86" }),
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocaleChange {
    Emulator(String),
    Remulator(String),
    Ntleas(String),
    JaArgs(String),
    RuArgs(String),
}

impl Settings {
    pub fn locale_tools(&self) -> LocaleTools {
        let text = |key: &str| self.0[key].as_str().unwrap_or_default().to_owned();
        LocaleTools {
            emulator: text("LocaleEmulatorPath"),
            remulator: text("LocaleRemulatorPath"),
            ntleas: text("NtleasPath"),
            ja_args: text("NtleasArgs"),
            ru_args: text("NtleasArgsRu"),
        }
    }

    pub fn change_locale(&mut self, change: LocaleChange) -> Result<()> {
        use LocaleChange::*;
        let (key, value) = match change {
            Emulator(s) => ("LocaleEmulatorPath", s),
            Remulator(s) => ("LocaleRemulatorPath", s),
            Ntleas(s) => ("NtleasPath", s),
            JaArgs(s) => ("NtleasArgs", s),
            RuArgs(s) => ("NtleasArgsRu", s),
        };
        check_args(&value)?;
        let value = value.trim();
        self.0[key] = if value.is_empty() {
            serde_json::Value::Null
        } else {
            value.into()
        };
        Ok(())
    }
}

fn architecture(file: &Path) -> std::io::Result<Option<&'static str>> {
    let mut image = fs::File::open(file)?;
    let mut header = [0u8; 64];
    image.read_exact(&mut header)?;
    if &header[..2] != b"MZ" {
        return Ok(None);
    }
    let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
    image.seek(SeekFrom::Start(u64::from(offset)))?;
    let mut pe = [0u8; 6];
    image.read_exact(&mut pe)?;
    if &pe[..4] != b"PE\0\0" {
        return Ok(None);
    }
    Ok(match u16::from_le_bytes([pe[4], pe[5]]) {
        0x014c => Some("x86"),
        0x8664 => Some("x64"),
        0xaa64 => Some("ARM64"),
        _ => None,
    })
}

#[derive(Deserialize)]
struct Config {
    #[serde(rename = "Profiles")]
    profiles: Profiles,
}
#[derive(Deserialize)]
struct Profiles {
    #[serde(rename = "Profile", default)]
    entries: Vec<Profile>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct Profile {
    #[serde(rename = "@Guid")]
    guid: String,
    location: String,
    parameter: String,
    run_as_admin: String,
}

impl Profile {
    fn suitable(&self, culture: &str) -> bool {
        self.location.trim().eq_ignore_ascii_case(culture)
            && self.parameter.trim().is_empty()
            && (self.run_as_admin.trim().is_empty()
                || self.run_as_admin.trim().eq_ignore_ascii_case("false"))
            && uuid::Uuid::parse_str(self.guid.trim()).is_ok()
    }
}

const PROFILE_LIMIT: u64 = 4 * 1024 * 1024;
fn profile(file: &Path, culture: &str) -> Option<uuid::Uuid> {
    if backup::linked(file).ok()? {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(file)
        .ok()?
        .take(PROFILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > PROFILE_LIMIT {
        return None;
    }
    let config: Config = quick_xml::de::from_reader(bytes.as_slice()).ok()?;
    config
        .profiles
        .entries
        .into_iter()
        .filter(|p| p.suitable(culture))
        .find_map(|p| uuid::Uuid::parse_str(p.guid.trim()).ok())
}

fn find(path: &str, name: &str, sub: Option<&str>) -> Option<PathBuf> {
    let configured = Path::new(path.trim().trim_matches('"'));
    if !scanner::local(configured) {
        return None;
    }
    if configured
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
    {
        return tool_path(configured).ok();
    }
    sub.and_then(|folder| tool_path(&configured.join(folder).join(name)).ok())
        .or_else(|| tool_path(&configured.join(name)).ok())
}

/// Only descriptive information crosses the IPC boundary. The actual launch
/// resolves the executable, architecture and installed profiles again.
#[derive(Debug, Serialize)]
pub struct LocalePreview {
    pub architecture: Option<&'static str>,
    pub tool: Option<&'static str>,
    pub warning: Option<&'static str>,
}

impl Library {
    pub fn preview_locale(
        &self,
        game: i64,
        draft: &LaunchOptions,
        tools: &LocaleTools,
    ) -> Result<LocalePreview> {
        let mut options = self.launch_options(game)?;
        if draft.folder != options.folder {
            return Err(Error::Invalid(
                "Игра запущена или её папка изменилась. Откройте настройки заново.",
            ));
        }
        if !(1..=4).contains(&draft.locale_method)
            || !matches!(draft.locale.as_str(), "ru-RU" | "ja-JP")
        {
            return Err(Error::Invalid(
                "Проверьте выбранную локаль и метод эмуляции",
            ));
        }
        // Never inspect a custom working directory or a wrapper from a draft.
        options.exe.clone_from(&draft.exe);
        options.args.clone_from(&draft.args);
        options.locale.clone_from(&draft.locale);
        options.locale_method = draft.locale_method;
        options.working_dir.clear();
        let mut command = options.resolve().map_err(|error| match error {
            Error::Io(_) => Error::Invalid("Проверьте путь к исполняемому файлу игры."),
            other => other,
        })?;
        let architecture = architecture(&command.game).ok().flatten();
        let (tool, warning) = match options.apply_locale(tools, &mut command, architecture) {
            Ok(name) => (Some(name), None),
            Err(Error::Invalid(reason)) => (None, Some(reason)),
            Err(other) => return Err(other),
        };
        Ok(LocalePreview {
            architecture,
            tool,
            warning,
        })
    }
}

impl LaunchOptions {
    pub fn resolve_with_locale(&self, tools: &LocaleTools) -> Result<CommandLine> {
        let mut cmd = self.resolve()?;
        if self.locale_method == 0 {
            return Ok(cmd);
        }
        let arch = architecture(&cmd.game).ok().flatten();
        self.apply_locale(tools, &mut cmd, arch)?;
        Ok(cmd)
    }

    fn apply_locale(
        &self,
        tools: &LocaleTools,
        cmd: &mut CommandLine,
        arch: Option<&str>,
    ) -> Result<&'static str> {
        let wide = matches!(arch, Some("x64" | "ARM64"));
        if wide && self.locale_method == 2 {
            return Err(Error::Invalid(
                "Для 64-битной игры выберите Locale Remulator или Ntleas.",
            ));
        }
        let ru = self.locale.eq_ignore_ascii_case("ru-RU");
        let culture = if ru { "ru-RU" } else { "ja-JP" };
        let program = format!("\"{}\"", cmd.game.display());
        let target = format!("{program} {}", self.args.trim())
            .trim_end()
            .to_owned();
        let candidates = match self.locale_method {
            1 if wide => &[3, 4][..],
            1 => &[2, 3, 4][..],
            2 => &[2][..],
            3 => &[3][..],
            4 => &[4][..],
            _ => return Err(Error::Invalid("Неизвестный метод эмуляции локали")),
        };
        let mut missing_profile = false;
        for method in candidates {
            let (tool, args, label) = if *method == 4 {
                let Some(tool) = tools.ntleas_path(wide) else {
                    continue;
                };
                let params = if ru {
                    tools.ru_args.trim()
                } else {
                    tools.ja_args.trim()
                };
                let params = match (ru, params) {
                    (true, "") => r#""C1251" "L1049""#,
                    (false, "") => r#""C932" "L1041" "FMS PGothic" "P4""#,
                    (_, s) => s,
                };
                (tool, format!("{program} {params}"), "Ntleas")
            } else {
                let le = *method == 2;
                let (path, xml) = if le {
                    (tools.emulator_path(), "LEConfig.xml")
                } else {
                    (tools.remulator_path(), "LRConfig.xml")
                };
                let Some(tool) = path else {
                    continue;
                };
                let config = tool.with_file_name(xml);
                let Some(id) = profile(&config, culture) else {
                    missing_profile = true;
                    continue;
                };
                let prefix = if le { "-runas " } else { "" };
                (
                    tool,
                    format!("{prefix}{id} {target}"),
                    if le {
                        "Locale Emulator"
                    } else {
                        "Locale Remulator"
                    },
                )
            };
            check_args(&args)?;
            cmd.tool = tool;
            cmd.args = args;
            return Ok(label);
        }
        Err(Error::Invalid(if missing_profile {
            "В выбранной программе нет подходящего профиля локали без дополнительных аргументов и прав администратора."
        } else {
            "Укажите путь к программе эмуляции локали в разделе «Настройки → Запуск игр»."
        }))
    }
}
