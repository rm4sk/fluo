//! Public metadata updates. A job is a private snapshot, never a JS-supplied path.
//! Recheck it before sending requests and inside the final write transaction.
use super::{BAD_RESPONSE, SEARCH, check_id};
use crate::{
    Error, Library, Result, Settings, scanner,
    settings::replace,
    titles::{clean_folder_name, similarity},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

const APPROVAL: &str = "vndb-local.json";
const CHANGED: &str = "Параметры VNDB изменились";
const LIMIT: usize = 250;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct VndbPrefs {
    pub identify: bool,
    pub link: bool,
    pub threshold: u8,
    pub refresh: bool,
    #[serde(default)]
    pub images: bool,
    #[serde(default = "default_banner")]
    pub banner: bool,
    pub days: u16,
    pub language: String,
}

fn default_banner() -> bool {
    true
}

impl Settings {
    pub fn vndb_prefs(&self) -> VndbPrefs {
        let on = |key: &str| self.0[key].as_bool().unwrap_or(true);
        VndbPrefs {
            identify: on("VndbAutoIdentify"),
            link: on("VndbAutoLink"),
            threshold: (self.0["VndbAutoLinkThreshold"]
                .as_f64()
                .unwrap_or(0.92)
                .clamp(0.60, 1.0)
                * 100.)
                .round() as u8,
            refresh: on("VndbAutoRefresh"),
            images: false,
            banner: on("VndbUseScreenshotAsBanner"),
            days: self.0["VndbRefreshDays"]
                .as_i64()
                .unwrap_or(30)
                .clamp(1, 365) as u16,
            language: self.0["VndbTitleLanguage"]
                .as_str()
                .filter(|s| matches!(*s, "romaji" | "original" | "ru" | "en"))
                .unwrap_or("romaji")
                .to_owned(),
        }
    }

    pub fn local_vndb(&self, root: &Path) -> Option<VndbPrefs> {
        let mut p = self.vndb_prefs();
        let file = root.join(APPROVAL);
        if crate::backup::linked(&file).ok()? || file.metadata().ok()?.len() > 4096 {
            return None;
        }
        let grant: VndbPrefs = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        p.images = grant.images;
        (p == grant && (p.refresh || p.identify || p.images)).then_some(p)
    }

    pub fn save_vndb(&mut self, root: &Path, p: &VndbPrefs) -> Result<()> {
        if !(60..=100).contains(&p.threshold)
            || !(1..=365).contains(&p.days)
            || !matches!(p.language.as_str(), "romaji" | "original" | "ru" | "en")
        {
            return Err(Error::Invalid(
                "Проверьте порог совпадения, язык и период обновления",
            ));
        }
        let doc = &mut self.0;
        doc["VndbAutoIdentify"] = json!(p.identify);
        doc["VndbAutoRefresh"] = json!(p.refresh);
        doc["VndbAutoLink"] = json!(p.link);
        doc["VndbAutoLinkThreshold"] = json!(f64::from(p.threshold) / 100.);
        doc["VndbRefreshDays"] = json!(p.days);
        doc["VndbTitleLanguage"] = json!(p.language);
        doc["VndbUseScreenshotAsBanner"] = json!(p.banner);
        replace(root, APPROVAL, b"null")?;
        self.save(root)?;
        if p.refresh || p.identify || p.images {
            replace(root, APPROVAL, &serde_json::to_vec(p)?)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Maintenance,
    Identify,
    Refresh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: i64,
    pub vn: Option<String>,
    title: String,
    folder: String,
    steam: Option<i32>,
    updated: Option<String>,
    cached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Link(String),
    Pending,
    NotFound,
}

const JOBS:&str="SELECT g.id,g.vndb_id,g.title,g.folder_path,g.steam_app_id,COALESCE(g.meta_updated_utc,m.fetched_utc),m.vndb_id IS NOT NULL
    FROM games g LEFT JOIN vn_meta m ON m.vndb_id=g.vndb_id
    WHERE g.hidden=0 AND g.is_missing=0 AND (g.vndb_id IS NOT NULL OR g.identify_state=0)";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        vn: r.get(1)?,
        title: r.get(2)?,
        folder: r.get(3)?,
        steam: r
            .get::<_, Option<i64>>(4)?
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0),
        updated: r.get(5)?,
        cached: r.get(6)?,
    })
}

fn current(c: &Connection, job: &Job) -> Result<bool> {
    let state = c
        .query_row(&format!("{JOBS} AND g.id=?1"), [job.id], row)
        .optional()?;
    Ok(state.as_ref() == Some(job))
}

impl Job {
    fn eligible(&self, scope: Scope, p: &VndbPrefs, now: OffsetDateTime) -> bool {
        let Some(id) = &self.vn else {
            return scope == Scope::Identify || (scope == Scope::Maintenance && p.identify);
        };
        if check_id(id).is_err() {
            return false;
        }
        match scope {
            Scope::Identify => false,
            Scope::Refresh => true,
            Scope::Maintenance => {
                p.refresh
                    && (!self.cached
                        || self
                            .updated
                            .as_deref()
                            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
                            .is_none_or(|when| now - when > Duration::days(i64::from(p.days))))
            }
        }
    }
}

impl Library {
    pub fn vn_jobs(&self, scope: Scope, p: &VndbPrefs, now: OffsetDateTime) -> Result<Vec<Job>> {
        let mut stmt = self.0.prepare(&format!("{JOBS} ORDER BY g.id"))?;
        let mut jobs = Vec::new();
        for entry in stmt.query_map([], row)? {
            let job = entry?;
            if job.eligible(scope, p, now) {
                jobs.push(job)
            }
        }
        Ok(jobs)
    }

