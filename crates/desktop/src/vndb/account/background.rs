//! A single worker owns automatic delivery. Foreground operations and profile
//! replacement share its request slot and profile lock.
use super::{
    CANCELLED, REVOKED, Request, as_token, authenticated, authorize, client, pace, parse_response,
    review, send, stored,
};
use crate::{Preview, describe};
use fluo_core::{
    Error, Result,
    vndb::{
        account,
        sync::{
            self, Delivery,
            automatic::{self, Job, Prefs, Trigger},
        },
    },
};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc, Mutex, Weak,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};
use tauri::State;
const KEY: &str = "background-sync";
const RETRY: Duration = Duration::from_secs(120);
const NORMAL: Duration = Duration::from_secs(60);
const DEBOUNCE: Duration = Duration::from_secs(3);

fn execute(
    root: &Path,
    task: &Request,
    job: &Job,
    mut query: impl FnMut(&str, &str, Option<&Value>) -> Result<Value>,
    mut patch: impl FnMut(&str, &str, &Value) -> Result<()>,
    wait: impl Fn() -> Result<()>,
) -> Result<Delivery> {
    job.check(root)?;
    let bytes = stored(root)?;
    let secret = as_token(&bytes)?;
    let status = authorize(root, task, None, |saved| {
        if saved != secret {
            return Err(Error::Invalid(CANCELLED));
        }
        query(secret, "authinfo", None)
    })?;
    if status["id"] != job.user {
        return Err(Error::Invalid(CANCELLED));
    }
    let report = job.run(
        root,
        |body| query(secret, "ulist", Some(body)),
        |vn, body, items| {
            wait()?;
            task.commit(|| {
                job.check(root)?;
                sync::check_patch(root, &job.user, items, vn, body)
            })?;
            patch(secret, vn, body)
        },
        || task.cancelled(),
    );
    if matches!(&report, Err(Error::Invalid(REVOKED)))
        || report.as_ref().is_ok_and(|r| r.reason == Some(REVOKED))
    {
        task.commit(|| account::checked(root, None))?;
    }
    report
}

struct Worker {
    wake: SyncSender<()>,
    done: Receiver<()>,
}

#[derive(Default)]
pub struct Hub {
    worker: Mutex<Option<Worker>>,
    status: Mutex<String>,
}
impl Hub {
    pub fn start(&self, owner: Weak<Preview>) -> std::io::Result<()> {
        let (wake, rx) = sync_channel(1);
        let (tx, done) = sync_channel(1);
        thread::Builder::new()
            .name("fluo-vndb".into())
            .spawn(move || {
                worker(owner, rx);
                let _ = tx.send(());
            })?;
        *self.worker.lock().unwrap_or_else(|e| e.into_inner()) = Some(Worker { wake, done });
        Ok(())
    }
    pub fn wake(&self) {
        if let Ok(guard) = self.worker.lock()
            && let Some(w) = guard.as_ref()
        {
            let _ = w.wake.try_send(());
        }
    }
    pub fn stop(&self, owner: &Preview) {
        let Some(w) = self.worker.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        let flush = automatic::load(&owner.root).is_ok_and(|p| p.enabled && p.exit);
        if !flush {
            owner.requests.cancel(KEY);
        }
        drop(w.wake);
        // Never hold the window open indefinitely when the network is down.
        let limit = if flush {
            Duration::from_secs(8)
        } else {
            Duration::from_millis(100)
        };
        if w.done.recv_timeout(limit).is_err() {
            owner.requests.cancel(KEY);
        }
    }
    pub fn reset(&self) {
        self.report(String::new());
        self.wake();
    }
    fn report(&self, msg: String) {
        if let Ok(mut status) = self.status.lock() {
            *status = msg;
        }
    }
}

