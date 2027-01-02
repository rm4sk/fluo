//! Apply a locally cached review. The UI can select directions but cannot
//! provide replacement values, paths or arbitrary rows.
use super::{ALL, Field, Plan, games, status_from_server, strip_time};
use crate::{
    Error, Library, Result, Settings,
    backup::linked,
    settings::replace,
    vndb::account::{self, now},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

const CONSENT: &str = "sync-time-local.json";
pub(super) const STALE: &str = "Профиль или библиотека изменились. Повторите сравнение с VNDB.";
pub(super) const DUPLICATE: &str =
    "К одной записи VNDB привязано несколько игр. Для отправки оставьте одну привязку.";
const FILE: &str = "Не удалось создать копию базы перед синхронизацией";
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Later,
    Local,
    Server,
}
#[derive(Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SyncReset {
    Resume,
    Recheck,
}
#[derive(Serialize, Default)]
pub struct Applied {
    pub imported: usize,
    pub queued: usize,
    pub held: usize,
}
#[derive(Serialize, Clone, Debug, Eq, PartialEq)]
pub struct Queued {
    pub game: i64,
    pub vn: String,
    pub title: String,
    pub field: Field,
    pub local: String,
    pub remote: String,
    pub pending: bool,
    pub known: bool,
    pub conflict: Option<String>,
    pub error: Option<String>,
    pub attempts: i64,
}

impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Vote => "vote",
            Self::Notes => "notes",
        }
    }
    pub(super) fn from_name(name: &str) -> Result<Self> {
        ALL.into_iter()
            .find(|f| f.name() == name)
            .ok_or(Error::Invalid(STALE))
    }
}
impl Settings {
    pub fn sync_playtime(&self, root: &Path) -> bool {
        let file = root.join(CONSENT);
        let id = self.0["VndbUserId"]
            .as_str()
            .filter(|id| account::user_id(id));
        self.0["VndbPlaytimeInNotes"] == true
            && self.0["VndbPlaytimeConsent"] == true
            && id.is_some()
            && self.0["VndbTokenInvalid"] != true
            && root.join("vndb_token.dat").is_file()
            && linked(&file).is_ok_and(|link| !link)
            && file.metadata().is_ok_and(|m| m.is_file() && m.len() <= 32)
            && fs::read_to_string(file).ok().as_deref() == id
    }
    pub fn set_sync_playtime(&mut self, root: &Path, enabled: bool) -> Result<()> {
        let status = account::status(root)?;
        if enabled && status["write"] != true {
            return Err(Error::Invalid(STALE));
        }
        replace(root, CONSENT, b"")?;
        self.0["VndbPlaytimeInNotes"] = json!(enabled);
        self.0["VndbPlaytimeConsent"] = json!(enabled);
        self.save(root)?;
        if enabled {
            replace(
                root,
                CONSENT,
                status["id"]
                    .as_str()
                    .ok_or(Error::Invalid(STALE))?
                    .as_bytes(),
            )?;
        }
        Ok(())
    }
}
impl Library {
    /// Save only if the binding and the original note still match.
    /// A concurrent edit returns its text (including an empty note) for review.
    pub fn edit_vn_notes(
        &mut self,
        game: i64,
        vn: &str,
        expected: &str,
        text: &str,
    ) -> Result<Option<String>> {
        super::check_id(vn)?;
        if text.chars().count() > 10000 || text.contains('\0') {
            return Err(Error::Invalid("Сократите заметку VNDB до 10 000 символов"));
        }
        let note = (!text.trim().is_empty()).then(|| text.replace("\r\n", "\n"));
        if self.0.execute(
            "UPDATE games SET vndb_notes=?3
             WHERE id=?1 AND vndb_id=?2 AND COALESCE(vndb_notes,'')=?4",
            params![game, vn, note, expected],
        )? != 1
        {
            return self.vn_notes(game, vn).map(Some);
        }
        Ok(None)
    }
    pub fn vn_notes(&self, game: i64, vn: &str) -> Result<String> {
        super::check_id(vn)?;
        Ok(self.0.query_row(
            "SELECT COALESCE(vndb_notes,'') FROM games WHERE id=?1 AND vndb_id=?2",
            params![game, vn],
            |r| r.get(0),
        )?)
    }
    /// Only an explicit resume can clear a removal. A delayed recheck must
    /// never reactivate a game removed while the confirmation was visible.
    pub fn reset_vn_sync(&mut self, game: i64, vn: &str, mode: SyncReset) -> Result<()> {
        super::check_id(vn)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if mode == SyncReset::Resume
            && tx.execute(
                "DELETE FROM vndb_sync_state
             WHERE game_id=?1 AND vndb_id=?2 AND field='entry' AND local_value='removed'
               AND EXISTS(SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2)",
                params![game, vn],
            )? != 1
        {
            return Err(Error::Invalid(STALE));
        }
        let cleared = tx.execute(
            "DELETE FROM vndb_sync_state WHERE game_id=?1 AND vndb_id=?2
             AND field IN ('status','vote','notes')
             AND EXISTS(SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2)
             AND NOT EXISTS(SELECT 1 FROM vndb_sync_state e
                 WHERE e.game_id=?1 AND e.field='entry' AND e.local_value='removed')",
            params![game, vn],
        )?;
        if mode == SyncReset::Recheck && cleared == 0 {
            return Err(Error::Invalid(STALE));
        }
        tx.commit()?;
        Ok(())
    }

