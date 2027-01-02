//! Reviews and send confirmations are scoped to this running profile.
//! An IPC request can select directions but cannot provide server values or
//! submit a synthetic payload.
use super::{
    Client, REVOKED, Request, as_token, authenticated, authorization, authorize, client, pace,
    parse_response, send, stored,
};
use crate::{Preview, describe};
use fluo_core::{
    Error, Library, Result, Settings,
    vndb::{
        account, check_id,
        sync::{self, Applied, Choice, Delivery, Plan, Queued},
    },
};
use reqwest::{blocking::RequestBuilder, header::AUTHORIZATION};
use serde_json::Value;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tauri::State;
const EXPIRED: &str = "Сравнение устарело. Откройте список заново.";

#[derive(Default)]
pub struct Session {
    review: Mutex<Option<(String, Plan)>>,
    queue: Mutex<Option<Approval>>,
}
struct Approval {
    nonce: String,
    user: String,
    items: Vec<Queued>,
}
impl Session {
    pub(super) fn reviewing(&self) -> bool {
        self.review.lock().map_or(true, |v| v.is_some())
            || self
                .queue
                .lock()
                .map_or(true, |v| v.as_ref().is_some_and(|a| !a.items.is_empty()))
    }
    pub fn reset(&self) -> Result<()> {
        self.review
            .lock()
            .map_err(|_| Error::Invalid(EXPIRED))?
            .take();
        self.queue
            .lock()
            .map_err(|_| Error::Invalid(EXPIRED))?
            .take();
        Ok(())
    }
    pub(super) fn preview(&self, nonce: &str, plan: Plan) -> Result<Value> {
        let mut result = serde_json::to_value(&plan)?;
        result["nonce"] = Value::String(nonce.to_owned());
        *self.review.lock().map_err(|_| Error::Invalid(EXPIRED))? = Some((nonce.to_string(), plan));
        Ok(result)
    }
    fn apply(&self, root: &Path, nonce: &str, choices: &[Choice]) -> Result<Applied> {
        let mut held = self.review.lock().map_err(|_| Error::Invalid(EXPIRED))?;
        let plan = held
            .as_ref()
            .filter(|(token, _)| token == nonce)
            .ok_or(Error::Invalid(EXPIRED))?;
        let result = plan.1.apply(root, choices)?;
        held.take();
        self.queue
            .lock()
            .map_err(|_| Error::Invalid(EXPIRED))?
            .take();
        Ok(result)
    }
    fn queue(&self, root: &Path, nonce: &str) -> Result<Vec<Queued>> {
        let user = account::status(root)?["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let items = Library::inspect(root)?.sync_queue()?;
        *self.queue.lock().map_err(|_| Error::Invalid(EXPIRED))? = Some(Approval {
            nonce: nonce.to_string(),
            user,
            items: items.clone(),
        });
        Ok(items)
    }
    fn approved(&self, nonce: &str) -> Result<Approval> {
        let mut held = self.queue.lock().map_err(|_| Error::Invalid(EXPIRED))?;
        if !held.as_ref().is_some_and(|a| a.nonce == nonce) {
            return Err(Error::Invalid(EXPIRED));
        }
        held.take().ok_or(Error::Invalid(EXPIRED))
    }
}
#[tauri::command]
pub fn discard_vn_review(
    state: State<'_, Arc<Preview>>,
    nonce: String,
) -> std::result::Result<(), String> {
    let mut review = state.sync.review.lock().map_err(describe)?;
    if review.as_ref().is_some_and(|(key, _)| key == &nonce) {
        review.take();
    }
    let mut pending = state.sync.queue.lock().map_err(describe)?;
    if pending.as_ref().is_some_and(|a| a.nonce == nonce) {
        pending.take();
        state.auto_sync.wake();
    }
    Ok(())
}
#[tauri::command]
pub async fn apply_vn_review(
    state: State<'_, Arc<Preview>>,
    nonce: String,
    choices: Vec<Choice>,
) -> std::result::Result<Applied, String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.exclusive()?;
        let _job = owner.requests.begin("apply").map_err(describe)?;
        let result = owner
            .sync
            .apply(&owner.root, &nonce, &choices)
            .map_err(describe)?;
        owner.auto_sync.wake();
        Ok(result)
    })
    .await
    .map_err(describe)?
}
#[tauri::command]
pub fn vn_sync_queue(
    state: State<'_, Arc<Preview>>,
    nonce: String,
) -> std::result::Result<Vec<Queued>, String> {
    let _guard = state.read()?;
    state.sync.queue(&state.root, &nonce).map_err(describe)
}
#[tauri::command]
pub fn set_vn_playtime(
    state: State<'_, Arc<Preview>>,
    enabled: bool,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    let _job = state.requests.begin("consent").map_err(describe)?;
    state.sync.reset().map_err(describe)?;
    Settings::load(&state.root)
        .and_then(|mut s| s.set_sync_playtime(&state.root, enabled))
        .and_then(|_| account::status(&state.root))
        .map_err(describe)
}
#[tauri::command]
pub fn reset_vn_sync(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    mode: sync::SyncReset,
) -> std::result::Result<(), String> {
    let _guard = state.read()?;
    {
        let _job = state.requests.begin("reset-sync").map_err(describe)?;
        state.sync.reset().map_err(describe)?;
        Library::open(&state.root)
            .and_then(|mut db| db.reset_vn_sync(game, &vn, mode))
            .map_err(describe)?;
    }
    // The worker still requires an existing opt-in for this account.
    state.auto_sync.wake();
    Ok(())
}
#[tauri::command]
pub fn vn_sync_summary(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    Library::inspect(&state.root)
        .and_then(|db| db.vn_sync_summary(game, &vn))
        .map_err(describe)
}
#[tauri::command]
pub fn vn_sync_activity(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
) -> std::result::Result<Vec<Value>, String> {
    let _guard = state.read()?;
    Library::inspect(&state.root)
        .and_then(|db| db.vn_sync_activity(game, &vn))
        .map_err(describe)
}
#[tauri::command]
pub fn vn_notes(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
) -> std::result::Result<String, String> {
    let _guard = state.read()?;
    Library::inspect(&state.root)
        .and_then(|db| db.vn_notes(game, &vn))
        .map_err(describe)
}
#[tauri::command]
pub fn edit_vn_notes(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    expected: String,
    text: String,
) -> std::result::Result<Option<String>, String> {
    let _guard = state.read()?;
    let conflict = Library::open(&state.root)
        .and_then(|mut db| db.edit_vn_notes(game, &vn, &expected, &text))
        .map_err(describe)?;
    if conflict.is_none() {
        state.auto_sync.wake();
    }
    Ok(conflict)
}

