mod transaction;

pub(crate) use transaction::{TOKEN_LIMIT, TokenUpdate, read_vndb_token};

use crate::{Appearance, Error, Result, Settings};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const THEMES: [&str; 12] = [
    "Light", "Breeze", "Sepia", "Lilac", "Sage", "Peony", "Midnight", "Dark", "Amoled", "Iris",
    "Forest", "Lagoon",
];

/// Resolve a portable media reference without permitting a drive, stream or parent path.
pub fn storage_path(root: &Path, file: &str) -> Result<PathBuf> {
    let Some(relative) = file.strip_prefix('@') else {
        return Ok(file.into());
    };
    let mut path = root.to_owned();
    for piece in relative.split(['\\', '/']) {
        if piece.is_empty() || piece.ends_with(['.', ' ']) || piece.contains([':', '\0']) {
            return Err(Error::Invalid("Invalid portable media path"));
        }
        path.push(piece);
    }
    Ok(path)
}

pub(crate) fn replace(root: &Path, file: &str, data: &[u8]) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(root)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(root.join(file)).map_err(|e| e.error)?;
    Ok(())
}

// The launcher owns the profile lock across processes. Several workers can still
// edit preferences in the same process, including while a network call is pending.
static SETTINGS_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) struct Origin {
    root: PathBuf,
    document: Value,
}

impl Default for Settings {
    fn default() -> Self {
        Self::from_document(Path::new(""), json!({"SchemaVersion":2}))
    }
}

impl Settings {
    fn from_document(root: &Path, document: Value) -> Self {
        Self(
            document.clone(),
            Origin {
                root: root.into(),
                document,
            },
        )
    }

    fn read_document(root: &Path) -> Result<(Value, Option<Vec<u8>>)> {
        transaction::recover(root)?;
        let path = root.join("settings.json");
        let backup = root.join("settings.json.bak");
        let primary = if path.try_exists()? {
            Some(fs::read(path)?)
        } else {
            None
        };
        let fallback = if primary.is_none() && backup.try_exists()? {
            Some(fs::read(backup)?)
        } else {
            None
        };
        let mut doc: Value = if let Some(bytes) = primary.as_deref().or(fallback.as_deref()) {
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?
        } else {
            json!({"SchemaVersion":2})
        };
        let obj = doc
            .as_object_mut()
            .ok_or(Error::Invalid("Expected a settings object"))?;
        match obj.get("SchemaVersion").map(Value::as_u64) {
            Some(Some(0 | 1)) => {
                obj.insert("CountOnlyWhenForeground".into(), json!(true));
                if obj
                    .get("IdleTimeoutMinutes")
                    .and_then(Value::as_i64)
                    .unwrap_or_default()
                    <= 0
                {
                    obj.insert("IdleTimeoutMinutes".into(), json!(3));
                }
                obj.insert("SchemaVersion".into(), json!(2));
            }
            None | Some(Some(2)) => {}
            _ => return Err(Error::Invalid("Unsupported settings version")),
        }
        Ok((doc, primary))
    }

    pub fn load(root: &Path) -> Result<Self> {
        let _guard = SETTINGS_IO
            .lock()
            .map_err(|_| Error::Invalid("Ошибка доступа к настройкам"))?;
        Ok(Self::from_document(root, Self::read_document(root)?.0))
    }
    pub fn appearance(&self) -> Appearance {
        Appearance {
            font: match self.0["AppFont"].as_str() {
                Some(name) if name.eq_ignore_ascii_case("GoogleSans") => "GoogleSans",
                _ => "System",
            },
            theme: match self.0["Theme"].as_str() {
                Some("DiscordLight") => "Light",
                Some("DiscordOnyx") => "Amoled",
                Some("Sakura") => "Iris",
                Some(theme) if THEMES.contains(&theme) => theme,
                _ => "Dark",
            }
            .into(),
            language: match self.0["Language"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "en" => "en",
                "uk" => "uk",
                "ja" => "ja",
                _ => "ru",
            }
            .into(),
            animations: self.0["AnimationsEnabled"].as_bool(),
        }
    }
    pub fn set_font(&mut self, font: &str) -> Result<()> {
        if !matches!(font, "System" | "GoogleSans") {
            return Err(Error::Invalid("Unsupported interface font"));
        }
        self.0["AppFont"] = json!(font);
        Ok(())
    }

    pub fn set_language(&mut self, language: &str) -> Result<()> {
        if !matches!(language, "ru" | "en" | "uk" | "ja") {
            return Err(Error::Invalid("Unsupported interface language"));
        }
        self.0["Language"] = json!(language);
        Ok(())
    }