    /// Saved review state for a single binding. Values, credentials and error
    /// details are never selected. Read the binding and states in one snapshot.
    pub fn vn_sync_summary(&self, game: i64, vn: &str) -> Result<Value> {
        use time::{OffsetDateTime, format_description::well_known::Rfc3339};
        super::check_id(vn)?;
        let mut query = self.0.prepare(
            "SELECT s.field, s.synced_utc,
                CASE WHEN s.conflict_kind IS NOT NULL THEN 'conflict'
                     WHEN s.pending AND s.last_error IS NOT NULL THEN 'failed'
                     WHEN s.pending THEN 'pending'
                     WHEN s.server_known THEN 'synced'
                     ELSE 'unknown' END,
                (SELECT e.last_error IS ?3 FROM vndb_sync_state e
                 WHERE e.game_id=g.id AND e.field='entry' AND e.local_value='removed')
             FROM games g LEFT JOIN vndb_sync_state s
               ON s.game_id=g.id AND s.vndb_id=g.vndb_id AND s.field IN ('status','vote','notes')
             WHERE g.id=?1 AND g.vndb_id=?2",
        )?;
        let mut rows = query.query(params![game, vn, super::removal::UNCONFIRMED])?;
        let mut fields = json!({"status":"unknown","vote":"unknown","notes":"unknown"});
        let mut last = None;
        let mut found = false;
        while let Some(row) = rows.next()? {
            found = true;
            if let Some(uncertain) = row.get::<_, Option<bool>>(3)? {
                let mut summary = json!({"removed":true,"fields":{},"last":null});
                if uncertain {
                    summary["unconfirmed"] = json!(true);
                }
                return Ok(summary);
            }
            if let Some(name) = row.get::<_, Option<String>>(0)? {
                fields[name] = Value::String(row.get(2)?);
            }
            if let Some(raw) = row.get::<_, Option<String>>(1)?
                && let Ok(date) = OffsetDateTime::parse(&raw, &Rfc3339)
            {
                last = last.max(Some(date));
            }
        }
        if !found {
            return Err(Error::Invalid(STALE));
        }
        let last = last.and_then(|date| date.format(&Rfc3339).ok());
        Ok(json!({"removed":false,"fields":fields,"last":last}))
    }
    /// Old log messages and field descriptions may contain titles, note text
    /// or errors. Project only known actions and results for this binding.
    pub fn vn_sync_activity(&self, game: i64, vn: &str) -> Result<Vec<Value>> {
        use time::{OffsetDateTime, format_description::well_known::Rfc3339};
        super::check_id(vn)?;
        let mut query = self.0.prepare(
            "SELECT l.time_utc,l.operation,l.result='ok',
                    CASE WHEN l.fields IN ('status','vote','notes') THEN l.fields END
             FROM games g LEFT JOIN vndb_sync_log l
               ON l.game_id=g.id AND l.vndb_id=g.vndb_id
              AND l.operation IN ('patch','add+patch','import','resolve','delete')
              AND l.result IN ('ok','error','offline') AND typeof(l.time_utc)='text'
              AND length(l.time_utc)<=64
              AND l.id>coalesce((SELECT max(id) FROM vndb_sync_log
                                 WHERE operation IN ('connect','disconnect','forget')),0)
             WHERE g.id=?1 AND g.vndb_id=?2 ORDER BY l.id DESC",
        )?;
        let mut rows = query.query(params![game, vn])?;
        let mut events = Vec::new();
        let mut found = false;
        while let Some(row) = rows.next()? {
            found = true;
            let Some(raw) = row.get::<_, Option<String>>(0)? else {
                continue;
            };
            let Ok(date) = OffsetDateTime::parse(&raw, &Rfc3339) else {
                continue;
            };
            let Ok(time) = date.format(&Rfc3339) else {
                continue;
            };
            let action: String = row.get(1)?;
            let ok: bool = row.get(2)?;
            let mut item = json!({"time":time,"action":action,"ok":ok});
            if let Some(field) = row.get::<_, Option<String>>(3)? {
                item["field"] = Value::String(field);
            }
            events.push(item);
            if events.len() == 8 {
                break;
            }
        }
        if !found {
            return Err(Error::Invalid(STALE));
        }
        Ok(events)
    }

