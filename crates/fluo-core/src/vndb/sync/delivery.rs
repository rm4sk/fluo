//! Outbound queue. Re-read the exact remote record before each PATCH.
//! A successful but unacknowledged request is safe to retry: on the next read
//! an identical server value is recognised without resending the edit.
use super::{Field, Queued, fetch, games, review::log};
use crate::{
    Error, Library, Result, Settings,
    vndb::account::{self, now},
};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

const STALE: &str = "Очередь или аккаунт изменились. Проверьте значения ещё раз.";
const FAILED: &str = "Изменения не подтверждены VNDB. Повторите отправку после проверки.";
#[derive(Default, Serialize)]
pub struct Delivery {
    pub sent: usize,
    pub matched: usize,
    pub skipped: usize,
    pub conflicts: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub reason: Option<&'static str>,
}

fn append(body: &mut Value, row: &Queued) -> Result<()> {
    let value = &row.local;
    match row.field {
        Field::Status if value.is_empty() => body["labels_unset"] = json!([1, 2, 3, 4]),
        Field::Status => {
            let selected = value
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=4).contains(n))
                .ok_or(Error::Invalid(STALE))?;
            body["labels_set"] = json!([selected]);
            let unset = (1..=4)
                .filter(|n| {
                    *n != selected
                        && (row.remote.is_empty()
                            || row.remote.split(',').any(|l| l == n.to_string()))
                })
                .collect::<Vec<_>>();
            if !unset.is_empty() {
                body["labels_unset"] = json!(unset)
            }
        }
        Field::Vote if value.is_empty() => body["vote"] = Value::Null,
        Field::Vote => {
            body["vote"] = json!(
                value
                    .parse::<u8>()
                    .ok()
                    .filter(|v| (10..=100).contains(v))
                    .ok_or(Error::Invalid(STALE))?
            )
        }
        Field::Notes if value.is_empty() => body["notes"] = Value::Null,
        Field::Notes => body["notes"] = json!(value),
    }
    Ok(())
}
fn active(root: &Path, user: &str) -> Result<()> {
    let status = account::status(root)?;
    if status["id"] != user || status["write"] != true || status["initial"] != true {
        return Err(Error::Invalid(STALE));
    }
    Ok(())
}
fn confirm(conn: &Connection, row: &Queued) -> Result<()> {
    conn.execute("UPDATE vndb_sync_state SET pending=0,server_known=1,server_value=local_value,
        synced_utc=?1,last_error=NULL,attempts=0,conflict_value=NULL,conflict_kind=NULL
        WHERE game_id=?2 AND field=?3 AND vndb_id=?4 AND local_value=?5 AND pending=1 AND conflict_kind IS NULL",
        params![now(),row.game,row.field.name(),row.vn,row.local])?;
    Ok(())
}
fn defer(db: &mut Library, items: &[&Queued], err: &Error, report: &mut Delivery) -> Result<()> {
    let reason = match err {
        Error::Invalid(label) => *label,
        _ => FAILED,
    };
    let tx = db.0.transaction()?;
    for row in items {
        tx.execute("UPDATE vndb_sync_state SET last_error=?1,attempts=attempts+1 WHERE game_id=?2 AND field=?3
          AND vndb_id=?4 AND pending=1 AND local_value=?5 AND conflict_kind IS NULL",
          params![reason,row.game,row.field.name(),row.vn,row.local])?;
    }
    let target = items
        .first()
        .filter(|first| {
            items
                .iter()
                .all(|i| i.game == first.game && i.vn == first.vn)
        })
        .map(|first| (first.game, first.vn.as_str()));
    log(&tx, target, "patch", "error", reason)?;
    tx.commit()?;
    report.failed += items.len();
    report.reason = Some(reason);
    Ok(())
}

pub fn dispatch(
    root: &Path,
    user: &str,
    approved: &[Queued],
    query: impl FnMut(&Value) -> Result<Value>,
    patch: impl FnMut(&str, &Value) -> Result<()>,
    cancelled: impl Fn() -> bool,
) -> Result<Delivery> {
    active(root, user)?;
    if Library::inspect(root)?.sync_queue()? != approved {
        return Err(Error::Invalid(STALE));
    }
    dispatch_selected(root, user, approved, query, patch, cancelled)
}

