//! Automatic list sync never imports site edits into a game. Differences are
//! held in the existing C# queue and resolved in the manual comparison.
use super::{ALL, Delivery, Field, List, Queued, delivery, fetch, games};
use crate::{
    Error, Library, Result, Settings,
    backup::linked,
    settings::replace,
    vndb::{
        account::{self, now},
        check_id,
    },
};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const FILE: &str = "sync-local.json";
const CHANGED: &str = "Условия автосинхронизации изменились. Проверьте настройки аккаунта.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Prefs {
    pub enabled: bool,
    pub status: bool,
    pub vote: bool,
    pub notes: bool,
    pub startup: bool,
    pub exit: bool,
    pub minutes: u16,
}
impl Prefs {
    fn allows(&self, field: Field) -> bool {
        match field {
            Field::Status => self.status,
            Field::Vote => self.vote,
            Field::Notes => self.notes,
        }
    }
    fn valid(&self) -> bool {
        self.minutes <= 1440 && (!self.enabled || self.status || self.vote || self.notes)
    }
    fn grant(&self, user: &str) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(user, self))?)
    }
}
pub(crate) fn revoke(root: &Path) -> Result<()> {
    replace(root, FILE, b"")
}
fn allowed(status: &Value, user: &str) -> bool {
    status["id"] == user
        && status["write"] == true
        && status["read"] == true
        && status["initial"] == true
}
pub fn save(root: &Path, user: &str, p: &Prefs) -> Result<()> {
    let a = account::status(root)?;
    if !p.valid() || a["id"] != user || (p.enabled && !allowed(&a, user)) {
        return Err(Error::Invalid(CHANGED));
    }
    let mut s = Settings::load(root)?;
    revoke(root)?;
    s.0["VndbSyncEnabled"] = json!(p.enabled);
    s.0["VndbSyncStatus"] = json!(p.status);
    s.0["VndbSyncVote"] = json!(p.vote);
    s.0["VndbSyncNotes"] = json!(p.notes);
    s.0["VndbSyncOnStartup"] = json!(p.startup);
    s.0["VndbSyncOnExit"] = json!(p.exit);
    s.0["VndbCheckIntervalMinutes"] = json!(p.minutes);
    s.save(root)?;
    if p.enabled {
        replace(root, FILE, &p.grant(user)?)?;
    }
    Ok(())
}
pub fn load(root: &Path) -> Result<Prefs> {
    let s = Settings::load(root)?.0;
    let mut p = Prefs {
        enabled: s["VndbSyncEnabled"] == true,
        status: s["VndbSyncStatus"].as_bool().unwrap_or(true),
        vote: s["VndbSyncVote"].as_bool().unwrap_or(true),
        notes: s["VndbSyncNotes"] == true,
        startup: s["VndbSyncOnStartup"].as_bool().unwrap_or(true),
        exit: s["VndbSyncOnExit"].as_bool().unwrap_or(true),
        minutes: s["VndbCheckIntervalMinutes"]
            .as_u64()
            .unwrap_or(30)
            .min(1440) as u16,
    };
    let path = root.join(FILE);
    let user = s["VndbUserId"].as_str().unwrap_or_default();
    p.enabled = p.enabled
        && p.valid()
        && path.is_file()
        && !linked(&path)?
        && path.metadata()?.len() <= 512
        && fs::read(path)? == p.grant(user)?
        && allowed(&account::status(root)?, user);
    Ok(p)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Startup,
    Tick,
    Exit,
}
pub struct Job {
    pub user: String,
    targets: HashMap<String, i64>,
    prefs: Prefs,
    full: bool,
    playtime: bool,
}
fn due(s: &Value, p: &Prefs, trigger: Trigger) -> bool {
    if trigger == Trigger::Exit {
        return false;
    }
    if trigger == Trigger::Startup && p.startup {
        return true;
    }
    p.minutes > 0
        && s["VndbLastCheckUtc"]
            .as_str()
            .and_then(|v| OffsetDateTime::parse(v, &Rfc3339).ok())
            .is_none_or(|t| (OffsetDateTime::now_utc() - t).whole_minutes() >= i64::from(p.minutes))
}

