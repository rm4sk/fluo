//! Sequential VNDB maintenance. Jobs and paths remain inside Rust, only
//! aggregated progress and identifiers are exposed to the webview.
use super::{CANCELLED, LIMIT, OFFLINE, Request, Requests, client, download, media};
use crate::{Preview, describe};
use fluo_core::{
    Error, Library, Result, Settings, VnArt, VndbPrefs,
    vndb::maintenance::{Decision, Job, Scope, recognize},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tauri::{State, ipc::Channel};
use time::OffsetDateTime;

const PAUSED: &str = "В очереди есть отложенные записи. Повторите их или очистите очередь.";
const SKIP: &str = "Карточка изменилась";
#[derive(Default)]
pub struct Queue {
    requests: Requests,
    deferred: Mutex<Option<Batch>>,
}

struct Batch {
    prefs: VndbPrefs,
    jobs: VecDeque<Job>,
    auto: bool,
}

impl Queue {
    pub fn reset(&self) -> Result<()> {
        let mut active = self
            .requests
            .0
            .lock()
            .map_err(|_| Error::Invalid(CANCELLED))?;
        active.take();
        self.deferred
            .lock()
            .map_err(|_| Error::Invalid(CANCELLED))?
            .take();
        Ok(())
    }
}

fn status(owner: &Preview) -> Result<Value> {
    let s = Settings::load(&owner.root)?;
    let prefs = s.local_vndb(&owner.root).unwrap_or_else(|| VndbPrefs {
        identify: false,
        refresh: false,
        ..s.vndb_prefs()
    });
    let db = Library::inspect(&owner.root)?;
    let now = OffsetDateTime::now_utc();
    let identify = db.vn_jobs(Scope::Identify, &prefs, now)?.len();
    let refresh = db.vn_jobs(Scope::Refresh, &prefs, now)?.len();
    let deferred = owner
        .metadata
        .deferred
        .lock()
        .map_err(|_| Error::Invalid(CANCELLED))?
        .as_ref()
        .map_or(0, |b| b.jobs.len());
    Ok(json!({"prefs":prefs,"identify":identify,"refresh":refresh,"deferred":deferred}))
}

fn plan(owner: &Preview, mode: &str) -> Result<Batch> {
    let mut pending = owner
        .metadata
        .deferred
        .lock()
        .map_err(|_| Error::Invalid(CANCELLED))?;
    if mode == "retry" {
        return pending
            .take()
            .ok_or(Error::Invalid("Нет отложенных запросов"));
    }
    if pending.is_some() {
        return Err(Error::Invalid(PAUSED));
    }
    drop(pending);
    let s = Settings::load(&owner.root)?;
    let prefs = s.local_vndb(&owner.root).unwrap_or_else(|| s.vndb_prefs());
    let scope = match mode {
        "identify" => Scope::Identify,
        "refresh" => Scope::Refresh,
        "maintenance" => Scope::Maintenance,
        _ => return Err(Error::Invalid(CANCELLED)),
    };
    let auto = scope == Scope::Maintenance;
    let jobs = if auto && s.local_vndb(&owner.root).is_none() {
        VecDeque::new()
    } else {
        Library::inspect(&owner.root)?
            .vn_jobs(scope, &prefs, OffsetDateTime::now_utc())?
            .into()
    };
    Ok(Batch { prefs, auto, jobs })
}

#[derive(Default)]
struct Progress {
    total: usize,
    updated: usize,
    linked: usize,
    pending: usize,
    missed: usize,
    skipped: usize,
    failed: usize,
    art_failed: usize,
    art_saved: usize,
    deferred: usize,
    cancelled: bool,
    reason: String,
}
impl Progress {
    fn payload(&self) -> Value {
        let done =
            self.updated + self.linked + self.pending + self.missed + self.skipped + self.failed;
        json!({"total":self.total,"updated":self.updated,"linked":self.linked,"pending":self.pending,
           "artSaved":self.art_saved,"artFailed":self.art_failed,
           "missed":self.missed,"skipped":self.skipped,"failed":self.failed,"done":done,
           "deferred":self.deferred,"cancelled":self.cancelled,"reason":self.reason})
    }
}

fn allowed(owner: &Preview, batch: &Batch) -> bool {
    Settings::load(&owner.root).is_ok_and(|s| {
        if batch.auto {
            s.local_vndb(&owner.root).as_ref() == Some(&batch.prefs)
        } else {
            s.local_vndb(&owner.root).unwrap_or_else(|| s.vndb_prefs()) == batch.prefs
        }
    })
}

fn run(
    owner: &Preview,
    task: &Request,
    mode: &str,
    mut post: impl FnMut(&'static str, &Value) -> Result<Value>,
    mut get: impl FnMut(&VnArt) -> Result<Vec<u8>>,
    mut report: impl FnMut(Value),
) -> Result<Value> {
    let mut batch = task.commit(|| plan(owner, mode))?;
    let mut progress = Progress {
        total: batch.jobs.len(),
        ..Default::default()
    };
    report(progress.payload());
    while let Some(job) = batch.jobs.pop_front() {
        let cancelled = || task.cancelled() || !allowed(owner, &batch);
        if cancelled() {
            progress.cancelled = true;
            break;
        }
        let outcome = (|| {
            let mut interrupted = false;
            let mut checked = |route, b: &Value| {
                if cancelled() {
                    return Err(Error::Invalid(CANCELLED));
                }
                if !Library::inspect(&owner.root)?.vn_current(&job)? {
                    return Err(Error::Invalid(SKIP));
                }
                let response = post(route, b);
                interrupted |= matches!(response, Err(Error::Invalid(OFFLINE)));
                response
            };
            let decision = recognize(&job, &batch.prefs, &mut checked, cancelled)?;
            let meta = match &decision {
                Decision::Link(id) => Some(download(id, &mut checked, cancelled)?),
                _ => None,
            };
            // The one-card action accepts partial data. A batch must pause
            // on a lost connection even if the secondary lookup was optional.
            if interrupted {
                return Err(Error::Invalid(OFFLINE));
            }
            if cancelled() {
                return Err(Error::Invalid(CANCELLED));
            }
            let plan = match &decision {
                Decision::Link(id) if batch.prefs.images => {
                    media::Plan::automatic(&owner.root, job.id, id)
                }
                _ => None,
            };
            task.commit(|| {
                if !allowed(owner, &batch) {
                    return Err(Error::Invalid(CANCELLED));
                }
                let applied = Library::open(&owner.root)?.apply_vn_job(
                    &job,
                    &batch.prefs,
                    decision.clone(),
                    meta,
                )?;
                if !applied {
                    return Err(Error::Invalid(SKIP));
                }
                Ok(())
            })?;
            if let Some(plan) = plan {
                let report = plan.fetch(task, &mut get);
                progress.art_failed += report.failed;
                progress.art_saved += report.saved;
                progress.cancelled |= report.cancelled;
            }
            Ok(decision)
        })();
        match outcome {
            Ok(Decision::Link(_)) if job.vn.is_some() => progress.updated += 1,
            Ok(Decision::Link(_)) => {
                progress.linked += 1;
                owner
                    .scan
                    .invalidate()
                    .map_err(|_| Error::Invalid("Проверьте результаты поиска игр"))?;
            }
            Ok(Decision::Pending) => progress.pending += 1,
            Ok(Decision::NotFound) => progress.missed += 1,
            Err(_) if cancelled() => {
                progress.cancelled = true;
                break;
            }
            Err(Error::Invalid(SKIP)) => progress.skipped += 1,
            Err(Error::Invalid(reason @ (OFFLINE | LIMIT))) => {
                progress.reason = reason.into();
                batch.jobs.push_front(job);
                progress.deferred = batch.jobs.len();
                task.commit(|| {
                    *owner
                        .metadata
                        .deferred
                        .lock()
                        .map_err(|_| Error::Invalid(CANCELLED))? = Some(batch);
                    Ok(())
                })?;
                break;
            }
            Err(Error::Invalid(CANCELLED)) => {
                progress.cancelled = true;
                break;
            }
            Err(e) => {
                progress.failed += 1;
                progress.reason = match e {
                    Error::Invalid(label) => label,
                    _ => "Ошибка при обработке данных VNDB",
                }
                .into();
            }
        }
        report(progress.payload());
        if progress.cancelled {
            break;
        }
    }
    Ok(progress.payload())
}

#[tauri::command]
pub fn vndb_status(state: State<'_, Arc<Preview>>) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    status(&state).map_err(describe)
}
#[tauri::command]
pub fn set_vndb(
    state: State<'_, Arc<Preview>>,
    prefs: VndbPrefs,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    state.metadata.reset().map_err(describe)?;
    Settings::load(&state.root)
        .and_then(|mut s| s.save_vndb(&state.root, &prefs))
        .map_err(describe)?;
    status(&state).map_err(describe)
}
#[tauri::command]
pub fn stop_vndb_queue(
    state: State<'_, Arc<Preview>>,
    token: Option<String>,
) -> std::result::Result<(), String> {
    if let Some(token) = token {
        state.metadata.requests.cancel(&token)
    } else {
        state.metadata.reset().map_err(describe)?
    }
    Ok(())
}
#[tauri::command]
pub async fn start_vndb_queue(
    state: State<'_, Arc<Preview>>,
    token: String,
    mode: String,
    events: Channel<Value>,
) -> std::result::Result<Value, String> {
    let owner = state.inner().clone();
    let task = owner.metadata.requests.begin(&token).map_err(describe)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let mut http = None;
        let mut cdn = None;
        run(
            &owner,
            &task,
            &mode,
            |route, b| {
                if http.is_none() {
                    http = Some(client()?)
                }
                task.post(http.as_ref().ok_or(Error::Invalid(OFFLINE))?, route, b)
            },
            |item| {
                if cdn.is_none() {
                    cdn = Some(client()?);
                }
                media::get(cdn.as_ref().ok_or(Error::Invalid(OFFLINE))?, item)
            },
            |payload| {
                let _ = events.send(payload);
            },
        )
        .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluo_core::vndb as api;
    use std::cell::Cell;
    fn fixture() -> (tempfile::TempDir, Preview) {
        let dir = tempfile::tempdir().unwrap();
        let owner = Preview::open(dir.path().join("Test")).unwrap();
        let mut db = Library::open(&owner.root).unwrap();
        for (n, title) in ["Alpha", "Beta", "Gamma"].iter().enumerate() {
            let key = db
                .add_game(title, &format!(r"Z:\Test\{title}"), "fake.exe")
                .unwrap();
            let id = format!("v{}", n + 1);
            let meta = api::metadata(
                &id,
                &json!({"results":[{"id":id,"title":"Previous"}]}),
                None,
            )
            .unwrap();
            db.link_vn(key, None, &id, "keep", Some(meta)).unwrap();
        }
        (dir, owner)
    }
    fn reply(route: &str, body: &Value) -> Result<Value> {
        Ok(if route == "release" {
            json!({"results":[]})
        } else {
            json!({"results":[{"id":body["filters"][2],"title":"Updated","description":"Example"}]})
        })
    }
    #[test]
    fn maintenance_without_a_grant_and_a_cancelled_batch_never_send_or_commit() {
        let (_d, o) = fixture();
        let q = &o.metadata;
        let job = q.requests.begin("one").unwrap();
        let empty = run(
            &o,
            &job,
            "maintenance",
            |_, _| panic!(),
            |_| panic!(),
            |_| {},
        )
        .unwrap();
        assert_eq!(empty["total"], 0);
        drop(job);
        let token = q.requests.begin("two").unwrap();
        assert!(q.requests.begin("overlap").is_err());
        let res = run(
            &o,
            &token,
            "refresh",
            |r, b| {
                q.requests.cancel("two");
                reply(r, b)
            },
            |_| panic!(),
            |_| {},
        )
        .unwrap();
        assert_eq!(res["cancelled"], true);
        assert_eq!(res["done"], 0);
        assert_eq!(status(&o).unwrap()["deferred"], 0);
        assert_eq!(
            Library::inspect(&o.root)
                .unwrap()
                .cached_vn("v1")
                .unwrap()
                .unwrap()["Title"],
            "Previous"
        );
    }

    #[test]
    fn throttled_release_lookup_defers_before_the_next_game() {
        let (_d, o) = fixture();
        let job = o.metadata.requests.begin("limit").unwrap();
        let mut routes = vec![];
        let result = run(
            &o,
            &job,
            "refresh",
            |r, b| {
                routes.push(r);
                if r == "release" {
                    return Err(Error::Invalid(LIMIT));
                }
                reply(r, b)
            },
            |_| panic!(),
            |_| {},
        )
        .unwrap();
        assert_eq!(routes, vec!["vn", "release"]);
        assert_eq!(result["deferred"], 3);
        assert_eq!(result["done"], 0);
    }

    #[test]
    fn offline_retries_only_the_remainder_and_skips_changed_bindings() {
        let (_d, o) = fixture();
        let q = &o.metadata;
        let job = q.requests.begin("first").unwrap();
        let mut updates = vec![];
        let res = run(
            &o,
            &job,
            "refresh",
            |r, b| {
                if r == "vn" && b["filters"][2] == "v2" {
                    return Err(Error::Invalid(LIMIT));
                }
                reply(r, b)
            },
            |_| panic!(),
            |u| updates.push(u),
        )
        .unwrap();
        assert_eq!(res["done"], 1);
        assert_eq!(res["deferred"], 2);
        assert_eq!(res["reason"], LIMIT);
        assert_eq!(updates[0]["total"], 3);
        assert_eq!(status(&o).unwrap()["deferred"], 2);
        drop(job);
        let mut db = Library::open(&o.root).unwrap();
        db.unlink_vn(2, "v2").unwrap();
        let again = q.requests.begin("second").unwrap();
        let mut sent = vec![];
        let retried = run(
            &o,
            &again,
            "retry",
            |r, b| {
                if r == "vn" {
                    sent.push(b["filters"][2].clone())
                }
                reply(r, b)
            },
            |_| panic!(),
            |_| {},
        )
        .unwrap();
        assert_eq!(sent, vec![json!("v3")]);
        assert_eq!(retried["skipped"], 1);
        assert_eq!(retried["updated"], 1);
        assert_eq!(retried["deferred"], 0);
        assert_eq!(status(&o).unwrap()["deferred"], 0);
        assert_eq!(db.cached_vn("v1").unwrap().unwrap()["Title"], "Updated");
        assert_eq!(db.cached_vn("v2").unwrap().unwrap()["Title"], "Previous");
        assert_eq!(db.cached_vn("v3").unwrap().unwrap()["Title"], "Updated");
    }

    #[test]
    fn local_permission_only_sends_identifiers_in_scope_and_disabling_invalidates_the_job() {
        let (_d, o) = fixture();
        let mut settings = Settings::load(&o.root).unwrap();
        let mut p = settings.vndb_prefs();
        p.refresh = false;
        settings.save_vndb(&o.root, &p).unwrap();
        let mut db = Library::open(&o.root).unwrap();
        db.add_game("Secret", r"Z:\Private\Bonus", "test.exe")
            .unwrap();
        let q = &o.metadata;
        let job = q.requests.begin("new").unwrap();
        let calls = Cell::new(0);
        let result = run(
            &o,
            &job,
            "maintenance",
            |route, b| {
                calls.set(calls.get() + 1);
                assert_eq!(route, "vn");
                assert_eq!(b["filters"], json!(["search", "=", "Bonus"]));
                p.identify = false;
                settings.save_vndb(&o.root, &p).unwrap();
                Ok(json!({"results":[]}))
            },
            |_| panic!(),
            |_| {},
        )
        .unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(result["cancelled"], true);
        assert_eq!(
            db.snapshot()
                .unwrap()
                .games
                .iter()
                .find(|g| g.title == "Secret")
                .unwrap()
                .identify_state,
            0
        );
    }
    #[test]
    fn download_permission_is_independent_of_scheduling_and_media_errors_keep_text() {
        let (_d, o) = fixture();
        let mut settings = Settings::load(&o.root).unwrap();
        let mut p = settings.vndb_prefs();
        p.images = true;
        p.identify = false;
        p.refresh = false;
        settings.save_vndb(&o.root, &p).unwrap();
        assert_eq!(status(&o).unwrap()["prefs"]["images"], true);
        let token = o.metadata.requests.begin("media").unwrap();
        let result = run(
            &o,
            &token,
            "refresh",
            |r, b| {
                let mut answer = reply(r, b)?;
                if r == "vn" {
                    answer["results"][0]["image"] =
                        json!({"url":"https://t.vndb.org/cv/01/101.jpg","sexual":0});
                }
                Ok(answer)
            },
            |_| Err(Error::Invalid(OFFLINE)),
            |_| {},
        )
        .unwrap();
        assert_eq!(result["updated"], 3);
        assert_eq!(result["artFailed"], 3);
        assert_eq!(result["failed"], 0);
        let db = Library::inspect(&o.root).unwrap();
        assert_eq!(db.cached_vn("v1").unwrap().unwrap()["Title"], "Updated");
    }
}
