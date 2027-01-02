//! The stable client's notification settings travel in backups. Permission
//! to contact GitHub in the background belongs to this Preview profile only.
use super::numeric_version;
use crate::{Error, Result, Settings, backup::linked, settings::replace};
use serde::Serialize;
use serde_json::json;
use std::{fs, path::Path};
use time::{Duration, OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

const LOCAL: &str = "release-local.txt";

#[derive(Debug, Serialize)]
pub struct ReleasePreferences {
    pub enabled: bool,
    pub last_check: Option<String>,
    pub skipped: Option<String>,
}

impl ReleasePreferences {
    pub fn due(&self, now: OffsetDateTime) -> bool {
        self.enabled
            && self
                .last_check
                .as_deref()
                .and_then(|date| OffsetDateTime::parse(date, &Rfc3339).ok())
                .is_none_or(|last| now < last || now - last >= Duration::hours(20))
    }
}

impl Settings {
    pub fn release_preferences(&self, root: &Path) -> ReleasePreferences {
        let marker = root.join(LOCAL);
        let enabled = self.0["CheckUpdatesOnStartup"] == true
            && !linked(&marker).unwrap_or(true)
            && fs::metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 1)
            && fs::read(&marker).is_ok_and(|b| b == b"1");
        ReleasePreferences {
            enabled,
            last_check: self.0["LastUpdateCheckUtc"]
                .as_str()
                .filter(|date| OffsetDateTime::parse(date, &Rfc3339).is_ok())
                .map(str::to_owned),
            skipped: self.0["SkippedUpdateVersion"]
                .as_str()
                .filter(|v| numeric_version(v).is_some())
                .map(str::to_owned),
        }
    }

    pub fn set_release_checks(&mut self, root: &Path, enabled: bool) -> Result<()> {
        self.0["CheckUpdatesOnStartup"] = json!(enabled);
        self.save(root)?;
        replace(root, LOCAL, if enabled { b"1" } else { b"0" })
    }

    pub fn mark_release_check(&mut self, root: &Path, now: OffsetDateTime) -> Result<()> {
        let utc = now
            .to_offset(UtcOffset::UTC)
            .format(&Rfc3339)
            .map_err(|_| Error::Invalid("Invalid check time"))?;
        self.0["LastUpdateCheckUtc"] = json!(utc);
        self.save(root)
    }

    pub fn skip_release(&mut self, root: &Path, version: Option<&str>) -> Result<()> {
        if version.is_some_and(|v| numeric_version(v).is_none()) {
            return Err(Error::Invalid("Invalid release version"));
        }
        self.0["SkippedUpdateVersion"] = json!(version);
        self.save(root)
    }
}
