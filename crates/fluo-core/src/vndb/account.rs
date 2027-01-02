//! VNDB account metadata in the C# profile. Token encryption stays in the
//! Windows layer. No bearer credential enters settings, SQLite or IPC results.
use super::BAD_RESPONSE;
use crate::{
    Error, Library, Result, Settings,
    settings::{TOKEN_LIMIT, TokenUpdate, read_vndb_token, replace},
};
use rusqlite::params;
use serde_json::{Value, json};
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const ABSENT: &str = "Подключите аккаунт VNDB заново";
pub const OTHER: &str = "Токен принадлежит другому аккаунту. Перед сменой аккаунта удалите прежнюю привязку в настройках.";
pub const PERMISSIONS: &str =
    "Откройте настройки VNDB и создайте токен с правами listread и listwrite.";

pub struct Identity {
    id: String,
    username: String,
}
impl Identity {
    pub fn parse(doc: &Value) -> Result<Self> {
        let id = doc["id"]
            .as_str()
            .filter(|s| user_id(s))
            .ok_or(Error::Invalid(BAD_RESPONSE))?;
        let username = doc["username"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
            .ok_or(Error::Invalid(BAD_RESPONSE))?;
        let rights = doc["permissions"]
            .as_array()
            .ok_or(Error::Invalid(PERMISSIONS))?;
        if !["listread", "listwrite"]
            .iter()
            .all(|p| rights.iter().any(|r| r == p))
        {
            return Err(Error::Invalid(PERMISSIONS));
        }
        Ok(Self {
            id: id.into(),
            username: username.into(),
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
}
pub fn user_id(s: &str) -> bool {
    s.strip_prefix('u').is_some_and(|id| {
        (1..=15).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_digit())
            && !id.starts_with('0')
    })
}

pub fn load_blob(root: &Path) -> Result<Vec<u8>> {
    read_vndb_token(root)?
        .filter(|blob| !blob.is_empty())
        .ok_or(Error::Invalid(ABSENT))
}

pub fn status(root: &Path) -> Result<Value> {
    let settings = Settings::load(root)?;
    let playtime = settings.sync_playtime(root);
    let s = settings.0;
    let id = s["VndbUserId"].as_str().filter(|s| user_id(s));
    let stored = id.is_some() && load_blob(root).is_ok();
    let invalid = s["VndbTokenInvalid"] == true;
    let has = |p: &str| {
        stored
            && !invalid
            && s["VndbPermissions"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == p))
    };
    Ok(
        json!({"id":id,"username":s["VndbUsername"].as_str(),"stored":stored,"invalid":invalid,
        "read":has("listread"),"write":has("listwrite"),"checked":s["VndbTokenCheckedUtc"].as_str(),
        "playtime":playtime,"initial":s["VndbInitialSyncDone"]==true,"lastSync":s["VndbLastSyncUtc"].as_str(),
        "lastCheck":s["VndbLastCheckUtc"].as_str()}),
    )
}

pub(crate) fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("current time in RFC3339 range")
}
fn clear(s: &mut Value) {
    for k in [
        "VndbUserId",
        "VndbUsername",
        "VndbConnectedUtc",
        "VndbTokenCheckedUtc",
        "VndbLastSyncUtc",
        "VndbLastCheckUtc",
    ] {
        s[k] = Value::Null;
    }
    for k in [
        "VndbInitialSyncDone",
        "VndbSyncEnabled",
        "VndbPlaytimeConsent",
        "VndbPlaytimeInNotes",
    ] {
        s[k] = json!(false);
    }
}
fn update(s: &mut Value, who: &Identity) {
    s["VndbUserId"] = json!(who.id);
    s["VndbUsername"] = json!(who.username);
    s["VndbPermissions"] = json!(["listread", "listwrite"]);
    s["VndbTokenCheckedUtc"] = json!(now());
    s["VndbTokenInvalid"] = json!(false);
}

fn save(
    root: &Path,
    settings: &mut Settings,
    operation: &str,
    reset: bool,
    token: TokenUpdate<'_>,
) -> Result<()> {
    let mut db = Library::open(root)?;
    let tx = db.0.transaction()?;
    if reset {
        tx.execute("DELETE FROM vndb_sync_state", [])?;
    }
    tx.execute(
        "INSERT INTO vndb_sync_log(time_utc,operation,result) VALUES(?1,?2,?3)",
        params![
            now(),
            operation,
            if settings.0["VndbTokenInvalid"] == true {
                "error"
            } else {
                "ok"
            }
        ],
    )?;
    tx.execute("DELETE FROM vndb_sync_log WHERE id <= (SELECT id FROM vndb_sync_log ORDER BY id DESC LIMIT 1 OFFSET 2000)",[])?;
    settings.commit_account(root, tx, token)
}

pub fn remember(root: &Path, who: &Identity, protected: &[u8]) -> Result<()> {
    if protected.is_empty() || protected.len() as u64 > TOKEN_LIMIT {
        return Err(Error::Invalid(ABSENT));
    }
    let mut s = Settings::load(root)?;
    let prev = s.0["VndbUserId"].as_str();
    if prev.is_some_and(|id| id != who.id) {
        return Err(Error::Invalid(OTHER));
    }
    let new = prev.is_none();
    if new {
        clear(&mut s.0)
    }
    update(&mut s.0, who);
    s.0["VndbConnectedUtc"] = s.0["VndbTokenCheckedUtc"].clone();
    super::sync::automatic::revoke(root)?;
    s.0["VndbSyncEnabled"] = json!(false);
    save(root, &mut s, "connect", new, TokenUpdate::Store(protected))
}

pub fn checked(root: &Path, who: Option<&Identity>) -> Result<()> {
    let mut s = Settings::load(root)?;
    if let Some(who) = who {
        if s.0["VndbUserId"] != who.id {
            return Err(Error::Invalid(OTHER));
        }
        update(&mut s.0, who);
    } else {
        super::sync::automatic::revoke(root)?;
        s.0["VndbSyncEnabled"] = json!(false);
        s.0["VndbTokenCheckedUtc"] = json!(now());
        s.0["VndbPermissions"] = json!([]);
        s.0["VndbTokenInvalid"] = json!(true);
    }
    save(root, &mut s, "authinfo", false, TokenUpdate::Keep)
}

pub fn disconnect(root: &Path, forget: bool) -> Result<()> {
    let mut s = Settings::load(root)?;
    s.0["VndbPermissions"] = json!([]);
    s.0["VndbTokenInvalid"] = json!(false);
    replace(root, "sync-time-local.json", b"")?;
    super::sync::automatic::revoke(root)?;
    s.0["VndbSyncEnabled"] = json!(false);
    s.0["VndbPlaytimeInNotes"] = json!(false);
    s.0["VndbPlaytimeConsent"] = json!(false);
    if forget {
        clear(&mut s.0)
    }
    save(
        root,
        &mut s,
        if forget { "forget" } else { "disconnect" },
        forget,
        TokenUpdate::Remove,
    )
}
