//! Explicit, append-only provisioning of the profiles used by Fluo 1.7.1.
//! Only a saved manual tool path can designate a configuration file. A dry run,
//! discovery, previewing a command and starting a game never write to it.
use super::{Config, PROFILE_LIMIT, Profile};
use crate::{Error, Result, Settings, backup};
use quick_xml::{Reader, events::Event};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocaleProgram {
    Emulator,
    Remulator,
}

#[derive(Clone, Copy, Deserialize)]
pub enum ProfileLanguage {
    #[serde(rename = "ja-JP")]
    Japanese,
    #[serde(rename = "ru-RU")]
    Russian,
}

#[derive(Serialize)]
pub struct ProfilePlan {
    pub config: PathBuf,
    pub backup: Option<PathBuf>,
    pub existing: bool,
    pub stamp: String,
}

struct Spec {
    root: &'static str,
    id: &'static str,
    culture: &'static str,
    entry: String,
}

impl LocaleProgram {
    fn spec(self, language: ProfileLanguage) -> Spec {
        use LocaleProgram::*;
        use ProfileLanguage::*;
        let id = match (self, language) {
            (Emulator, Japanese) => "996a7a79-56da-4413-b6bf-1b8aa52fb492",
            (Emulator, Russian) => "85252675-0fc9-4972-9a1a-d0982cb17d7e",
            (Remulator, Japanese) => "faea7520-4608-4256-b9e8-73d3f82f6d41",
            (Remulator, Russian) => "63ace5a7-0e1c-49f0-b91a-07f92c170b87",
        };
        let (culture, name, zone, cp, lcid, bias) = match language {
            Japanese => ("ja-JP", "японский", "Tokyo Standard Time", 932, 1041, 540),
            Russian => ("ru-RU", "русский", "Russian Standard Time", 1251, 1049, 180),
        };
        let (root, extra, fields) = match self {
            Emulator => (
                "LEConfig",
                " MainMenu=\"false\"",
                format!(
                    "<Parameter></Parameter><Location>{culture}</Location><Timezone>{zone}</Timezone><RunAsAdmin>false</RunAsAdmin><RedirectRegistry>true</RedirectRegistry><IsAdvancedRedirection>false</IsAdvancedRedirection><RunWithSuspend>false</RunWithSuspend>"
                ),
            ),
            Remulator => (
                "LRConfig",
                "",
                format!(
                    "<Location>{culture}</Location><CodePage>{cp}</CodePage><LCID>{lcid}</LCID><TimeZone>{zone}</TimeZone><Bias>{bias}</Bias><RunAsAdmin>false</RunAsAdmin><HookIME>false</HookIME><HookLCID>true</HookLCID>"
                ),
            ),
        };
        let entry =
            format!("<Profile Name=\"Fluo — {name}\" Guid=\"{id}\"{extra}>{fields}</Profile>");
        Spec {
            root,
            id,
            culture,
            entry,
        }
    }
}

const INVALID: Error =
    Error::Invalid("Проверьте XML эмулятора. Нужен один раздел Profiles в файле UTF-8.");
const STALE: Error = Error::Invalid("Настройки изменились. Проверьте профиль ещё раз.");

// Preserve the declaration, comments, unknown attributes and unrelated profiles
// byte for byte. Locate the real element rather than searching text for a tag.
fn append(xml: &str, spec: &Spec) -> Result<String> {
    let source = xml.trim_start_matches('\u{feff}');
    let offset = xml.len() - source.len();
    let mut reader = Reader::from_str(source);
    reader.config_mut().check_comments = true;
    let mut depth = 0usize;
    let mut root = false;
    let mut profiles = false;
    let mut insertion = None;
    let mut add_type = None;
    loop {
        let start = reader.buffer_position() as usize + offset;
        let event = reader.read_event().map_err(|_| INVALID)?;
        match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                let empty = matches!(event, Event::Empty(_));
                let name = tag.name();
                let section = depth == 1 && name.as_ref() == "Profiles";
                let mut has_type = false;
                for attr in tag.attributes() {
                    let attr = attr.map_err(|_| INVALID)?;
                    if section && attr.key.as_ref() == "Type" {
                        has_type = true;
                        if spec.root == "LRConfig" && !attr.value.eq_ignore_ascii_case("exe") {
                            return Err(INVALID);
                        }
                    }
                }
                if depth == 0 {
                    if root || name.as_ref() != spec.root {
                        return Err(INVALID);
                    }
                    root = true;
                }
                if section {
                    if profiles {
                        return Err(INVALID);
                    }
                    profiles = true;
                    if spec.root == "LRConfig" && !has_type {
                        add_type = Some(start + "<Profiles".len());
                    }
                    if empty {
                        let end = reader.buffer_position() as usize + offset;
                        insertion = Some((end - 2, end, format!(">{}</Profiles>", spec.entry)));
                    }
                }
                if !empty {
                    depth += 1;
                    if depth > 64 {
                        return Err(INVALID);
                    }
                }
            }
            Event::End(tag) => {
                depth = depth.checked_sub(1).ok_or(INVALID)?;
                if depth == 1 && tag.name().as_ref() == "Profiles" {
                    insertion = Some((start, start, spec.entry.clone()));
                }
            }
            Event::Decl(decl) if start == offset => {
                if let Some(enc) = decl.encoding()
                    && !enc.map_err(|_| INVALID)?.eq_ignore_ascii_case("utf-8")
                {
                    return Err(INVALID);
                }
            }
            Event::DocType(_) | Event::Decl(_) => return Err(INVALID),
            Event::Text(text) if depth == 0 && !text.trim().is_empty() => {
                return Err(INVALID);
            }
            Event::CData(_) | Event::GeneralRef(_) if depth == 0 => return Err(INVALID),
            Event::Eof => break,
            _ => {}
        }
    }
    let (begin, end, entry) = insertion.ok_or(INVALID)?;
    if depth != 0 {
        return Err(INVALID);
    }
    let mut result = xml.to_owned();
    result.replace_range(begin..end, &entry);
    if let Some(position) = add_type {
        result.insert_str(position, r#" Type="exe""#);
    }
    if result.len() > PROFILE_LIMIT as usize {
        return Err(INVALID);
    }
    Ok(result)
}

