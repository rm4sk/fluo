//! Only locally approved schedules may create files. Retention uses the history of
//! this profile, never a directory glob that could include another user's backups.
use super::{create, linked, transfer};
use crate::{Error, Result, Settings, locations::Layout, settings::replace};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

const LOCAL: &str = "backup-local.json";
const FOLDER: &str = "Выберите доступную локальную папку вне библиотеки Fluo";

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy, Debug)]
pub struct Plan {
    pub enabled: bool,
    pub days: u16,
    pub keep: u16,
    pub screenshots: bool,
}
impl Plan {
    fn read(settings: &Settings) -> Self {
        let s = &settings.0;
        Self {
            enabled: s["AutoBackupEnabled"] == true,
            days: s["AutoBackupIntervalDays"]
                .as_u64()
                .unwrap_or(7)
                .clamp(1, 365) as u16,
            keep: s["AutoBackupKeep"].as_u64().unwrap_or(5).clamp(1, 100) as u16,
            screenshots: s["BackupIncludeScreenshots"] != false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Archive {
    name: String,
    size: u64,
    digest: String,
}
impl Archive {
    fn unchanged(&self, folder: &Path) -> Result<bool> {
        let Some(stamp) = self
            .name
            .strip_prefix("Fluo-auto-")
            .and_then(|n| n.strip_suffix(".fluobackup"))
        else {
            return Ok(false);
        };
        if stamp.is_empty() || !stamp.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
            return Ok(false);
        }
        let path = folder.join(&self.name);
        if !path.try_exists()?
            || linked(&path)?
            || !path.is_file()
            || path.metadata()?.len() != self.size
        {
            return Ok(false);
        }
        let (_, hash) = transfer(fs::File::open(path)?, io::sink(), self.size)?;
        Ok(hash == self.digest)
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Local {
    approved: Option<Plan>,
    folder: Option<PathBuf>,
    archives: Vec<Archive>,
}
impl Local {
    fn load(root: &Path) -> Result<Self> {
        let file = root.join(LOCAL);
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        if linked(&file)? || file.metadata()?.len() > 1024 * 1024 {
            return Err(Error::Invalid(
                "Проверьте локальные настройки резервных копий",
            ));
        }
        Ok(serde_json::from_slice(&fs::read(file)?)?)
    }
    fn save(&self, root: &Path) -> Result<()> {
        replace(root, LOCAL, &serde_json::to_vec(self)?)
    }
    fn status(&self, s: &Settings, root: &Path, layout: &Layout) -> State {
        let mut plan = Plan::read(s);
        let same = s.0["AutoBackupFolder"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(Path::new)
            == self.folder.as_deref();
        let needs_confirmation = plan.enabled && (!same || self.approved != Some(plan));
        plan.enabled &= !needs_confirmation;
        State {
            plan,
            needs_confirmation,
            custom: self.folder.is_some(),
            folder: self.folder.clone().unwrap_or_else(|| layout.backups(root)),
            last: s.0["LastAutoBackupUtc"]
                .as_str()
                .and_then(|v| OffsetDateTime::parse(v, &Rfc3339).ok())
                .and_then(|date| date.format(&Rfc3339).ok()),
        }
    }
}
#[derive(Serialize)]
pub struct State {
    pub plan: Plan,
    pub needs_confirmation: bool,
    pub folder: PathBuf,
    pub custom: bool,
    pub last: Option<String>,
}
impl State {
    pub fn due(&self, now: OffsetDateTime) -> bool {
        self.plan.enabled
            && self
                .last
                .as_ref()
                .and_then(|v| OffsetDateTime::parse(v, &Rfc3339).ok())
                .is_none_or(|last| now - last >= Duration::days(i64::from(self.plan.days)))
    }
}
pub fn state(root: &Path) -> Result<State> {
    state_in(root, &Layout::Preview)
}
pub fn state_in(root: &Path, layout: &Layout) -> Result<State> {
    Ok(Local::load(root)?.status(&Settings::load(root)?, root, layout))
}
pub(crate) fn check_folder(root: &Path, path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path.to_string_lossy().starts_with(r"\\")
        || !path.is_dir()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(Error::Invalid(FOLDER));
    }
    for p in path.ancestors() {
        if linked(p)? {
            return Err(Error::Invalid(FOLDER));
        }
    }
    let base = root.canonicalize()?;
    let actual = path.canonicalize()?;
    if actual
        .ancestors()
        .any(|p| p.as_os_str().eq_ignore_ascii_case(base.as_os_str()))
    {
        return Err(Error::Invalid(FOLDER));
    }
    Ok(())
}
pub fn choose_folder(root: &Path, chosen: Option<&Path>) -> Result<()> {
    if let Some(path) = chosen {
        check_folder(root, path)?;
    }
    let mut local = Local::load(root)?;
    let mut s = Settings::load(root)?;
    if local.folder.as_deref() != chosen {
        local.archives.clear();
        local.folder = chosen.map(Path::to_owned);
        s.0["LastAutoBackupUtc"] = serde_json::Value::Null;
    }
    // A folder selected in the native dialog is activated by saving the schedule.
    local.approved = None;
    local.save(root)?;
    s.0["AutoBackupEnabled"] = json!(false);
    s.0["AutoBackupFolder"] = json!(local.folder);
    s.save(root)
}
pub fn configure(root: &Path, plan: Plan) -> Result<()> {
    if !(1..=365).contains(&plan.days) || !(1..=100).contains(&plan.keep) {
        return Err(Error::Invalid(
            "Период от 1 до 365 дней, количество копий от 1 до 100",
        ));
    }
    let mut local = Local::load(root)?;
    if plan.enabled
        && let Some(path) = &local.folder
    {
        check_folder(root, path)?;
    }
    let mut s = Settings::load(root)?;
    s.0["AutoBackupEnabled"] = json!(plan.enabled);
    s.0["AutoBackupIntervalDays"] = json!(plan.days);
    s.0["AutoBackupKeep"] = json!(plan.keep);
    s.0["BackupIncludeScreenshots"] = json!(plan.screenshots);
    s.0["AutoBackupFolder"] = json!(local.folder);
    s.save(root)?;
    local.approved = Some(plan);
    local.save(root)
}
#[derive(Serialize)]
pub struct Created {
    pub path: PathBuf,
    pub retained_errors: u32,
}

/// The launcher serializes this operation with profile restoration, play and settings writes.
pub fn run_if_due(root: &Path, now: OffsetDateTime) -> Result<Option<Created>> {
    run_if_due_in(root, &Layout::Preview, now)
}
pub fn run_if_due_in(root: &Path, layout: &Layout, now: OffsetDateTime) -> Result<Option<Created>> {
    let mut local = Local::load(root)?;
    let mut settings = Settings::load(root)?;
    let current = local.status(&settings, root, layout);
    if !current.due(now) {
        return Ok(None);
    }
    let dir = &current.folder;
    if current.custom {
        check_folder(root, dir)?;
    } else {
        // Only the built-in destination may live inside the profile.
        crate::locations::Location::Backup.prepare_in(root, layout)?;
    }
    let date = now.to_offset(time::UtcOffset::UTC);
    let stamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}",
        date.year(),
        u8::from(date.month()),
        date.day(),
        date.hour(),
        date.minute()
    );
    let name = format!("Fluo-auto-{stamp}.fluobackup");
    let path = dir.join(&name);
    create(root, &path, current.plan.screenshots)?;
    // Keep an ownership record only after verifying the newly written archive.
    let (size, digest) = transfer(fs::File::open(&path)?, io::sink(), u64::MAX)?;
    local.archives.push(Archive { name, size, digest });
    local.save(root)?;
    settings.0["LastAutoBackupUtc"] = json!(
        date.format(&Rfc3339)
            .map_err(|_| Error::Invalid("Не удалось записать дату"))?
    );
    settings.save(root)?;
    let excess = local
        .archives
        .len()
        .saturating_sub(current.plan.keep as usize);
    let mut retained_errors = 0;
    let mut index = 0;
    local.archives.retain(|entry| {
        index += 1;
        if index > excess {
            return true;
        }
        let result = entry.unchanged(dir).and_then(|ok| {
            if ok && dir.join(&entry.name) != path {
                fs::remove_file(dir.join(&entry.name))?;
            }
            Ok(())
        });
        if result.is_err() {
            retained_errors += 1;
            true
        } else {
            false
        }
    });
    if excess > 0 {
        local.save(root)?;
    }
    Ok(Some(Created {
        path,
        retained_errors,
    }))
}