pub(super) fn dispatch_selected(
    root: &Path,
    user: &str,
    approved: &[Queued],
    mut query: impl FnMut(&Value) -> Result<Value>,
    mut patch: impl FnMut(&str, &Value) -> Result<()>,
    cancelled: impl Fn() -> bool,
) -> Result<Delivery> {
    let mut db = Library::open(root)?;
    let mut report = Delivery::default();
    let mut groups = BTreeMap::new();
    for row in approved
        .iter()
        .filter(|i| i.pending && i.conflict.is_none() && i.known)
    {
        super::check_id(&row.vn)?;
        groups
            .entry(row.vn.as_str())
            .or_insert_with(Vec::new)
            .push(row);
    }
    for (vn, items) in groups {
        if cancelled() {
            report.cancelled = true;
            break;
        }
        active(root, user)?;
        let list = fetch(user, Some(&[vn.to_owned()]), |body| {
            if cancelled() {
                return Err(Error::Invalid(STALE));
            }
            query(body)
        });
        if cancelled() {
            report.cancelled = true;
            break;
        }
        active(root, user)?;
        let list = match list {
            Err(e) => {
                defer(&mut db, &items, &e, &mut report)?;
                break;
            }
            Ok(v) => v,
        };
        let current = db.sync_queue()?;
        let rows = games(&db.0)?;
        let mut linked = rows.iter().filter(|g| g.vn.as_deref() == Some(vn));
        let Some(g) = linked.next() else {
            report.skipped += items.len();
            continue;
        };
        if linked.next().is_some() || removed(&db.0, g.id)? {
            report.skipped += items.len();
            continue;
        }
        let playtime = Settings::load(root)?.sync_playtime(root);
        let mut body = json!({});
        let mut outgoing = Vec::new();
        let tx = db.0.transaction()?;
        for row in items {
            if row.game != g.id
                || !current.contains(row)
                || g.value(row.field, playtime) != row.local
            {
                report.skipped += 1;
                continue;
            }
            let remote = list
                .get(vn)
                .map(|entry| entry.value(row.field))
                .unwrap_or_default();
            if remote == row.local {
                confirm(&tx, row)?;
                report.matched += 1;
            } else if row.remote != remote {
                tx.execute("UPDATE vndb_sync_state SET pending=0,conflict_kind='conflict',conflict_value=?1,last_error=NULL
                  WHERE game_id=?2 AND field=?3 AND vndb_id=?4",params![remote,g.id,row.field.name(),vn])?;
                report.conflicts += 1;
            } else {
                append(&mut body, row)?;
                outgoing.push(row);
            }
        }
        tx.commit()?;
        if outgoing.is_empty() {
            continue;
        }
        if cancelled() {
            report.cancelled = true;
            break;
        }
        let result = patch(vn, &body);
        if cancelled() {
            report.cancelled = true;
            break;
        }
        active(root, user)?;
        if let Err(e) = result {
            defer(&mut db, &outgoing, &e, &mut report)?;
            break;
        }
        let tx = db.0.transaction()?;
        for row in outgoing {
            confirm(&tx, row)?;
            report.sent += 1;
        }
        log(
            &tx,
            Some((g.id, vn)),
            if list.contains_key(vn) {
                "patch"
            } else {
                "add+patch"
            },
            "ok",
            "VNDB подтвердила изменения",
        )?;
        tx.commit()?;
    }
    if !report.cancelled && report.reason.is_none() && report.sent + report.matched > 0 {
        let mut settings = Settings::load(root)?;
        settings.0["VndbLastSyncUtc"] = json!(now());
        settings.save(root)?;
    }
    Ok(report)
}
/// Called after transport throttling, immediately before sending. Rebuild only
/// the selected fields from the original approval and current game values.
pub fn check_patch(
    root: &Path,
    user: &str,
    approved: &[Queued],
    vn: &str,
    body: &Value,
) -> Result<()> {
    active(root, user)?;
    super::check_id(vn)?;
    let db = Library::inspect(root)?;
    let rows = games(&db.0)?;
    let mut linked = rows.iter().filter(|g| g.vn.as_deref() == Some(vn));
    let game = linked.next().ok_or(Error::Invalid(STALE))?;
    if linked.next().is_some() || removed(&db.0, game.id)? {
        return Err(Error::Invalid(STALE));
    }
    let playtime = Settings::load(root)?.sync_playtime(root);
    let current = db.sync_queue()?;
    let mut expected = json!({});
    for item in approved
        .iter()
        .filter(|i| i.vn == vn && i.game == game.id && i.pending && i.known && i.conflict.is_none())
    {
        let included = match item.field {
            Field::Status => body.get("labels_set").is_some() || body.get("labels_unset").is_some(),
            field => body.get(field.name()).is_some(),
        };
        if !included {
            continue;
        }
        if !current.contains(item) || game.value(item.field, playtime) != item.local {
            return Err(Error::Invalid(STALE));
        }
        append(&mut expected, item)?;
    }
    if &expected != body || expected == json!({}) {
        return Err(Error::Invalid(STALE));
    }
    Ok(())
}
fn removed(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM vndb_sync_state WHERE game_id=?1 AND field='entry' AND local_value='removed')",[id],|r|r.get(0))?)
}
