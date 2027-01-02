//! Match installed Steam manifests to VNDB releases in explicitly selected directories.
use super::{ScanOptions, ScanPlan, import::check_cancel, key, skip};
use crate::{Error, Library, Result, Settings};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

pub type ReleaseQuery<'a> = dyn FnMut(&Value) -> Result<Value> + 'a;

#[derive(Debug, Serialize)]
pub struct SteamReview {
    pub game: i64,
    pub title: String,
    #[serde(skip)]
    pub(super) folder: PathBuf,
}

#[derive(Default, Debug, Serialize)]
pub struct SteamSummary {
    pub skipped: usize,
    pub review: Vec<SteamReview>,
    pub unverified: usize,
    pub failed: bool,
    #[serde(skip)]
    updates: BTreeMap<i32, Option<String>>,
}

impl SteamSummary {
    pub fn has_updates(&self) -> bool {
        !self.updates.is_empty()
    }
}

impl Settings {
    pub(super) fn kept_steam_games(&self) -> BTreeSet<i64> {
        self.0["SteamNonVnKept"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .collect()
    }

    /// The caller can only keep an existing entry from the current scan. A
    /// moved or replaced game must be reviewed again under its new identity.
    pub fn keep_steam_game(&mut self, db: &Library, plan: &ScanPlan, game: i64) -> Result<()> {
        let stale = Error::Invalid("Результаты поиска устарели. Запустите поиск ещё раз.");
        let Some(row) = plan.steam.review.iter().find(|row| row.game == game) else {
            return Err(stale);
        };
        let current: bool = db.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM games WHERE id=?1 AND folder_path=?2 AND title=?3)",
            rusqlite::params![game, row.folder.to_str(), row.title],
            |r| r.get(0),
        )?;
        if !current || !self.detect_steam() {
            return Err(stale);
        }
        let kept = &mut self.0["SteamNonVnKept"];
        if kept.is_null() {
            *kept = json!([]);
        }
        let entries = kept
            .as_array_mut()
            .ok_or(Error::Invalid("Ошибка формата кэша Steam"))?;
        if !entries.iter().any(|e| e.as_i64() == Some(game)) {
            entries.push(json!(game));
        }
        Ok(())
    }

    pub fn remember_steam(&mut self, plan: &ScanPlan) -> Result<()> {
        let now = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|_| Error::Invalid("Ошибка формата даты"))?;
        for field in ["SteamVnCache", "SteamNonVnChecked"] {
            if !self.0[field].is_null() && !self.0[field].is_object() {
                return Err(Error::Invalid("Ошибка формата кэша Steam"));
            }
        }
        for (id, vn) in &plan.steam.updates {
            let key = id.to_string();
            if let Some(value) = vn {
                self.0["SteamVnCache"][&key] = json!(value);
                if let Some(map) = self.0["SteamNonVnChecked"].as_object_mut() {
                    map.remove(&key);
                }
            } else {
                self.0["SteamNonVnChecked"][&key] = json!(now);
            }
        }
        Ok(())
    }
}

struct App {
    folder: PathBuf,
    name: String,
}

pub(super) struct Libraries {
    pub roots: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
    pub review_paths: BTreeSet<String>,
    pub accepted: BTreeMap<PathBuf, (i32, String)>,
    pub summary: SteamSummary,
}

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !skip(&m))
}

fn common(path: &Path) -> Option<PathBuf> {
    let named = |p: &Path, s: &str| p.file_name().is_some_and(|x| x.eq_ignore_ascii_case(s));
    if named(path, "common") && named(path.parent()?, "steamapps") {
        return Some(path.to_owned());
    }
    let apps = if named(path, "steamapps") {
        path.to_owned()
    } else {
        path.join("steamapps")
    };
    let games = apps.join("common");
    (directory(&apps) && directory(&games)).then_some(games)
}

static FIELD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)"(appid|name|installdir)"\s+"([^"]*)""#).unwrap());

