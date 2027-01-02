//! Fetch only validated VNDB candidates. Manual consent is per request, while
//! automatic downloads also require a matching local grant throughout the job.
use super::{CANCELLED, Client, OFFLINE, Request, client};
use crate::{Preview, describe};
use fluo_core::{ArtKind, ArtState, Error, Library, Result, Settings, VnArt, VndbPrefs};
use serde_json::{Value, json};
use std::{io::Read, path::Path, sync::Arc};
use tauri::State;

const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn get(http: &Client, item: &VnArt) -> Result<Vec<u8>> {
    let response = http
        .get(item.url())
        .send()
        .map_err(|_| Error::Invalid(OFFLINE))?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|size| size > MAX_BYTES)
    {
        return Err(Error::Invalid(OFFLINE));
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Invalid(OFFLINE))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Invalid("Изображение VNDB больше 16 МиБ"));
    }
    Ok(bytes)
}

#[derive(Default)]
pub(super) struct Report {
    pub saved: usize,
    pub failed: usize,
    pub cancelled: bool,
}
impl Report {
    pub(super) fn payload(&self) -> Value {
        json!({"saved":self.saved,"failed":self.failed,"cancelled":self.cancelled})
    }
}
struct Slot {
    kind: ArtKind,
    enabled: bool,
    previous: Option<VnArt>,
}
pub(super) struct Plan<'a> {
    root: &'a Path,
    game: i64,
    vn: &'a str,
    slots: [Slot; 2],
    grant: Option<VndbPrefs>,
}
impl<'a> Plan<'a> {
    fn manual(root: &'a Path, game: i64, vn: &'a str, cover: bool, banner: bool) -> Self {
        Self {
            root,
            game,
            vn,
            grant: None,
            slots: [
                Slot {
                    kind: ArtKind::Cover,
                    enabled: cover,
                    previous: None,
                },
                Slot {
                    kind: ArtKind::Banner,
                    enabled: banner,
                    previous: None,
                },
            ],
        }
    }
    // Snapshot before replacing metadata, so unchanged cache hits need no GET.
    pub(super) fn automatic(root: &'a Path, game: i64, vn: &'a str) -> Option<Self> {
        let prefs = Settings::load(root)
            .ok()?
            .local_vndb(root)
            .filter(|p| p.images)?;
        let mut plan = Self::manual(root, game, vn, true, prefs.banner);
        plan.grant = Some(prefs);
        let db = Library::inspect(root).ok()?;
        for slot in &mut plan.slots {
            if slot.enabled {
                slot.previous = db.vn_art(game, vn, slot.kind).ok().flatten();
            }
        }
        Some(plan)
    }
    fn check(&self) -> Result<()> {
        if let Some(grant) = &self.grant
            && Settings::load(self.root)?.local_vndb(self.root).as_ref() != Some(grant)
        {
            return Err(Error::Invalid(CANCELLED));
        }
        Ok(())
    }
    fn candidate(&self, slot: &Slot) -> Result<Option<VnArt>> {
        let db = Library::inspect(self.root)?;
        let item = db.vn_art(self.game, self.vn, slot.kind)?;
        if item.is_some()
            && item == slot.previous
            && db.art_bytes(self.root, self.game, slot.kind).is_ok()
        {
            return Ok(None);
        }
        Ok(item)
    }
    pub(super) fn fetch(
        &self,
        task: &Request,
        mut download: impl FnMut(&VnArt) -> Result<Vec<u8>>,
    ) -> Report {
        let mut result = Report::default();
        for slot in self.slots.iter().filter(|s| s.enabled) {
            let next = (|| {
                let Some(item) = self.candidate(slot)? else {
                    return Ok(false);
                };
                task.commit(|| self.check())?;
                let bytes = download(&item)?;
                task.commit(|| {
                    self.check()?;
                    Library::open(self.root)?.save_vn_art(self.root, &item, &bytes)
                })?;
                Ok(true)
            })();
            match next {
                Ok(true) => result.saved += 1,
                Ok(false) => {}
                Err(Error::Invalid(CANCELLED)) => {
                    result.cancelled = true;
                    break;
                }
                Err(_) => result.failed += 1,
            }
        }
        result
    }
}
#[tauri::command]
pub fn vn_art_status(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
) -> std::result::Result<Value, String> {
    let _guard = state.read()?;
    let db = Library::inspect(&state.root).map_err(describe)?;
    let available = |kind| {
        db.vn_art(game, &vn, kind)
            .map(|v| v.is_some())
            .map_err(describe)
    };
    Ok(json!({"cover":available(ArtKind::Cover)?,"banner":available(ArtKind::Banner)?}))
}