fn read_config(file: &Path) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(file) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if backup::is_link(&meta) || !meta.is_file() || meta.len() > PROFILE_LIMIT {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(PROFILE_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > PROFILE_LIMIT {
        return Err(INVALID);
    }
    Ok(Some(bytes))
}

struct Edit {
    plan: ProfilePlan,
    before: Option<Vec<u8>>,
    after: String,
}

impl Settings {
    fn locale_edit(&self, tool: LocaleProgram, language: ProfileLanguage) -> Result<Edit> {
        let tools = self.locale_tools();
        let executable = match tool {
            LocaleProgram::Emulator => tools.emulator_path(),
            LocaleProgram::Remulator => tools.remulator_path(),
        }
        .ok_or(Error::Invalid(
            "Укажите путь к установленному эмулятору вручную.",
        ))?;
        let spec = tool.spec(language);
        let config = executable.with_file_name(format!("{}.xml", spec.root));
        let before = read_config(&config)?;
        let mut hash = Sha256::new();
        hash.update(config.as_os_str().as_encoded_bytes());
        hash.update(spec.id.as_bytes());
        hash.update(before.as_deref().unwrap_or_default());
        let mut stamp = String::with_capacity(64);
        use std::fmt::Write as _;
        for byte in hash.finalize() {
            write!(&mut stamp, "{byte:02x}").expect("writing to a String");
        }
        let attrs = if spec.root == "LRConfig" {
            " Type=\"exe\""
        } else {
            ""
        };
        let root = spec.root;
        let empty = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<{root}><Profiles{attrs}/></{root}>\n"
        );
        let xml = std::str::from_utf8(before.as_deref().unwrap_or(empty.as_bytes()))
            .map_err(|_| INVALID)?;
        let after = append(xml, &spec)?;
        let parse =
            |s: &str| quick_xml::de::from_reader::<_, Config>(s.as_bytes()).map_err(|_| INVALID);
        let entries = parse(xml)?.profiles.entries;
        let id = uuid::Uuid::parse_str(spec.id).map_err(|_| INVALID)?;
        let matches = |p: &Profile| uuid::Uuid::parse_str(p.guid.trim()).ok() == Some(id);
        let existing = entries.iter().any(|p| p.suitable(spec.culture));
        if entries.iter().filter(|p| matches(p)).count() > 1
            || entries
                .iter()
                .any(|p| matches(p) && !p.suitable(spec.culture))
        {
            return Err(Error::Invalid(
                "Идентификатор Fluo занят другим профилем. Проверьте настройки эмулятора.",
            ));
        }
        let backup = if !existing && before.is_some() {
            Some(config.with_file_name(format!("{root}.xml.fluo-{}.bak", spec.culture)))
        } else {
            None
        };
        if !existing
            && !parse(&after)?
                .profiles
                .entries
                .iter()
                .any(|p| matches(p) && p.suitable(spec.culture))
        {
            return Err(INVALID);
        }
        Ok(Edit {
            plan: ProfilePlan {
                config,
                backup,
                existing,
                stamp,
            },
            before,
            after,
        })
    }

    pub fn plan_locale_profile(
        &self,
        tool: LocaleProgram,
        language: ProfileLanguage,
    ) -> Result<ProfilePlan> {
        Ok(self.locale_edit(tool, language)?.plan)
    }

    pub fn add_locale_profile(
        &self,
        tool: LocaleProgram,
        language: ProfileLanguage,
        stamp: &str,
    ) -> Result<()> {
        let Edit {
            plan,
            before,
            after,
        } = self.locale_edit(tool, language)?;
        if plan.existing || plan.stamp != stamp {
            return Err(STALE);
        }
        let parent = plan.config.parent().ok_or(INVALID)?;
        let stage = |bytes: &[u8]| -> Result<NamedTempFile> {
            let mut tmp = NamedTempFile::new_in(parent)?;
            tmp.write_all(bytes)?;
            tmp.as_file().sync_all()?;
            Ok(tmp)
        };
        let output = stage(after.as_bytes())?;
        if let (Some(backup), Some(data)) = (&plan.backup, &before) {
            stage(data)?
                .persist_noclobber(backup)
                .map_err(|e| e.error)?;
            if read_config(&plan.config)? != before {
                return Err(STALE);
            }
            output.persist(&plan.config).map_err(|e| e.error)?;
        } else {
            output
                .persist_noclobber(&plan.config)
                .map_err(|e| e.error)?;
        }
        Ok(())
    }
}
