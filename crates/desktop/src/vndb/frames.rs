//! A single pending image per profile. Cached screenshots can be listed offline.
//! Release queries require user action. The original bytes stay native until confirmation.
use super::{Request, client, media};
use crate::{Preview, describe};
use fluo_core::{ArtKind, ArtState, EditionImage, Error, Library, Result, VnArt};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tauri::State;

const STALE: &str = "Кадр недоступен. Выберите его заново.";

struct Pending {
    token: Arc<str>,
    item: VnArt,
    bytes: Vec<u8>,
}
struct ReleaseList {
    token: Arc<str>,
    images: Vec<EditionImage>,
}

#[derive(Default)]
pub struct Frames {
    pending: Mutex<Option<Pending>>,
    releases: Mutex<Option<ReleaseList>>,
}

struct Selection {
    game: i64,
    vn: String,
    expected: ArtState,
    key: String,
}
fn key(item: &VnArt) -> Option<&str> {
    item.url().strip_prefix("https://t.vndb.org/sf/")
}

impl Frames {
    pub fn reset(&self) -> Result<()> {
        self.pending
            .lock()
            .map_err(|_| Error::Invalid(STALE))?
            .take();
        self.releases
            .lock()
            .map_err(|_| Error::Invalid(STALE))?
            .take();
        Ok(())
    }

    fn discard(&self, token: &str) -> Result<()> {
        self.pending
            .lock()
            .map_err(|_| Error::Invalid(STALE))?
            .take_if(|image| image.token.as_ref() == token);
        self.releases
            .lock()
            .map_err(|_| Error::Invalid(STALE))?
            .take_if(|list| list.token.as_ref() == token);
        Ok(())
    }

    fn remember(&self, task: &Request, images: &[EditionImage]) -> Result<()> {
        task.commit(|| {
            *self.releases.lock().map_err(|_| Error::Invalid(STALE))? = Some(ReleaseList {
                token: task.token.clone(),
                images: images.to_owned(),
            });
            Ok(())
        })
    }

    fn select(&self, db: &Library, ticket: &str, index: usize) -> Result<VnArt> {
        let image = self
            .releases
            .lock()
            .map_err(|_| Error::Invalid(STALE))?
            .as_ref()
            .filter(|list| list.token.as_ref() == ticket)
            .and_then(|list| list.images.get(index))
            .cloned()
            .ok_or(Error::Invalid(STALE))?;
        image.check(db)?;
        Ok(image.art)
    }

    fn show(
        &self,
        root: &Path,
        choice: &Selection,
        task: &Request,
        download: impl FnOnce(&VnArt) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let item = Library::inspect(root)?
            .banner_choices(choice.game, &choice.vn, &choice.expected)?
            .into_iter()
            .find(|image| key(image) == Some(choice.key.as_str()))
            .ok_or(Error::Invalid(STALE))?;
        self.preview(item, task, download)
    }

    fn preview(
        &self,
        item: VnArt,
        task: &Request,
        download: impl FnOnce(&VnArt) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        task.commit(|| {
            self.pending
                .lock()
                .map_err(|_| Error::Invalid(STALE))?
                .take();
            Ok(())
        })?;
        let bytes = download(&item)?;
        if task.cancelled() {
            return Err(Error::Invalid(super::CANCELLED));
        }
        let png = fluo_core::art_thumbnail(&bytes)?;
        task.commit(|| {
            *self.pending.lock().map_err(|_| Error::Invalid(STALE))? = Some(Pending {
                token: task.token.clone(),
                item,
                bytes,
            });
            Ok(png)
        })
    }

    fn save(&self, root: &Path, token: &str) -> Result<()> {
        let image = self
            .pending
            .lock()
            .map_err(|_| Error::Invalid(STALE))?
            .take_if(|image| image.token.as_ref() == token)
            .ok_or(Error::Invalid(STALE))?;
        Library::open(root)?.save_vn_art(root, &image.item, &image.bytes)
    }
}

