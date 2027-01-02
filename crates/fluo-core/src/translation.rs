//! Translation protocol and cache compatible with Fluo.Core 1.7.1.
//! The caller owns transport and cancellation. The cache stores only the
//! translation and the exact key expected by TranslationService.GetCached.
use crate::{Error, Library, Result, Settings, settings::replace};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Google,
    MyMemory,
    Lingva,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::MyMemory => "mymemory",
            Self::Lingva => "lingva",
        }
    }
}

pub const TARGETS: [&str; 15] = [
    "ru", "uk", "be", "en", "de", "fr", "es", "it", "pl", "pt", "ja", "zh-CN", "ko", "kk", "lv",
];

const APPROVAL: &str = "translation-local.json";

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct TranslationPrefs {
    pub enabled: bool,
    pub service: Provider,
    pub target: String,
    pub auto: bool,
    pub instance: String,
}

impl Settings {
    pub fn translation_prefs(&self) -> TranslationPrefs {
        let doc = &self.0;
        TranslationPrefs {
            enabled: doc["TranslateEnabled"].as_bool().unwrap_or(false),
            service: match doc["TranslateService"].as_str() {
                Some("lingva") => Provider::Lingva,
                Some("mymemory") => Provider::MyMemory,
                _ => Provider::Google,
            },
            target: doc["TranslateTarget"]
                .as_str()
                .filter(|s| TARGETS.contains(s))
                .unwrap_or("ru")
                .into(),
            auto: doc["TranslateAuto"].as_bool().unwrap_or(false),
            instance: doc["LingvaInstance"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("https://lingva.ml")
                .into(),
        }
    }

    /// Only settings confirmed on this machine may send a description.
    /// A settings file imported with a backup is insufficient by itself.
    pub fn local_translation(&self, root: &Path) -> Option<TranslationPrefs> {
        let p = self.translation_prefs();
        let path = root.join(APPROVAL);
        if !p.enabled || crate::backup::linked(&path).ok()? || path.metadata().ok()?.len() > 32768 {
            return None;
        }
        let confirmed: TranslationPrefs = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        (confirmed == p).then_some(p)
    }

    pub fn save_translation(&mut self, root: &Path, p: &TranslationPrefs) -> Result<()> {
        if !TARGETS.contains(&p.target.as_str())
            || p.instance.len() > 2048
            || p.instance.contains(['\r', '\n', '\0'])
        {
            return Err(Error::Invalid("Проверьте язык и адрес сервиса перевода"));
        }
        let doc = &mut self.0;
        doc["TranslateEnabled"] = json!(p.enabled);
        doc["TranslateService"] = json!(p.service);
        doc["TranslateTarget"] = json!(p.target);
        doc["TranslateAuto"] = json!(p.auto);
        doc["LingvaInstance"] = json!(p.instance.trim());
        replace(root, APPROVAL, b"null")?;
        self.save(root)?;
        if p.enabled {
            replace(
                root,
                APPROVAL,
                &serde_json::to_vec(&self.translation_prefs())?,
            )?;
        }
        Ok(())
    }
}

fn key(service: Provider, lang: &str, source: &str) -> Result<String> {
    if !TARGETS.contains(&lang) {
        return Err(Error::Invalid("Недоступный язык перевода"));
    }
    let digest = Sha256::digest(source.as_bytes());
    let mut id = format!("{}|{}|", service.name(), lang);
    id.reserve(64);
    for byte in digest {
        write!(&mut id, "{byte:02X}").expect("writing to a String cannot fail");
    }
    Ok(id)
}

impl Library {
    pub fn translation_count(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT COUNT(*) FROM translations", [], |row| row.get(0))?)
    }

    pub fn clear_translations(&mut self) -> Result<()> {
        self.0.execute("DELETE FROM translations", [])?;
        Ok(())
    }