// Keep the last observed local value and the last confirmed server value
// separate. A pending edit can be reverted offline before the next request.
pub fn plan(root: &Path, trigger: Trigger) -> Result<Option<Job>> {
    let prefs = load(root)?;
    if !prefs.enabled || (trigger == Trigger::Exit && !prefs.exit) {
        return Ok(None);
    }
    let s = Settings::load(root)?;
    let user = s.0["VndbUserId"]
        .as_str()
        .ok_or(Error::Invalid(CHANGED))?
        .to_owned();
    let full = due(&s.0, &prefs, trigger);
    let playtime = s.sync_playtime(root);
    let mut db = Library::open(root)?;
    let tx =
        db.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rows = games(&tx)?;
    let mut unique = HashSet::new();
    let duplicate = rows
        .iter()
        .filter_map(|g| g.vn.as_deref())
        .filter(|id| !unique.insert(*id))
        .collect::<HashSet<_>>();
    let mut states = HashMap::new();
    {
        let mut stmt=tx.prepare("SELECT game_id,field,coalesce(local_value,''),pending,conflict_kind,attempts,server_known
            FROM vndb_sync_state s JOIN games g ON g.id=s.game_id AND g.vndb_id=s.vndb_id")?;
        let mut result = stmt.query([])?;
        while let Some(row) = result.next()? {
            let game = row.get::<_, i64>(0)?;
            let name = row.get::<_, String>(1)?;
            let local = row.get::<_, String>(2)?;
            if let Ok(field) = Field::from_name(&name) {
                states.insert(
                    (game, field),
                    (
                        local,
                        row.get::<_, bool>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, bool>(6)?,
                    ),
                );
            }
        }
    }
    let stamp = now();
    let mut targets = HashMap::new();
    for g in &rows {
        let Some(vn) = g.vn.as_deref() else { continue };
        if duplicate.contains(vn) || g.removed || check_id(vn).is_err() {
            continue;
        }
        let mut needed = full;
        for field in ALL.into_iter().filter(|&f| prefs.allows(f)) {
            let value = g.value(field, playtime);
            if let Some((old, pending, conflict, attempts, known)) = states.get(&(g.id, field))
                && value == *old
            {
                needed |= (*pending || !known) && conflict.is_none() && *attempts < 3;
                continue;
            }
            tx.execute("INSERT INTO vndb_sync_state(game_id,field,vndb_id,local_value,local_modified_utc,pending)
                VALUES(?1,?2,?3,?4,?5,?4<>'')
                ON CONFLICT(game_id,field) DO UPDATE SET
                local_value=?4, local_modified_utc=?5, attempts=0, last_error=NULL,
                conflict_kind=CASE WHEN conflict_kind='incoming' THEN 'conflict' ELSE conflict_kind END,
                pending=conflict_kind IS NULL AND (server_known=0 OR coalesce(server_value,'')<>?4)
                WHERE vndb_id=?3",
                params![g.id,field.name(),vn,value,stamp])?;
            needed |= tx.query_row("SELECT EXISTS(SELECT 1 FROM vndb_sync_state WHERE game_id=?1 AND field=?2 AND vndb_id=?3 AND conflict_kind IS NULL AND (server_known=0 OR pending=1))",params![g.id,field.name(),vn],|r|r.get::<_,bool>(0))?;
        }
        if needed {
            targets.insert(vn.to_owned(), g.id);
        }
    }
    tx.commit()?;
    Ok((!targets.is_empty()).then_some(Job {
        user,
        targets,
        prefs,
        playtime,
        full,
    }))
}

impl Job {
    pub fn check(&self, root: &Path) -> Result<()> {
        let s = Settings::load(root)?;
        if s.0["VndbUserId"] != self.user
            || s.sync_playtime(root) != self.playtime
            || load(root)? != self.prefs
        {
            return Err(Error::Invalid(CHANGED));
        }
        Ok(())
    }
    fn reconcile(&self, root: &Path, list: &List) -> Result<Vec<Queued>> {
        let mut db = Library::open(root)?;
        let tx =
            db.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stamp = now();
        for (vn, id) in &self.targets {
            let item = list.get(vn);
            for field in ALL.into_iter().filter(|&f| self.prefs.allows(f)) {
                let remote = item.map(|e| e.value(field)).unwrap_or_default();
                // Equal values acknowledge a lost reply. Previously unseen
                // non-empty values and all remote changes require a decision.
                tx.prepare_cached("UPDATE vndb_sync_state SET
                    server_known=1,
                    server_value=CASE WHEN local_value=?3 OR server_known=0 THEN ?3 ELSE server_value END,
                    synced_utc=CASE WHEN local_value=?3 THEN ?4 ELSE synced_utc END,
                    conflict_value=CASE WHEN local_value<>?3 AND (conflict_kind IS NOT NULL OR coalesce(server_value,'')<>?3) THEN ?3 END,
                    conflict_kind=CASE WHEN local_value=?3 THEN NULL
                        WHEN conflict_kind IS NOT NULL THEN conflict_kind
                        WHEN coalesce(server_value,'')<>?3 THEN CASE WHEN pending THEN 'conflict' ELSE 'incoming' END END,
                    pending=local_value<>?3 AND conflict_kind IS NULL AND coalesce(server_value,'')=?3 AND (pending=1 OR server_known=0),
                    attempts=CASE WHEN local_value=?3 THEN 0 ELSE attempts END,
                    last_error=CASE WHEN local_value<>?3 THEN last_error END
                    WHERE vndb_id=?1 AND field=?2 AND game_id=?5 AND EXISTS(SELECT 1 FROM games WHERE id=?5 AND vndb_id=?1)
                    AND NOT EXISTS(SELECT 1 FROM vndb_sync_state e
                        WHERE e.game_id=?5 AND e.field='entry' AND e.local_value='removed')
                    AND (pending=1 OR server_known=0 OR conflict_kind IS NOT NULL OR coalesce(server_value,'')<>?3)")?
                    .execute(params![vn,field.name(),remote,stamp,id])?;
            }
        }
        tx.commit()?;
        if self.full {
            let mut s = Settings::load(root)?;
            s.0["VndbLastCheckUtc"] = json!(stamp);
            s.save(root)?;
        }
        let mut queue = db.sync_queue()?;
        queue.retain(|i| {
            self.targets.get(&i.vn) == Some(&i.game)
                && self.prefs.allows(i.field)
                && i.attempts < 3
                && i.conflict.is_none()
                && i.pending
                && i.known
        });
        Ok(queue)
    }
    pub fn run(
        &self,
        root: &Path,
        mut query: impl FnMut(&Value) -> Result<Value>,
        mut patch: impl FnMut(&str, &Value, &[Queued]) -> Result<()>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Delivery> {
        self.check(root)?;
        let mut ids = self.targets.keys().cloned().collect::<Vec<_>>();
        ids.sort_unstable();
        let list = fetch(&self.user, Some(&ids), |body| {
            if cancelled() {
                return Err(Error::Invalid(CHANGED));
            }
            query(body)
        })?;
        self.check(root)?;
        if cancelled() {
            return Err(Error::Invalid(CHANGED));
        }
        let selected = self.reconcile(root, &list)?;
        let mut report = delivery::dispatch_selected(
            root,
            &self.user,
            &selected,
            query,
            |vn, body| {
                self.check(root)?;
                super::check_patch(root, &self.user, &selected, vn, body)?;
                patch(vn, body, &selected)
            },
            cancelled,
        )?;
        report.conflicts = Library::inspect(root)?
            .sync_queue()?
            .iter()
            .filter(|i| i.conflict.is_some())
            .count();
        Ok(report)
    }
}