#[tauri::command]
pub async fn vn_banner_keys(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    expected: ArtState,
) -> std::result::Result<Vec<String>, String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let items = Library::inspect(&owner.root)
            .and_then(|db| db.banner_choices(game, &vn, &expected))
            .map_err(describe)?;
        Ok(items.iter().filter_map(key).map(str::to_owned).collect())
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn preview_vn_banner(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    expected: ArtState,
    key: String,
    token: String,
) -> std::result::Result<tauri::ipc::Response, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let pick = Selection {
            game,
            vn,
            expected,
            key,
        };
        owner
            .frames
            .show(&owner.root, &pick, &task, |item| {
                media::get(&client()?, item)
            })
            .map(tauri::ipc::Response::new)
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn list_edition_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    kind: ArtKind,
    expected: ArtState,
    token: String,
) -> std::result::Result<Vec<EditionImage>, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let images = Library::inspect(&owner.root)
            .and_then(|db| {
                db.edition_art(game, &vn, kind, &expected, |body| {
                    task.post(&client()?, "release", body)
                })
            })
            .map_err(describe)?;
        owner.frames.remember(&task, &images).map_err(describe)?;
        Ok(images)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn preview_edition_art(
    state: State<'_, Arc<Preview>>,
    ticket: String,
    index: usize,
    token: String,
) -> std::result::Result<tauri::ipc::Response, String> {
    let task = state.requests.begin(&token).map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let db = Library::inspect(&owner.root).map_err(describe)?;
        let item = owner.frames.select(&db, &ticket, index).map_err(describe)?;
        owner
            .frames
            .preview(item, &task, |item| media::get(&client()?, item))
            .map(tauri::ipc::Response::new)
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub async fn save_art_preview(
    state: State<'_, Arc<Preview>>,
    token: String,
) -> std::result::Result<(), String> {
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        owner.frames.save(&owner.root, &token).map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub fn discard_art_preview(
    state: State<'_, Arc<Preview>>,
    token: String,
) -> std::result::Result<(), String> {
    state.requests.cancel(&token);
    state.frames.discard(&token).map_err(describe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vndb::Requests;
    use fluo_core::{ArtKind, vndb};
    use serde_json::json;
    use tempfile::{TempDir, tempdir};
    const SAMPLE: &[u8] = include_bytes!("../../../../Fluo.App/Assets/fluo.png");

    fn fixture() -> (TempDir, Selection) {
        let d = tempdir().unwrap();
        let mut db = Library::open(d.path()).unwrap();
        let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let metadata = vndb::metadata(
            "v42",
            &json!({"results":[{
                "id":"v42","title":"Sample",
                "screenshots":[{"url":"https://t.vndb.org/sf/12/112.jpg","sexual":0,"violence":0}]
            }]}),
            None,
        )
        .unwrap();
        db.link_vn(game, None, "v42", "keep", Some(metadata))
            .unwrap();
        let expected = db.art_state(game, ArtKind::Banner).unwrap();
        (
            d,
            Selection {
                game,
                vn: "v42".into(),
                expected,
                key: "12/112.jpg".into(),
            },
        )
    }

    #[test]
    fn release_selection_is_scoped_to_its_ticket_and_profile() {
        let (dir, pick) = fixture();
        let root = dir.path();
        let db = Library::inspect(root).unwrap();
        let images=db.edition_art(pick.game,&pick.vn,ArtKind::Banner,&pick.expected,|_|Ok(json!({
            "results":[{"id":"r10","vns":[{"id":"v42"}],"images":[{"type":"dig","url":"https://t.vndb.org/rl/01/201.jpg","dims":[800,440],"sexual":0,"violence":0}]}]
        }))).unwrap();
        let requests = Requests::default();
        let frames = Frames::default();
        let task = requests.begin("list").unwrap();
        frames.remember(&task, &images).unwrap();
        assert!(frames.select(&db, "list", 1).is_err());
        assert!(frames.select(&db, "wrong", 0).is_err());
        frames.discard("earlier").unwrap();
        let item = frames.select(&db, "list", 0).unwrap();
        drop(task);
        let preview = requests.begin("view").unwrap();
        frames
            .preview(item, &preview, |_| Ok(SAMPLE.to_vec()))
            .unwrap();
        frames.save(root, "view").unwrap();
        assert!(frames.select(&db, "list", 0).is_err());
        frames.reset().unwrap();
        assert!(frames.select(&db, "list", 0).is_err());
        assert_eq!(
            db.art_bytes(root, pick.game, ArtKind::Banner).unwrap(),
            SAMPLE
        );
    }

    #[test]
    fn cancelled_release_lists_cannot_replace_the_active_picker() {
        let requests = Requests::default();
        let frames = Frames::default();
        let task = requests.begin("older").unwrap();
        requests.cancel("older");
        assert!(frames.remember(&task, &[]).is_err());
        let task = requests.begin("new").unwrap();
        frames.remember(&task, &[]).unwrap();
        frames.discard("older").unwrap();
        assert!(frames.releases.lock().unwrap().is_some());
        frames.discard("new").unwrap();
        assert!(frames.releases.lock().unwrap().is_none());
    }

    #[test]
    fn only_a_matching_preview_can_commit_once_without_a_second_download() {
        let (d, pick) = fixture();
        let requests = Requests::default();
        let cache = Frames::default();
        let root = d.path();
        let task = requests.begin("current").unwrap();
        let preview = cache
            .show(root, &pick, &task, |item| {
                assert_eq!(item.url(), "https://t.vndb.org/sf/12/112.jpg");
                Ok(SAMPLE.to_vec())
            })
            .unwrap();
        assert!(preview.starts_with(b"\x89PNG"));
        let db = Library::inspect(root).unwrap();
        assert_eq!(
            db.art_state(pick.game, ArtKind::Banner).unwrap(),
            pick.expected
        );
        cache.discard("earlier").unwrap();
        assert!(cache.save(root, "earlier").is_err());
        cache.save(root, "current").unwrap();
        assert_eq!(
            db.art_bytes(root, pick.game, ArtKind::Banner).unwrap(),
            SAMPLE
        );
        assert!(db.art_state(pick.game, ArtKind::Banner).unwrap().custom);
        assert!(cache.save(root, "current").is_err());
    }

    #[test]
    fn arbitrary_keys_invalid_pixels_cancellation_and_discard_cannot_leave_a_choice() {
        let (d, mut pick) = fixture();
        let requests = Requests::default();
        let cache = Frames::default();
        let root = d.path();
        let task = requests.begin("test").unwrap();
        pick.key = "https://host.invalid/12/112.jpg".into();
        assert!(
            cache
                .show(root, &pick, &task, |_| panic!("unexpected fetch"))
                .is_err()
        );
        pick.key = "12/112.jpg".into();
        assert!(
            cache
                .show(root, &pick, &task, |_| Ok(b"bad".to_vec()))
                .is_err()
        );
        assert!(cache.save(root, "test").is_err());
        cache
            .show(root, &pick, &task, |_| Ok(SAMPLE.to_vec()))
            .unwrap();
        cache.discard("test").unwrap();
        assert!(cache.save(root, "test").is_err());
        assert!(
            cache
                .show(root, &pick, &task, |_| {
                    requests.cancel("test");
                    Ok(SAMPLE.to_vec())
                })
                .is_err()
        );
        assert!(cache.save(root, "test").is_err());
        assert_eq!(
            Library::inspect(root)
                .unwrap()
                .art_state(pick.game, ArtKind::Banner)
                .unwrap(),
            pick.expected
        );
    }
}