    /// Only the description of the currently linked VN can leave this process.
    pub fn description_for(&self, game: i64, id: &str) -> Result<String> {
        crate::vndb::check_id(id)?;
        let linked: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2)",
            params![game, id],
            |row| row.get(0),
        )?;
        if !linked {
            return Err(Error::Invalid("Привязка игры изменилась"));
        }
        let doc = self
            .cached_vn(id)?
            .ok_or(Error::Invalid("Данные VNDB не загружены"))?;
        doc["Description"]
            .as_str()
            .map(crate::vndb::plain_text)
            .filter(|s| !s.is_empty() && s.len() <= 65536)
            .ok_or(Error::Invalid("Описание пустое или слишком длинное"))
    }

    pub fn translation(
        &self,
        service: Provider,
        lang: &str,
        source: &str,
    ) -> Result<Option<String>> {
        let id = key(service, lang, source)?;
        Ok(self
            .0
            .query_row("SELECT text FROM translations WHERE key=?1", [id], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn cache_translation(
        &mut self,
        service: Provider,
        lang: &str,
        source: &str,
        translated: &str,
    ) -> Result<()> {
        if translated.trim().is_empty() || source.trim().is_empty() {
            return Err(Error::Invalid("Пустой перевод"));
        }
        let id = key(service, lang, source)?;
        self.0.execute(
            "INSERT OR REPLACE INTO translations(key,service,lang,text,created_utc)
            VALUES(?1,?2,?3,?4,strftime('%Y-%m-%dT%H:%M:%f0000Z','now'))",
            params![id, service.name(), lang, translated],
        )?;
        Ok(())
    }
}

/// Prefer whitespace boundaries. CJK text and long unbroken words must fit
/// even if they contain no spaces. Slices always end at a scalar boundary.
pub fn segments(provider: Provider, mut input: &str) -> Vec<&str> {
    let max = match provider {
        Provider::Google => 4000,
        Provider::Lingva => 1200,
        Provider::MyMemory => 450,
    };
    let mut result = Vec::new();
    while !input.is_empty() {
        let mut size = 0;
        let mut end = input.len();
        let mut boundary = None;
        for (index, ch) in input.char_indices() {
            size += if provider == Provider::MyMemory {
                ch.len_utf8()
            } else {
                ch.len_utf16()
            };
            if size > max {
                end = boundary.unwrap_or(index);
                break;
            }
            if ch.is_whitespace() {
                boundary = Some(index + ch.len_utf8());
            }
        }
        result.push(&input[..end]);
        input = &input[end..];
    }
    result
}

const UNEXPECTED: &str = "Сервис перевода вернул неожиданный ответ";
pub fn parse(provider: Provider, doc: &Value) -> Result<String> {
    let result = match provider {
        Provider::Google => {
            let mut out = String::new();
            for item in doc[0].as_array().ok_or(Error::Invalid(UNEXPECTED))? {
                if let Some(segment) = item[0].as_str() {
                    out.push_str(segment);
                }
            }
            out
        }
        Provider::Lingva => doc["translation"]
            .as_str()
            .ok_or(Error::Invalid(UNEXPECTED))?
            .to_owned(),
        Provider::MyMemory => {
            let status = &doc["responseStatus"];
            if !status.is_null() && status != 200 && status != "200" {
                return Err(Error::Invalid(
                    "MyMemory отклонил запрос. Проверьте лимит перевода.",
                ));
            }
            let raw = doc["responseData"]["translatedText"]
                .as_str()
                .ok_or(Error::Invalid(UNEXPECTED))?;
            quick_xml::escape::unescape(raw)
                .map(|s| s.into_owned())
                .unwrap_or_else(|_| raw.to_owned())
        }
    };
    if result.trim().is_empty() {
        return Err(Error::Invalid("Сервис вернул пустой перевод"));
    }
    Ok(result)
}

pub fn translate(
    provider: Provider,
    source: &str,
    mut send: impl FnMut(&str) -> Result<Value>,
    cancelled: impl Fn() -> bool,
) -> Result<String> {
    let mut translated = String::new();
    let normalized = source.replace("\r\n", "\n");
    let lines = if provider == Provider::MyMemory {
        normalized.split_inclusive('\n').collect::<Vec<_>>()
    } else {
        vec![normalized.as_str()]
    };
    for line in lines {
        for piece in segments(provider, line) {
            if cancelled() {
                return Err(Error::Invalid("Перевод отменён"));
            }
            let text = piece.trim();
            if text.is_empty() {
                translated.push_str(piece);
                continue;
            }
            translated.push_str(&piece[..piece.len() - piece.trim_start().len()]);
            let reply = send(text)?;
            if cancelled() {
                return Err(Error::Invalid("Перевод отменён"));
            }
            translated.push_str(&parse(provider, &reply)?);
            translated.push_str(&piece[piece.trim_end().len()..]);
        }
    }
    Ok(translated)
}