fn manifest(path: &Path, common: &Path) -> Option<(i32, App)> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || skip(&meta) || meta.len() > 1_048_576 {
        return None;
    }
    let filename = path.file_name()?.to_str()?.to_ascii_lowercase();
    let expected: i32 = filename
        .strip_prefix("appmanifest_")?
        .strip_suffix(".acf")?
        .parse()
        .ok()?;
    let mut raw = String::new();
    fs::File::open(path)
        .ok()?
        .take(1_048_576)
        .read_to_string(&mut raw)
        .ok()?;
    let mut fields = BTreeMap::new();
    for pair in FIELD.captures_iter(&raw) {
        fields
            .entry(pair[1].to_ascii_lowercase())
            .or_insert(pair.get(2)?.as_str());
    }
    let app_id = fields.get("appid")?.parse::<i32>().ok()?;
    let name = *fields.get("installdir")?;
    if app_id != expected
        || app_id <= 0
        || name.is_empty()
        || name.contains([':', '/', '\\', '\0'])
        || name.ends_with(['.', ' '])
    {
        return None;
    }
    let folder = common.join(name);
    if !directory(&folder) {
        return None;
    }
    let title = fields
        .get("name")
        .copied()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(name);
    Some((
        app_id,
        App {
            folder,
            name: title.into(),
        },
    ))
}

fn collect(
    root: &Path,
    excluded: &BTreeSet<String>,
    cancel: &mut impl FnMut() -> bool,
) -> Result<Vec<PathBuf>> {
    let mut stack = vec![(root.to_owned(), 0)];
    let mut found = Vec::new();
    while let Some((path, level)) = stack.pop() {
        check_cancel(cancel)?;
        if path.ancestors().any(|p| excluded.contains(&key(p))) || !directory(&path) {
            continue;
        }
        if let Some(common) = common(&path) {
            found.push(common);
            continue;
        }
        if level >= 2 {
            continue;
        }
        if let Ok(entries) = fs::read_dir(path) {
            for e in entries.flatten() {
                check_cancel(cancel)?;
                if e.file_type().is_ok_and(|t| t.is_dir())
                    && !e.file_name().to_string_lossy().starts_with('$')
                {
                    stack.push((e.path(), level + 1));
                }
            }
        }
    }
    Ok(found)
}

fn vn_id(s: &str) -> bool {
    s.strip_prefix('v')
        .is_some_and(|tail| !tail.is_empty() && tail.bytes().all(|n| n.is_ascii_digit()))
}