    pub fn sync_queue(&self) -> Result<Vec<Queued>> {
        let mut query=self.0.prepare("SELECT g.id,g.vndb_id,g.title,s.field,COALESCE(s.local_value,''),COALESCE(s.conflict_value,s.server_value,''),s.pending,s.conflict_kind,s.last_error,s.attempts,s.server_known
            FROM games g JOIN vndb_sync_state s ON s.game_id=g.id AND s.vndb_id=g.vndb_id
            WHERE (s.pending=1 OR s.conflict_kind IS NOT NULL) AND s.field IN ('status','vote','notes')
            AND NOT EXISTS(SELECT 1 FROM vndb_sync_state e
                WHERE e.game_id=g.id AND e.field='entry' AND e.local_value='removed')
            ORDER BY g.title,g.id,s.field")?;
        let mut items = Vec::new();
        let mut rows = query.query([])?;
        while let Some(r) = rows.next()? {
            items.push(Queued {
                game: r.get(0)?,
                vn: r.get(1)?,
                title: r.get(2)?,
                field: Field::from_name(&r.get::<_, String>(3)?)?,
                local: r.get(4)?,
                remote: r.get(5)?,
                pending: r.get(6)?,
                conflict: r.get(7)?,
                error: r.get(8)?,
                attempts: r.get(9)?,
                known: r.get(10)?,
            });
        }
        Ok(items)
    }
}
fn backup(root: &Path, conn: &Connection) -> Result<()> {
    let dir = root.join("Backups");
    fs::create_dir_all(&dir)?;
    if linked(&dir)? {
        return Err(Error::Invalid(FILE));
    }
    let file = tempfile::Builder::new()
        .prefix("library-before-vndb-")
        .suffix(".db")
        .tempfile_in(&dir)?;
    conn.backup(
        rusqlite::MAIN_DB,
        file.path(),
        rusqlite::backup::NO_PROGRESS,
    )?;
    file.as_file().sync_all()?;
    file.keep().map_err(|e| e.error)?;
    Ok(())
}
fn import(db: &Connection, id: i64, field: Field, current: i64, remote: &str) -> Result<()> {
    match field {
        Field::Status => db.execute(
            "UPDATE games SET status=?2 WHERE id=?1",
            params![id, status_from_server(remote, current)],
        )?,
        Field::Vote => db.execute(
            "UPDATE games SET user_rating=?2 WHERE id=?1",
            params![id, remote.parse::<u8>().ok().map(|n| f64::from(n) / 10.)],
        )?,
        Field::Notes => db.execute(
            "UPDATE games SET vndb_notes=NULLIF(?2,'') WHERE id=?1",
            params![id, strip_time(remote)],
        )?,
    };
    Ok(())
}

pub(super) fn log(
    db: &Connection,
    target: Option<(i64, &str)>,
    operation: &str,
    result: &str,
    message: &str,
) -> Result<()> {
    let (game, vn) = target.unzip();
    db.execute(
        "INSERT INTO vndb_sync_log(time_utc,game_id,vndb_id,operation,result,message) VALUES(?1,?2,?3,?4,?5,?6)",
        params![now(), game, vn, operation, result, message],
    )?;
    db.execute("DELETE FROM vndb_sync_log WHERE id <= (SELECT id FROM vndb_sync_log ORDER BY id DESC LIMIT 1 OFFSET 2000)",[])?;
    Ok(())
}

impl Plan {
    pub fn apply(&self, root: &Path, choices: &[Choice]) -> Result<Applied> {
        let status = account::status(root)?;
        let mut s = Settings::load(root)?;
        if self.items.len() != choices.len()
            || status["id"] != self.user
            || status["write"] != true
            || s.sync_playtime(root) != self.playtime
        {
            return Err(Error::Invalid(STALE));
        }
        let mut db = Library::open(root)?;
        if games(&db.0)? != self.rows {
            return Err(Error::Invalid(STALE));
        }
        let selected = self
            .items
            .iter()
            .zip(choices)
            .map(|(i, c)| ((i.game, i.field), (i, *c)))
            .collect::<HashMap<_, _>>();
        let mut seen = HashSet::new();
        let duplicate = self
            .rows
            .iter()
            .filter_map(|g| g.vn.as_deref())
            .filter(|vn| !seen.insert(*vn))
            .collect::<HashSet<_>>();
        if selected
            .values()
            .any(|(i, c)| *c == Choice::Local && duplicate.contains(i.vn.as_str()))
        {
            return Err(Error::Invalid(DUPLICATE));
        }
        backup(root, &db.0)?;
        let tx =
            db.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if games(&tx)? != self.rows {
            return Err(Error::Invalid(STALE));
        }
        let stamp = now();
        let mut summary = Applied::default();
        for g in &self.rows {
            if g.removed {
                continue;
            }
            let Some(vn) = &g.vn else { continue };
            for field in ALL {
                let local = g.value(field, self.playtime);
                let mut remote = local.as_str();
                let mut value = local.clone();
                let mut pending = false;
                let mut conflict = None;
                if let Some((item, choice)) = selected.get(&(g.id, field)) {
                    remote = &item.remote;
                    if !matches!(choice, Choice::Later) {
                        tx.execute(
                            "INSERT INTO vndb_sync_log(time_utc,game_id,vndb_id,operation,fields,result)
                             VALUES(?1,?2,?3,?4,?5,'ok')",
                            params![stamp,g.id,vn,if matches!(choice,Choice::Server){"import"}else{"resolve"},field.name()],
                        )?;
                    }
                    match choice {
                        Choice::Local => {
                            pending = true;
                            summary.queued += 1
                        }
                        Choice::Server => {
                            import(&tx, g.id, field, g.status, remote)?;
                            value = match field {
                                Field::Notes => strip_time(remote),
                                Field::Status => {
                                    super::label(status_from_server(remote, g.status)).into()
                                }
                                Field::Vote => remote.into(),
                            };
                            summary.imported += 1;
                        }
                        Choice::Later => {
                            conflict = Some(if local.is_empty() {
                                "incoming"
                            } else {
                                "conflict"
                            });
                            summary.held += 1
                        }
                    }
                }
                let synced = (!pending && conflict.is_none()).then_some(&stamp);
                tx.execute("INSERT OR REPLACE INTO vndb_sync_state
                     (game_id,field,vndb_id,local_value,server_value,server_known,local_modified_utc,synced_utc,pending,conflict_value,conflict_kind,last_error,attempts)
                     VALUES(?1,?2,?3,?4,?5,1,?6,?7,?8,?9,?10,NULL,0)",
                     params![g.id,field.name(),vn,value,remote,stamp,synced,pending,conflict.map(|_|remote),conflict])?;
            }
        }
        log(
            &tx,
            None,
            if status["initial"] == true {
                "resolve"
            } else {
                "initial"
            },
            "ok",
            &format!(
                "Принято {} · в очереди {} · отложено {}",
                summary.imported, summary.queued, summary.held
            ),
        )?;
        s.0["VndbInitialSyncDone"] = Value::Bool(true);
        s.0["VndbLastCheckUtc"] = json!(stamp);
        // A manual review must neither grant permission nor overwrite a local opt-in.
        s.0["VndbSyncEnabled"] = Value::Bool(super::automatic::load(root)?.enabled);
        s.commit_with(root, tx)?;
        Ok(summary)
    }
}