fn worker(owner: Weak<Preview>, rx: Receiver<()>) {
    let mut next = Some(DEBOUNCE);
    let mut trigger = Trigger::Startup;
    loop {
        let signal = match next {
            Some(delay) => rx.recv_timeout(delay),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match signal {
            Ok(()) => {
                next = Some(DEBOUNCE);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => trigger = Trigger::Exit,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(app) = owner.upgrade() else { break };
        next = match cycle(&app, trigger) {
            Ok(delay) => delay,
            Err(_) => {
                app.auto_sync
                    .report("Сверка не завершена. Повторим через две минуты.".into());
                Some(RETRY)
            }
        };
        if trigger == Trigger::Exit {
            break;
        }
        if next != Some(DEBOUNCE) {
            trigger = Trigger::Tick;
        }
    }
}

fn cycle(owner: &Preview, trigger: Trigger) -> Result<Option<Duration>> {
    let Ok(_guard) = owner.read() else {
        return Ok(Some(DEBOUNCE));
    };
    let root = &owner.root;
    let prefs = automatic::load(root)?;
    if !prefs.enabled || (trigger == Trigger::Exit && !prefs.exit) {
        return Ok(None);
    }
    if owner.sync.reviewing() {
        return Ok(Some(DEBOUNCE));
    }
    let Ok(task) = owner.requests.begin(KEY) else {
        return Ok(Some(DEBOUNCE));
    };
    let Some(job) = automatic::plan(root, trigger)? else {
        return Ok(Some(NORMAL));
    };
    owner.auto_sync.report("Сверяем список с VNDB…".into());
    let http = client()?;
    let result = execute(
        root,
        &task,
        &job,
        |secret, route, body| send(&task, authenticated(&http, secret, route, body)?),
        |secret, vn, body| {
            parse_response(review::patch_request(&http, secret, vn, body)?, true).map(|_| ())
        },
        || pace(|| task.cancelled()),
    );
    if task.cancelled() {
        return Ok(Some(DEBOUNCE));
    }
    let report = result?;
    if report.failed > 0 {
        owner
            .auto_sync
            .report("Не удалось отправить часть изменений. Проверьте очередь.".into());
        return Ok(Some(RETRY));
    }
    owner.auto_sync.report(format!(
        "Отправлено полей — {} · Требуют решения — {}",
        report.sent, report.conflicts
    ));
    Ok(Some(NORMAL))
}

fn snapshot(owner: &Preview) -> Result<Value> {
    let s = account::status(&owner.root)?;
    let status = owner
        .auto_sync
        .status
        .lock()
        .map_err(|_| Error::Invalid(CANCELLED))?;
    Ok(json!({"prefs":automatic::load(&owner.root)?,"lastCheck":s["lastCheck"],"message":*status}))
}
#[tauri::command]
pub fn vn_automatic(state: State<'_, Arc<Preview>>) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    snapshot(&state).map_err(describe)
}
#[tauri::command]
pub fn set_vn_automatic(
    state: State<'_, Arc<Preview>>,
    user: String,
    prefs: Prefs,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    state.requests.cancel(KEY);
    let _task = state.requests.begin("configure-sync").map_err(describe)?;
    automatic::save(&state.root, &user, &prefs).map_err(describe)?;
    state.auto_sync.reset();
    snapshot(&state).map_err(describe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluo_core::{
        Library,
        vndb::{
            self,
            sync::{Choice, automatic::Prefs},
        },
    };
    use serde_json::json;
    use tempfile::tempdir;
    fn user() -> Value {
        json!({"id":"u41","username":"Demo","permissions":["listread","listwrite"]})
    }
    fn prefs() -> Prefs {
        Prefs {
            enabled: true,
            status: true,
            vote: true,
            notes: false,
            startup: true,
            exit: true,
            minutes: 30,
        }
    }
    fn profile() -> (tempfile::TempDir, Preview) {
        let dir = tempdir().unwrap();
        let owner = Preview::open(dir.path().join("Data")).unwrap();
        let r = &owner.root;
        let mut db = Library::open(r).unwrap();
        let id = db.add_game("Test", r"Z:\Fake", "test.exe").unwrap();
        let meta =
            vndb::metadata("v1", &json!({"results":[{"id":"v1","title":"Test"}]}), None).unwrap();
        db.link_vn(id, None, "v1", "keep", Some(meta)).unwrap();
        let task = owner.requests.begin("fixture").unwrap();
        authorize(r, &task, Some("test-fixture-only"), |_| Ok(user())).unwrap();
        let list = sync::fetch("u41", None, |_| {
            Ok(json!({"more":false,"results":[{"id":"v1","labels":[],"vote":80}]}))
        })
        .unwrap();
        let plan = db.compare_list("u41", &list, false).unwrap();
        plan.apply(r, &[Choice::Local]).unwrap();
        automatic::save(r, "u41", &prefs()).unwrap();
        (dir, owner)
    }
    #[test]
    fn auto_transport_revalidates_identity_and_selected_fields_on_a_private_profile() {
        let (_d, owner) = profile();
        let r = &owner.root;
        let task = owner.requests.begin(KEY).unwrap();
        let plan = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
        let mut routes = vec![];
        let result = execute(
            r,
            &task,
            &plan,
            |key, route, body| {
                assert_eq!(key, "test-fixture-only");
                routes.push(route.to_string());
                if route == "authinfo" {
                    return Ok(user());
                }
                assert_eq!(body.unwrap()["user"], "u41");
                Ok(json!({"more":false,"results":[{"id":"v1","labels":[],"vote":80}]}))
            },
            |_, vn, body| {
                assert_eq!(vn, "v1");
                assert_eq!(*body, json!({"vote":null}));
                Ok(())
            },
            || Ok(()),
        )
        .unwrap();
        assert_eq!(routes, ["authinfo", "ulist", "ulist"]);
        assert_eq!(result.sent, 1);
        assert!(
            Library::inspect(r)
                .unwrap()
                .sync_queue()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn cancelling_while_rate_limited_prevents_the_write() {
        let (_d, owner) = profile();
        let r = &owner.root;
        let task = owner.requests.begin(KEY).unwrap();
        let plan = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
        let result = execute(
            r,
            &task,
            &plan,
            |_, route, _| {
                if route == "authinfo" {
                    return Ok(user());
                }
                Ok(json!({"more":false,"results":[{"id":"v1","labels":[],"vote":80}]}))
            },
            |_, _, _| panic!("cancelled"),
            || {
                owner.requests.cancel(KEY);
                Ok(())
            },
        )
        .unwrap();
        assert!(result.cancelled);
        assert_eq!(Library::inspect(r).unwrap().sync_queue().unwrap().len(), 1);
    }
    #[test]
    fn wrong_account_stops_before_reading_any_list() {
        let (_d, owner) = profile();
        let r = &owner.root;
        let task = owner.requests.begin(KEY).unwrap();
        let plan = automatic::plan(r, Trigger::Tick).unwrap().unwrap();
        let result = execute(
            r,
            &task,
            &plan,
            |_, route, _| {
                assert_eq!(route, "authinfo");
                let mut other = user();
                other["id"] = json!("u999");
                Ok(other)
            },
            |_, _, _| panic!("wrong user"),
            || Ok(()),
        );
        assert!(result.is_err());
        assert!(!automatic::load(r).unwrap().enabled);
    }
    #[test]
    fn exit_without_user_consent_never_starts_a_request_or_stalls_the_window() {
        let dir = tempdir().unwrap();
        let owner = Arc::new(Preview::open(dir.path().join("Data")).unwrap());
        let manual = owner.requests.begin("manual").unwrap();
        owner.auto_sync.start(Arc::downgrade(&owner)).unwrap();
        owner.auto_sync.wake();
        owner.auto_sync.stop(&owner);
        assert!(!manual.cancelled());
        assert!(!owner.root.join("sync-local.json").exists());
    }
}
