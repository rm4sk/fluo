//! VNDB ulist format. Only vndb_notes participates, never private notes or reviews.
pub mod automatic;
mod delivery;
pub use delivery::{Delivery, check_patch, dispatch};
mod removal;
pub use removal::ListRemoval;
mod review;
use super::{account::user_id, check_id};
use crate::{Error, Library, Result};
pub use review::{Applied, Choice, Queued, SyncReset};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const BAD: &str = "VNDB вернула неполный или некорректный список. Повторите проверку.";
const TIME: &str = "[Fluo] Игровое время в лаунчере: ";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    Status,
    Vote,
    Notes,
}
const ALL: [Field; 3] = [Field::Status, Field::Vote, Field::Notes];

#[derive(Default, Debug)]
pub struct Entry {
    labels: Vec<u32>,
    vote: Option<u8>,
    notes: String,
    title: String,
    alt: String,
}
pub type List = BTreeMap<String, Entry>;

fn text(doc: &Value, key: &str) -> Result<String> {
    match &doc[key] {
        Value::Null => Ok(String::new()),
        Value::String(s) if s.len() <= 65536 => Ok(s.replace("\r\n", "\n")),
        _ => Err(Error::Invalid(BAD)),
    }
}
impl Entry {
    fn parse(doc: &Value) -> Result<Self> {
        let mut labels = Vec::new();
        for row in doc["labels"].as_array().ok_or(Error::Invalid(BAD))? {
            let code = row["id"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or(Error::Invalid(BAD))?;
            if (1..=4).contains(&code) {
                labels.push(code)
            }
        }
        labels.sort_unstable();
        labels.dedup();
        let vote = if doc["vote"].is_null() {
            None
        } else {
            Some(
                doc["vote"]
                    .as_u64()
                    .filter(|v| (10..=100).contains(v))
                    .ok_or(Error::Invalid(BAD))? as u8,
            )
        };
        Ok(Self {
            labels,
            vote,
            notes: text(doc, "notes")?,
            title: text(&doc["vn"], "title")?,
            alt: text(&doc["vn"], "alttitle")?,
        })
    }
    fn value(&self, field: Field) -> String {
        match field {
            Field::Status => self
                .labels
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(","),
            Field::Vote => self.vote.map(|v| v.to_string()).unwrap_or_default(),
            Field::Notes => self.notes.clone(),
        }
    }
}

/// A missing or malformed page aborts the whole operation. Partial responses
/// must never look like deleted server data.
pub fn fetch(
    user: &str,
    ids: Option<&[String]>,
    mut post: impl FnMut(&Value) -> Result<Value>,
) -> Result<List> {
    if !user_id(user) {
        return Err(Error::Invalid(BAD));
    }
    let mut list = List::new();
    let mut remaining = 64usize * 1024 * 1024;
    let mut load = |filter: Option<&[&str]>| -> Result<()> {
        let fields = if filter.is_some() {
            "id,vote,notes,labels.id,lastmod"
        } else {
            "id,vote,notes,labels.id,lastmod,vn.title,vn.alttitle"
        };
        let mut query = json!({"user":user,"fields":fields,"results":100,"sort":"id"});
        if let Some(chunk) = filter {
            let parts = chunk.iter().map(|id| json!(["id", "=", id]));
            query["filters"] = if chunk.len() == 1 {
                json!(["id", "=", chunk[0]])
            } else {
                Value::Array(std::iter::once(json!("or")).chain(parts).collect())
            };
        }
        for page in 1..500 {
            query["page"] = json!(page);
            let reply = post(&query)?;
            let rows = reply["results"].as_array().ok_or(Error::Invalid(BAD))?;
            let more = reply["more"].as_bool().ok_or(Error::Invalid(BAD))?;
            if rows.len() > 100 || (more && rows.is_empty()) {
                return Err(Error::Invalid(BAD));
            }
            for row in rows {
                let id = row["id"].as_str().ok_or(Error::Invalid(BAD))?;
                check_id(id)?;
                let item = Entry::parse(row)?;
                remaining = remaining
                    .checked_sub(item.notes.len() + item.title.len() + item.alt.len() + 128)
                    .ok_or(Error::Invalid(BAD))?;
                if filter.is_some_and(|ids| !ids.contains(&id))
                    || list.insert(id.to_owned(), item).is_some()
                {
                    return Err(Error::Invalid(BAD));
                }
            }
            if !more {
                return Ok(());
            }
        }
        Err(Error::Invalid(BAD))
    };
    if let Some(ids) = ids {
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for id in ids {
            check_id(id)?;
            if seen.insert(id) {
                items.push(id.as_str())
            }
        }
        for chunk in items.chunks(80) {
            load(Some(chunk))?;
        }
    } else {
        load(None)?;
    }
    Ok(list)
}

fn label(status: i64) -> &'static str {
    match status {
        1 => "1",
        3 => "2",
        2 | 4 => "3",
        5 => "4",
        _ => "",
    }
}
pub fn status_from_server(encoded: &str, current: i64) -> i64 {
    if encoded.is_empty() {
        return 0;
    }
    if encoded.split(',').any(|s| s == label(current)) {
        return current;
    }
    match encoded.split(',').next() {
        Some("1") => 1,
        Some("2") => 3,
        Some("3") => 2,
        Some("4") => 5,
        _ => current,
    }
}
pub fn strip_time(notes: &str) -> String {
    let clean = notes.replace("\r\n", "\n");
    if let Some((head, tail)) = clean.rsplit_once(TIME)
        && !tail.contains('\n')
    {
        return head.strip_suffix("\n\n").unwrap_or(head).to_string();
    }
    clean
}
fn add_time(mut notes: String, seconds: i64) -> String {
    if seconds <= 0 {
        return notes;
    }
    if !notes.is_empty() {
        notes.push_str("\n\n")
    }
    notes.push_str(TIME);
    let minutes = seconds / 60;
    if minutes >= 60 {
        notes.push_str(&format!("{} ч ", minutes / 60))
    }
    notes.push_str(&format!("{} мин", minutes % 60));
    notes
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Game {
    id: i64,
    title: String,
    vn: Option<String>,
    status: i64,
    vote: Option<i64>,
    notes: String,
    seconds: i64,
    // Account-list removal leaves the VNDB metadata link intact in Fluo 1.7.1.
    removed: bool,
}
impl Game {
    fn value(&self, field: Field, playtime: bool) -> String {
        match field {
            Field::Status => label(self.status).to_owned(),
            Field::Vote => self.vote.map(|n| n.to_string()).unwrap_or_default(),
            Field::Notes if playtime => add_time(self.notes.clone(), self.seconds),
            Field::Notes => self.notes.clone(),
        }
    }
}
fn games(db: &rusqlite::Connection) -> Result<Vec<Game>> {
    game_rows(db, None)
}

fn game_rows(db: &rusqlite::Connection, game: Option<i64>) -> Result<Vec<Game>> {
    let mut query = db.prepare(
        "SELECT id,title,vndb_id,status,user_rating,vndb_notes,total_seconds,
                EXISTS(SELECT 1 FROM vndb_sync_state s
                       WHERE s.game_id=games.id AND s.field='entry' AND s.local_value='removed')
         FROM games WHERE ?1 IS NULL OR id=?1 ORDER BY title,id",
    )?;
    let rows = query
        .query_map([game], |r| {
            Ok(Game {
                id: r.get(0)?,
                title: r.get(1)?,
                vn: r.get(2)?,
                status: r.get(3)?,
                vote: r
                    .get::<_, Option<f64>>(4)?
                    .map(|v| (v * 10.).round_ties_even() as i64),
                notes: r
                    .get::<_, Option<String>>(5)?
                    .unwrap_or_default()
                    .replace("\r\n", "\n"),
                seconds: r.get(6)?,
                removed: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[derive(Debug, Serialize)]
pub struct Difference {
    pub game: i64,
    pub title: String,
    pub vn: String,
    pub field: Field,
    pub local: String,
    pub remote: String,
}
#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub game: i64,
    pub title: String,
    pub vn: String,
    pub name: String,
}
#[derive(Debug, Serialize)]
pub struct Plan {
    #[serde(skip)]
    rows: Vec<Game>,
    #[serde(skip)]
    playtime: bool,
    pub user: String,
    pub total: usize,
    pub matched: usize,
    pub equal: usize,
    pub remote_only: usize,
    pub items: Vec<Difference>,
    pub suggestions: Vec<Suggestion>,
}
fn key(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

impl Library {
    pub fn compare_list(&self, user: &str, server: &List, playtime: bool) -> Result<Plan> {
        if !user_id(user) {
            return Err(Error::Invalid(BAD));
        }
        let rows = games(&self.0)?;
        let linked = rows
            .iter()
            .filter_map(|g| g.vn.as_deref())
            .collect::<HashSet<_>>();
        let mut plan = Plan {
            rows: Vec::new(),
            playtime,
            user: user.into(),
            total: server.len(),
            matched: 0,
            equal: 0,
            remote_only: 0,
            items: vec![],
            suggestions: vec![],
        };
        let mut names: HashMap<String, Option<&String>> = HashMap::new();
        for (id, item) in server {
            if linked.contains(id.as_str()) {
                continue;
            }
            plan.remote_only += 1;
            for k in [key(&item.title), key(&item.alt)] {
                if k.chars().count() < 3 {
                    continue;
                }
                names
                    .entry(k)
                    .and_modify(|v| {
                        if *v != Some(id) {
                            *v = None
                        }
                    })
                    .or_insert(Some(id));
            }
        }
        for g in &rows {
            if g.removed {
                continue;
            }
            let Some(vn) = &g.vn else {
                if let Some(Some(id)) = names.get(&key(&g.title)) {
                    plan.suggestions.push(Suggestion {
                        game: g.id,
                        title: g.title.clone(),
                        vn: (*id).clone(),
                        name: server[*id].title.clone(),
                    });
                }
                continue;
            };
            check_id(vn)?;
            let entry = server.get(vn);
            let mut matched = entry.is_some();
            for field in ALL {
                let local = g.value(field, playtime);
                let remote = entry.map(|e| e.value(field)).unwrap_or_default();
                if local == remote {
                    plan.equal += usize::from(entry.is_some());
                } else {
                    matched = true;
                    plan.items.push(Difference {
                        game: g.id,
                        title: g.title.clone(),
                        vn: vn.clone(),
                        field,
                        local,
                        remote,
                    });
                }
            }
            plan.matched += usize::from(matched);
        }
        plan.rows = rows;
        Ok(plan)
    }
}