    /// A maximized window keeps its last non-maximized dimensions.
    pub fn save_main_window(&mut self, root: &Path, normal: Option<(f64, f64)>) -> Result<()> {
        if let Some((width, height)) = normal {
            if ![width, height].iter().all(|n| n.is_finite() && *n > 0.0) {
                return Err(Error::Invalid("Invalid window dimensions"));
            }
            self.0["WindowWidth"] = json!(width);
            self.0["WindowHeight"] = json!(height);
        }
        self.0["WindowMaximized"] = json!(normal.is_none());
        if self.0 == self.1.document {
            return Ok(());
        }
        self.save(root)
    }

    pub fn set_appearance(&mut self, theme: &str, animations: Option<bool>) -> Result<()> {
        if !THEMES.contains(&theme) {
            return Err(Error::Invalid("Unknown theme"));
        }
        self.0["Theme"] = json!(theme);
        self.0["AnimationsEnabled"] = json!(animations);
        Ok(())
    }
    fn merge(&self, root: &Path, mut current: Value) -> Result<Value> {
        if self.1.root != root || current == self.1.document {
            return Ok(self.0.clone());
        }
        let original = self
            .1
            .document
            .as_object()
            .ok_or(Error::Invalid("Invalid settings"))?;
        let edited = self
            .0
            .as_object()
            .ok_or(Error::Invalid("Invalid settings"))?;
        let latest = current
            .as_object_mut()
            .ok_or(Error::Invalid("Invalid settings"))?;
        for key in original
            .keys()
            .chain(edited.keys().filter(|k| !original.contains_key(*k)))
        {
            let before = original.get(key);
            let after = edited.get(key);
            if before == after || latest.get(key) == after {
                continue;
            }
            if latest.get(key) != before {
                return Err(Error::Invalid(
                    "Параметр уже изменён. Откройте настройки заново.",
                ));
            }
            if let Some(value) = after {
                latest.insert(key.clone(), value.clone());
            } else {
                latest.remove(key);
            }
        }
        Ok(current)
    }

    pub fn save(&mut self, root: &Path) -> Result<()> {
        self.persist(root, None)
    }

    pub(crate) fn commit_with(&mut self, root: &Path, tx: rusqlite::Transaction<'_>) -> Result<()> {
        self.persist(root, Some((tx, TokenUpdate::Keep)))
    }

    pub(crate) fn commit_account(
        &mut self,
        root: &Path,
        tx: rusqlite::Transaction<'_>,
        token: TokenUpdate<'_>,
    ) -> Result<()> {
        self.persist(root, Some((tx, token)))
    }

    fn persist(
        &mut self,
        root: &Path,
        tx: Option<(rusqlite::Transaction<'_>, TokenUpdate<'_>)>,
    ) -> Result<()> {
        let _guard = SETTINGS_IO
            .lock()
            .map_err(|_| Error::Invalid("Ошибка доступа к настройкам"))?;
        let (current, previous) = Self::read_document(root)?;
        let document = self.merge(root, current)?;
        let next = serde_json::to_vec_pretty(&document)?;
        if let Some((tx, token)) = tx {
            transaction::write(root, tx, previous.as_deref(), &next, token)?;
        } else {
            if let Some(bytes) = previous {
                replace(root, "settings.json.bak", &bytes)?;
            }
            replace(root, "settings.json", &next)?;
        }
        *self = Self::from_document(root, document);
        Ok(())
    }
}
const SCAN_APPROVAL: &str = "scan-local.json";
impl Settings {
    pub fn set_scan_schedule(&mut self, startup: bool, minutes: u16) {
        self.0["ScanOnStartup"] = json!(startup);
        self.0["AutoScanIntervalMinutes"] = json!(minutes.min(1440));
    }
    fn schedule_stamp(&self) -> Value {
        json!({"paths":self.scan_options(),"startup":self.0["ScanOnStartup"],"minutes":self.0["AutoScanIntervalMinutes"]})
    }
    /// Deliberately separate from settings.json: restoring an archive must not
    /// start walking directories on a different PC without local confirmation.
    pub fn approve_schedule(&self, root: &Path) -> Result<()> {
        replace(
            root,
            SCAN_APPROVAL,
            &serde_json::to_vec(&self.schedule_stamp())?,
        )
    }
    pub fn active_schedule(&self, root: &Path) -> (bool, u16) {
        if self.scan_options().roots.is_empty() {
            return (false, 0);
        }
        let approved = fs::read(root.join(SCAN_APPROVAL))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        if approved.as_ref() != Some(&self.schedule_stamp()) {
            return (false, 0);
        }
        (
            self.0["ScanOnStartup"].as_bool().unwrap_or(false),
            self.0["AutoScanIntervalMinutes"]
                .as_u64()
                .unwrap_or(0)
                .min(1440) as u16,
        )
    }
}