    pub fn vn_current(&self, job: &Job) -> Result<bool> {
        current(&self.0, job)
    }

    pub fn apply_vn_job(
        &mut self,
        job: &Job,
        p: &VndbPrefs,
        decision: Decision,
        meta: Option<Value>,
    ) -> Result<bool> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !current(&tx, job)? {
            return Ok(false);
        }
        match decision {
            Decision::Link(id) => {
                check_id(&id)?;
                if meta.is_none() || job.vn.as_ref().is_some_and(|vn| vn != &id) {
                    return Err(Error::Invalid(CHANGED));
                }
                let lang = if job.vn.is_some() {
                    "keep"
                } else {
                    &p.language
                };
                Self::write_vn(&tx, job.id, job.vn.as_deref(), &id, lang, meta)?;
            }
            Decision::Pending | Decision::NotFound => {
                if job.vn.is_some() {
                    return Err(Error::Invalid(CHANGED));
                }
                let code = if decision == Decision::Pending { 2 } else { 3 };
                tx.execute("UPDATE games SET identify_state=?1 WHERE id=?2 AND vndb_id IS NULL AND identify_state=0",params![code,job.id])?;
            }
        }
        tx.commit()?;
        Ok(true)
    }
}

struct Match {
    id: String,
    score: f64,
    votes: u64,
}
fn score(row: &Value, raw: &str, clean: &str) -> Result<Match> {
    let name = row["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Invalid(BAD_RESPONSE))?;
    let id = row["id"].as_str().ok_or(Error::Invalid(BAD_RESPONSE))?;
    check_id(id)?;
    let compare = |s: &str| {
        if s.len() > 1024 {
            0.0
        } else {
            similarity(raw, s).max(similarity(clean, s))
        }
    };
    let mut best = compare(name);
    if let Some(alt) = row["alttitle"].as_str() {
        best = best.max(compare(alt))
    }
    for t in super::array(row, "titles").take(100) {
        for key in ["title", "latin"] {
            if let Some(s) = t[key].as_str() {
                best = best.max(compare(s))
            }
        }
    }
    for s in row["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(100)
    {
        best = best.max(0.94 * compare(s))
    }
    Ok(Match {
        id: id.into(),
        score: best,
        votes: row["votecount"].as_u64().unwrap_or(0),
    })
}

fn variants(clean: &str) -> Vec<&str> {
    let mut queries = vec![clean];
    for sep in [" - ", ":", "~", "："] {
        if let Some((head, _)) = clean.split_once(sep)
            && head.encode_utf16().count() > 2
        {
            queries.push(head.trim());
        }
    }
    if let Some((idx, _)) = clean.match_indices(' ').nth(2) {
        queries.push(&clean[..idx])
    }
    let mut seen = std::collections::HashSet::new();
    queries.retain(|s| s.encode_utf16().count() >= 2 && seen.insert(*s));
    queries
}

/// The same 0.94 alias penalty, 0.08 lead and fivefold vote tie-break as
/// MetadataService.AutoIdentifyAsync. Never send a parent path or user notes.
pub fn recognize(
    job: &Job,
    p: &VndbPrefs,
    mut post: impl FnMut(&'static str, &Value) -> Result<Value>,
    cancelled: impl Fn() -> bool,
) -> Result<Decision> {
    let check = || {
        if cancelled() {
            Err(Error::Invalid("Поиск отменён"))
        } else {
            Ok(())
        }
    };
    check()?;
    if let Some(id) = &job.vn {
        return Ok(Decision::Link(id.clone()));
    }
    if let Some(app) = job.steam {
        let map = scanner::releases(&[app], &mut |b| post("release", b), &mut || cancelled())?;
        check()?;
        if let Some(id) = map.get(&app) {
            check_id(id)?;
            return Ok(if p.link {
                Decision::Link(id.clone())
            } else {
                Decision::Pending
            });
        }
    }
    let raw = job
        .folder
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("");
    if raw.is_empty()
        || raw.encode_utf16().count() > LIMIT
        || raw.contains(':')
        || raw.chars().any(char::is_control)
    {
        return Err(Error::Invalid("Некорректное имя папки для поиска"));
    }
    let clean = clean_folder_name(raw);
    let mut ranked: Vec<Match> = vec![];
    for q in variants(&clean) {
        check()?;
        let body =
            json!({"filters":["search","=",q],"fields":SEARCH,"results":10,"sort":"searchrank"});
        let doc = post("vn", &body)?;
        check()?;
        for entry in super::results(&doc)?.iter().take(10) {
            let found = score(entry, raw, &clean)?;
            if let Some(old) = ranked.iter_mut().find(|m| m.id == found.id) {
                if found.score > old.score {
                    *old = found
                }
            } else {
                ranked.push(found)
            }
        }
        if ranked.iter().any(|m| m.score >= 0.97) {
            break;
        }
    }
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
    let Some(top) = ranked.first() else {
        return Ok(Decision::NotFound);
    };
    let second = ranked.get(1);
    let clear = top.score - second.map_or(0., |m| m.score) >= 0.08
        || (top.score >= 0.97
            && second.is_some_and(|m| top.votes >= m.votes.max(1).saturating_mul(5)));
    if p.link && clear && top.score >= f64::from(p.threshold) / 100. {
        Ok(Decision::Link(top.id.clone()))
    } else {
        Ok(Decision::Pending)
    }
}