pub(crate) fn releases(
    ids: &[i32],
    query: &mut ReleaseQuery<'_>,
    cancel: &mut impl FnMut() -> bool,
) -> Result<BTreeMap<i32, String>> {
    let mut filters = vec![json!("or")];
    filters.extend(ids.iter().map(|id| json!(["extlink", "=", ["steam", id]])));
    let filter = if ids.len() == 1 {
        filters.remove(1)
    } else {
        Value::Array(filters)
    };
    let mut matched = BTreeMap::<i32, (usize, String)>::new();
    let malformed = || Error::Invalid("Некорректный ответ VNDB");
    for page in 1..=5 {
        check_cancel(cancel)?;
        let data = query(
            &json!({"filters":filter,"fields":"id,vns.id,extlinks.name,extlinks.id","results":100,"page":page}),
        )?;
        for row in data["results"].as_array().ok_or_else(malformed)? {
            let novels = row["vns"].as_array().ok_or_else(malformed)?;
            if novels.is_empty() {
                continue;
            }
            let first = novels[0]["id"]
                .as_str()
                .filter(|s| vn_id(s))
                .ok_or_else(malformed)?;
            for link in row["extlinks"].as_array().ok_or_else(malformed)? {
                if link["name"] != "steam" {
                    continue;
                }
                let Some(id) = link["id"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .or_else(|| link["id"].as_str()?.parse().ok())
                else {
                    continue;
                };
                if ids.contains(&id)
                    && matched
                        .get(&id)
                        .is_none_or(|(count, _)| novels.len() < *count)
                {
                    matched.insert(id, (novels.len(), first.into()));
                }
            }
        }
        if !data["more"].as_bool().ok_or_else(malformed)? {
            return Ok(matched.into_iter().map(|(id, (_, vn))| (id, vn)).collect());
        }
    }
    // Never negatively cache a partial result set.
    Err(malformed())
}

pub(super) fn discover(
    options: &ScanOptions,
    settings: &Settings,
    mut query: Option<&mut ReleaseQuery<'_>>,
    cancel: &mut impl FnMut() -> bool,
) -> Result<Libraries> {
    let excluded: BTreeSet<_> = options.excluded.iter().map(|p| key(p)).collect();
    let mut result = Libraries {
        roots: vec![],
        excluded: options.excluded.clone(),
        accepted: BTreeMap::new(),
        review_paths: BTreeSet::new(),
        summary: SteamSummary::default(),
    };
    if !settings.detect_steam() {
        // With Steam matching disabled these are ordinary scan roots.
        result.roots.clone_from(&options.roots);
        return Ok(result);
    }
    let mut manifests = BTreeMap::new();
    let mut visited = BTreeSet::new();
    for root in &options.roots {
        let libraries = collect(root, &excluded, cancel)?;
        if !libraries
            .iter()
            .any(|p| root.starts_with(p.parent().and_then(Path::parent).unwrap_or(p)))
        {
            result.roots.push(root.clone());
        }
        for dir in libraries {
            let Some(apps) = dir.parent() else {
                continue;
            };
            if let Some(parent) = apps.parent() {
                result.excluded.push(parent.into());
            }
            if !visited.insert(key(&dir)) || dir.ancestors().any(|p| excluded.contains(&key(p))) {
                continue;
            }
            // Earlier launchers could accidentally index an entire library as a game.
            result.review_paths.insert(key(&dir));
            result.review_paths.insert(key(apps));
            if let Some(parent) = apps.parent() {
                result.review_paths.insert(key(parent));
            }
            if let Ok(entries) = fs::read_dir(apps) {
                for file in entries.flatten() {
                    check_cancel(cancel)?;
                    if let Some((id, app)) = manifest(&file.path(), &dir)
                        && !excluded.contains(&key(&app.folder))
                    {
                        manifests.entry(id).or_insert(app);
                    }
                }
            }
        }
    }
    let now = OffsetDateTime::now_utc();
    let mut unknown = vec![];
    for (&id, app) in &manifests {
        let index = id.to_string();
        if settings.0["SteamVnCache"][&index]
            .as_str()
            .is_some_and(vn_id)
        {
            result
                .accepted
                .insert(app.folder.clone(), (id, app.name.clone()));
        } else if settings.0["SteamNonVnChecked"][&index]
            .as_str()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .is_some_and(|t| t <= now && now - t < Duration::days(30))
        {
            result.review_paths.insert(key(&app.folder));
            result.summary.skipped += 1;
        } else {
            unknown.push(id);
        }
    }
    for ids in unknown.chunks(40) {
        check_cancel(cancel)?;
        let Some(resolver) = query.as_deref_mut() else {
            result.summary.unverified += ids.len();
            continue;
        };
        let Ok(found) = releases(ids, resolver, cancel) else {
            check_cancel(cancel)?;
            result.summary.failed = true;
            result.summary.unverified += ids.len();
            query = None;
            continue;
        };
        for id in ids {
            let vn = found.get(id);
            if vn.is_some() {
                let app = &manifests[id];
                result
                    .accepted
                    .insert(app.folder.clone(), (*id, app.name.clone()));
            } else {
                result.review_paths.insert(key(&manifests[id].folder));
                result.summary.skipped += 1;
            }
            result.summary.updates.insert(*id, vn.cloned());
        }
    }
    Ok(result)
}