#[tauri::command]
pub async fn fetch_vn_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    cover: bool,
    banner: bool,
    token: String,
) -> std::result::Result<Value, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let http = client().map_err(describe)?;
        Ok(Plan::manual(&owner.root, game, &vn, cover, banner)
            .fetch(&task, |item| get(&http, item))
            .payload())
    })
    .await
    .map_err(describe)?
}

fn replace_image(
    root: &Path,
    game: i64,
    vn: &str,
    kind: ArtKind,
    expected: &ArtState,
    task: &Request,
    download: impl FnOnce(&VnArt) -> Result<Vec<u8>>,
) -> Result<bool> {
    let Some(item) = Library::inspect(root)?.replacement_art(game, vn, kind, expected)? else {
        return Ok(false);
    };
    task.commit(|| Ok(()))?;
    let bytes = download(&item)?;
    task.commit(|| Library::open(root)?.save_vn_art(root, &item, &bytes))?;
    Ok(true)
}

fn reset_image(
    root: &Path,
    plan: fluo_core::ArtResetPlan,
    task: &Request,
    lookup: impl FnOnce(&Value) -> Result<Value>,
    download: impl FnOnce(&VnArt) -> Result<Vec<u8>>,
) -> Result<bool> {
    let query = plan.query()?;
    task.commit(|| Ok(()))?;
    let response = lookup(&query)?;
    task.commit(|| Ok(()))?;
    let Some(reset) = plan.resolve(&response)? else {
        return Ok(false);
    };
    reset.check(&Library::inspect(root)?)?;
    task.commit(|| Ok(()))?;
    let bytes = download(reset.image())?;
    task.commit(|| Library::open(root)?.save_art_reset(root, &reset, &bytes))?;
    Ok(true)
}