pub(super) fn patch_request(
    http: &Client,
    secret: &str,
    vn: &str,
    body: &Value,
) -> Result<RequestBuilder> {
    check_id(vn)?;
    Ok(http
        .patch(format!("https://api.vndb.org/kana/ulist/{vn}"))
        .header(AUTHORIZATION, authorization(secret)?)
        .json(body))
}

fn submit(root: &Path, task: &Request, approval: Approval, http: &Client) -> Result<Delivery> {
    let bytes = stored(root)?;
    let secret = as_token(&bytes)?;
    let status = authorize(root, task, None, |saved| {
        if saved != secret {
            return Err(Error::Invalid(EXPIRED));
        }
        send(task, authenticated(http, secret, "authinfo", None)?)
    })?;
    if status["id"] != approval.user {
        return Err(Error::Invalid(EXPIRED));
    }
    let report = sync::dispatch(
        root,
        &approval.user,
        &approval.items,
        |query| send(task, authenticated(http, secret, "ulist", Some(query))?),
        |vn, body| {
            pace(|| task.cancelled())?;
            task.commit(|| sync::check_patch(root, &approval.user, &approval.items, vn, body))?;
            parse_response(patch_request(http, secret, vn, body)?, true).map(|_| ())
        },
        || task.cancelled(),
    )?;
    if report.reason == Some(REVOKED) {
        task.commit(|| account::checked(root, None))?;
    }
    Ok(report)
}

#[tauri::command]
pub async fn send_vn_queue(
    state: State<'_, Arc<Preview>>,
    nonce: String,
    token: String,
) -> std::result::Result<Delivery, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let approval = owner.sync.approved(&nonce).map_err(describe)?;
        submit(&owner.root, &task, approval, &client().map_err(describe)?).map_err(describe)
    })
    .await
    .map_err(describe)?
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_a_current_review_token_can_apply_the_snapshot_once() {
        let d = tempfile::tempdir().unwrap();
        let owner = Preview::open(d.path().join("Review")).unwrap();
        let r = &owner.root;
        let mut db = Library::open(r).unwrap();
        let id = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let meta =
            fluo_core::vndb::metadata("v1", &json!({"results":[{"id":"v1","title":"Demo"}]}), None)
                .unwrap();
        db.link_vn(id, None, "v1", "keep", Some(meta)).unwrap();
        let who = account::Identity::parse(
            &json!({"id":"u52","username":"Sample","permissions":["listread","listwrite"]}),
        )
        .unwrap();
        account::remember(r, &who, b"opaque").unwrap();
        let list = sync::fetch("u52", None, |_| {
            Ok(json!({"more":false,"results":[{"id":"v1","vote":85,"labels":[]}]}))
        })
        .unwrap();
        let plan = db.compare_list("u52", &list, false).unwrap();
        owner.sync.preview("nonce", plan).unwrap();
        assert!(owner.sync.apply(r, "stale", &[Choice::Server]).is_err());
        assert_eq!(
            owner
                .sync
                .apply(r, "nonce", &[Choice::Local])
                .unwrap()
                .queued,
            1
        );
        assert!(owner.sync.apply(r, "nonce", &[Choice::Server]).is_err());
        let approved = owner.sync.queue(r, "approved").unwrap();
        assert_eq!(approved.len(), 1);
        assert!(owner.sync.approved("other").is_err());
        owner.sync.reset().unwrap();
        assert!(owner.sync.approved("approved").is_err());
    }
    #[test]
    fn patch_uses_a_checked_id_and_does_not_send_a_body_in_the_url() {
        let http = super::super::client().unwrap();
        let payload = json!({"notes":"test-only"});
        let invalid = patch_request(&http, "test-fixture-only", "v1?x=3", &payload);
        assert!(invalid.is_err());
        let req = patch_request(&http, "test-fixture-only", "v234", &payload)
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.url().as_str(), "https://api.vndb.org/kana/ulist/v234");
        assert!(req.headers()[reqwest::header::AUTHORIZATION].is_sensitive());
        assert_eq!(req.method(), reqwest::Method::PATCH);
        assert_eq!(
            serde_json::from_slice::<Value>(req.body().unwrap().as_bytes().unwrap()).unwrap(),
            payload
        );
    }
}