#[tauri::command]
pub async fn reset_vn_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    kind: ArtKind,
    expected: ArtState,
    token: String,
) -> std::result::Result<bool, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let plan = Library::inspect(&owner.root)
            .and_then(|db| db.plan_art_reset(game, &vn, kind, &expected))
            .map_err(describe)?;
        let http = client().map_err(describe)?;
        reset_image(
            &owner.root,
            plan,
            &task,
            |query| task.post(&http, "vn", query),
            |item| get(&http, item),
        )
        .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn replace_vn_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    kind: ArtKind,
    expected: ArtState,
    token: String,
) -> std::result::Result<bool, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        replace_image(&owner.root, game, &vn, kind, &expected, &task, |item| {
            get(&client()?, item)
        })
        .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::super::{Requests, api};
    use super::*;
    use serde_json::json;
    use tempfile::{TempDir, tempdir};
    const SAMPLE: &[u8] = include_bytes!("../../../../Fluo.App/Assets/fluo.png");
    fn fixture() -> (TempDir, i64) {
        let d = tempdir().unwrap();
        let mut db = Library::open(d.path()).unwrap();
        let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let metadata=api::metadata("v42",&json!({"results":[{
            "id":"v42","title":"Sample","image":{"url":"https://t.vndb.org/cv/04/104.jpg","sexual":0},
            "screenshots":[{"url":"https://t.vndb.org/sf/12/112.jpg","sexual":0,"violence":0}]
        }]}),None).unwrap();
        db.link_vn(game, None, "v42", "keep", Some(metadata))
            .unwrap();
        (d, game)
    }
    fn grant(root: &Path, images: bool, banner: bool) {
        let mut settings = Settings::load(root).unwrap();
        let mut p = settings.vndb_prefs();
        p.identify = false;
        p.refresh = false;
        p.images = images;
        p.banner = banner;
        settings.save_vndb(root, &p).unwrap();
    }
    #[test]
    fn resetting_linked_art_is_cancellable_between_query_download_and_save() {
        let (dir, game) = fixture();
        let root = dir.path();
        let db = Library::inspect(root).unwrap();
        let kind = ArtKind::Banner;
        let before = db.art_state(game, kind).unwrap();
        let plan = || db.plan_art_reset(game, "v42", kind, &before).unwrap();
        let requests = Requests::default();
        let reply = json!({"results":[{"id":"v42","title":"Test","screenshots":[
            {"url":"https://t.vndb.org/sf/76/176.jpg","sexual":0,"violence":0}
        ]}]});
        let first = requests.begin("lookup").unwrap();
        let original = db.cached_vn("v42").unwrap();
        assert!(
            reset_image(
                root,
                plan(),
                &first,
                |q| {
                    assert_eq!(q["filters"], json!(["id", "=", "v42"]));
                    assert!(!q.to_string().contains("Demo"));
                    requests.cancel("lookup");
                    Ok(reply.clone())
                },
                |_| panic!("cancelled before GET")
            )
            .is_err()
        );
        let next = requests.begin("download").unwrap();
        assert!(
            reset_image(
                root,
                plan(),
                &next,
                |_| Ok(reply.clone()),
                |item| {
                    assert!(item.url().ends_with("176.jpg"));
                    requests.cancel("download");
                    Ok(SAMPLE.to_vec())
                }
            )
            .is_err()
        );
        assert_eq!(db.art_state(game, kind).unwrap(), before);
        assert_eq!(db.cached_vn("v42").unwrap(), original);
        let done = requests.begin("done").unwrap();
        assert!(reset_image(root, plan(), &done, |_| Ok(reply), |_| Ok(SAMPLE.to_vec())).unwrap());
        assert!(!db.art_state(game, kind).unwrap().custom);
        assert_eq!(db.art_bytes(root, game, kind).unwrap(), SAMPLE);
    }

    #[test]
    fn explicit_reset_checks_before_network_and_before_writing() {
        let (d, game) = fixture();
        let root = d.path();
        let mut db = Library::open(root).unwrap();
        let source = root.join("mine.png");
        std::fs::write(&source, SAMPLE).unwrap();
        let kind = ArtKind::Banner;
        let stale = db.art_state(game, kind).unwrap();
        db.import_art(root, game, kind, &source).unwrap();
        let before = db.art_state(game, kind).unwrap();
        let requests = Requests::default();
        let task = requests.begin("reset").unwrap();
        assert!(
            replace_image(root, game, "v42", kind, &stale, &task, |_| panic!(
                "stale request"
            ))
            .is_err()
        );
        assert!(
            replace_image(root, game, "v42", kind, &before, &task, |item| {
                assert!(item.url().contains("/sf/"));
                requests.cancel("reset");
                Ok(SAMPLE.to_vec())
            })
            .is_err()
        );
        assert_eq!(db.art_state(game, kind).unwrap(), before);
        let next = requests.begin("again").unwrap();
        assert!(
            replace_image(root, game, "v42", kind, &before, &next, |_| Ok(
                SAMPLE.to_vec()
            ))
            .unwrap()
        );
        assert!(!db.art_state(game, kind).unwrap().custom);
    }

    #[test]
    fn auto_checks_grant_before_request_and_write_and_skips_unchanged_files() {
        let (d, game) = fixture();
        let r = d.path();
        let task = Requests::default().begin("auto").unwrap();
        assert!(Plan::automatic(r, game, "v42").is_none());
        grant(r, true, false);
        let plan = Plan::automatic(r, game, "v42").unwrap();
        let report = plan.fetch(&task, |item| {
            assert!(item.url().contains("/cv/"));
            grant(r, false, false);
            Ok(SAMPLE.to_vec())
        });
        assert_eq!(report.saved, 0);
        assert!(
            Library::inspect(r).unwrap().snapshot().unwrap().games[0]
                .cover
                .is_none()
        );
        plan.fetch(&task, |_| panic!("revoked"));
        grant(r, true, false);
        let mut calls = 0;
        let done = Plan::automatic(r, game, "v42")
            .unwrap()
            .fetch(&task, |item| {
                calls += 1;
                assert!(item.url().contains("/cv/"));
                Ok(SAMPLE.to_vec())
            });
        assert_eq!((calls, done.saved, done.failed), (1, 1, 0));
        grant(r, true, true);
        let done = Plan::automatic(r, game, "v42")
            .unwrap()
            .fetch(&task, |item| {
                assert!(item.url().contains("/sf/"));
                Ok(SAMPLE.to_vec())
            });
        assert_eq!(done.saved, 1);
        Plan::automatic(r, game, "v42")
            .unwrap()
            .fetch(&task, |_| panic!("unchanged"));
    }
    #[test]
    fn manual_can_retry_one_after_partial_failure_and_cancel_an_inflight_response() {
        let (d, game) = fixture();
        let r = d.path();
        let q = Requests::default();
        let task = q.begin("manual").unwrap();
        let report = Plan::manual(r, game, "v42", true, true).fetch(&task, |item| {
            Ok(if item.url().contains("/cv/") {
                b"invalid".to_vec()
            } else {
                SAMPLE.to_vec()
            })
        });
        assert_eq!((report.saved, report.failed), (1, 1));
        let plan = Plan::manual(r, game, "v42", true, false);
        let report = plan.fetch(&task, |item| {
            assert!(item.url().contains("/cv/"));
            q.cancel("manual");
            Ok(SAMPLE.to_vec())
        });
        assert!(report.cancelled);
        assert_eq!(report.saved, 0);
        let db = Library::inspect(r).unwrap();
        assert!(db.art_bytes(r, game, ArtKind::Cover).is_err());
        assert_eq!(db.art_bytes(r, game, ArtKind::Banner).unwrap(), SAMPLE);
        let next = q.begin("retry").unwrap();
        assert_eq!(plan.fetch(&next, |_| Ok(SAMPLE.to_vec())).saved, 1);
    }
}
