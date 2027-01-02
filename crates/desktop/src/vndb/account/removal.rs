//! Deleting a list entry is a separate, explicit action. Neither the sync
//! worker nor a review token can trigger it.
use super::{
    Client, LIMIT, OFFLINE, REVOKED, Request, as_token, authenticated, authorization, authorize,
    client, pace, review::Session, send, stored,
};
use crate::{Preview, describe, profile};
use fluo_core::{
    Error, Result,
    vndb::{account, check_id, sync::ListRemoval},
};
use reqwest::{blocking::RequestBuilder, header::AUTHORIZATION};
use serde_json::Value;
use std::{path::Path, sync::Arc};
use tauri::{State, Window};

const UNKNOWN: &str = "VNDB не подтвердила удаление. Синхронизация игры приостановлена. Проверьте личный список на сайте.";
const CHANGED: &str = "Профиль или библиотека изменились. Повторите сравнение с VNDB.";

struct Deletion<'a> {
    root: &'a Path,
    task: &'a Request,
    session: &'a Session,
    user: &'a str,
    game: i64,
    vn: &'a str,
}

fn delete_request(http: &Client, secret: &str, vn: &str) -> Result<RequestBuilder> {
    check_id(vn)?;
    Ok(http
        .delete(format!("https://api.vndb.org/kana/ulist/{vn}"))
        .header(AUTHORIZATION, authorization(secret)?))
}

impl Deletion<'_> {
    fn run(
        &self,
        confirm: impl FnOnce(&str) -> bool,
        who: impl FnOnce(&str) -> Result<Value>,
        ready: impl FnOnce() -> Result<()>,
        delete: impl FnOnce(&str, &str) -> Result<u16>,
    ) -> Result<bool> {
        let title = ListRemoval::title(self.root, self.user, self.game, self.vn)?;
        if !confirm(&title) {
            return Ok(false);
        }
        let bytes = stored(self.root)?;
        let secret = as_token(&bytes)?;
        let owner = authorize(self.root, self.task, None, |saved| {
            if saved != secret {
                return Err(Error::Invalid(CHANGED));
            }
            who(secret)
        })?;
        if owner["id"] != self.user || owner["write"] != true {
            return Err(Error::Invalid(CHANGED));
        }
        ready()?;
        let guard = self.task.commit(|| {
            self.session.reset()?;
            ListRemoval::begin(self.root, self.user, self.game, self.vn)
        })?;
        // Never repeat a request after an ambiguous response. Only an explicit
        // refusal may restore the old queue. 204 is the documented Kana reply.
        match delete(secret, self.vn) {
            Ok(204) => {
                guard.confirmed().map_err(|_| Error::Invalid(UNKNOWN))?;
                Ok(true)
            }
            Ok(code @ (400 | 401 | 403 | 404 | 405 | 422 | 429)) => {
                guard.refused().map_err(|_| Error::Invalid(UNKNOWN))?;
                match code {
                    401 | 403 => {
                        account::checked(self.root, None)?;
                        Err(Error::Invalid(REVOKED))
                    }
                    429 => Err(Error::Invalid(LIMIT)),
                    _ => Err(Error::Invalid("VNDB отклонила запрос")),
                }
            }
            _ => Err(Error::Invalid(UNKNOWN)),
        }
    }

    fn confirm(&self, window: &Window, title: &str) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
        };
        let Ok(parent) = window.hwnd() else {
            return false;
        };
        let language = profile::startup_language(self.root);
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
        let caption = wide(language.tr("Удалить игру из личного списка VNDB?"));
        let name: String = title
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(100)
            .collect();
        let warning=language.tr("Игра и связанные издания исчезнут из вашего списка на сайте. Карточка, файлы и история игры в Fluo сохранятся. Продолжить?");
        let prompt = wide(&format!(
            "VNDB · {} · {}\n{name}\n\n{warning}",
            self.user, self.vn
        ));
        // SAFETY: parent is the invoking main window. The NUL-terminated
        // strings remain live through the modal call. Default to No.
        unsafe {
            MessageBoxW(
                parent.0,
                prompt.as_ptr(),
                caption.as_ptr(),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) == IDYES
        }
    }
}

#[tauri::command]
pub async fn remove_vn_from_list(
    window: Window,
    state: State<'_, Arc<Preview>>,
    game: i64,
    vn: String,
    user: String,
) -> std::result::Result<bool, String> {
    if window.label() != "main" {
        return Err(CHANGED.to_string());
    }
    let task = state
        .requests
        .begin("delete-list-entry")
        .map_err(describe)?;
    let owner = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        let http = client().map_err(describe)?;
        let action = Deletion {
            root: &owner.root,
            task: &task,
            session: &owner.sync,
            user: &user,
            game,
            vn: &vn,
        };
        action
            .run(
                |title| action.confirm(&window, title),
                |secret| send(&task, authenticated(&http, secret, "authinfo", None)?),
                || pace(|| task.cancelled()),
                |secret, id| {
                    delete_request(&http, secret, id)?
                        .send()
                        .map(|r| r.status().as_u16())
                        .map_err(|_| Error::Invalid(OFFLINE))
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
    use crate::vndb::Requests;
    use fluo_core::{Library, vndb::metadata};
    use serde_json::json;

    const SAMPLE: &str = "offline-example-only";
    fn identity() -> Value {
        json!({"id":"u41","username":"Demo","permissions":["listread","listwrite"]})
    }
    fn setup(root: &Path) {
        let mut db = Library::open(root).unwrap();
        let id = db.add_game("Sample", r"Z:\Fake", "test.exe").unwrap();
        let meta = metadata(
            "v2",
            &json!({"results":[{"id":"v2","title":"Sample"}]}),
            None,
        )
        .unwrap();
        db.link_vn(id, None, "v2", "keep", Some(meta)).unwrap();
        let task = Requests::default().begin("setup").unwrap();
        authorize(root, &task, Some(SAMPLE), |_| Ok(identity())).unwrap();
    }
    fn deletion<'a>(root: &'a Path, task: &'a Request, session: &'a Session) -> Deletion<'a> {
        Deletion {
            root,
            task,
            session,
            user: "u41",
            game: 1,
            vn: "v2",
        }
    }
    #[test]
    fn cancellation_and_changed_identity_prevent_removal() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        setup(r);
        let requests = Requests::default();
        let task = requests.begin("test").unwrap();
        let session = Session::default();
        assert!(
            !deletion(r, &task, &session)
                .run(
                    |title| {
                        assert_eq!(title, "Sample");
                        false
                    },
                    |_| panic!("no auth before confirmation"),
                    || panic!(),
                    |_, _| panic!(),
                )
                .unwrap()
        );
        assert!(
            deletion(r, &task, &session)
                .run(
                    |_| true,
                    |_| {
                        let mut who = identity();
                        who["id"] = json!("u42");
                        Ok(who)
                    },
                    || panic!(),
                    |_, _| panic!(),
                )
                .is_err()
        );
        assert_eq!(
            Library::inspect(r)
                .unwrap()
                .vn_sync_summary(1, "v2")
                .unwrap()["removed"],
            false
        );
    }
    #[test]
    fn cancellation_before_dispatch_never_arms_the_guard() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        setup(r);
        let requests = Requests::default();
        let task = requests.begin("test").unwrap();
        let session = Session::default();
        assert!(
            deletion(r, &task, &session)
                .run(
                    |_| true,
                    |_| Ok(identity()),
                    || {
                        requests.cancel("test");
                        Ok(())
                    },
                    |_, _| panic!(),
                )
                .is_err()
        );
        assert_eq!(
            Library::inspect(r)
                .unwrap()
                .vn_sync_summary(1, "v2")
                .unwrap()["removed"],
            false
        );
    }
    #[test]
    fn delete_uses_a_fixed_url_and_only_marks_confirmed_responses() {
        let http = client().unwrap();
        assert!(delete_request(&http, SAMPLE, "v2/other").is_err());
        for code in [204, 401, 403, 429, 400, 503, 0] {
            let d = tempfile::tempdir().unwrap();
            let r = d.path();
            setup(r);
            let task = Requests::default().begin("test").unwrap();
            let session = Session::default();
            let result = deletion(r, &task, &session).run(
                |_| true,
                |_| Ok(identity()),
                || Ok(()),
                |secret, vn| {
                    let req = delete_request(&http, secret, vn)?.build().unwrap();
                    assert_eq!(req.url().as_str(), "https://api.vndb.org/kana/ulist/v2");
                    assert_eq!(req.method(), reqwest::Method::DELETE);
                    assert!(req.body().is_none());
                    assert!(req.headers()[AUTHORIZATION].is_sensitive());
                    assert!(!format!("{req:?}").contains(SAMPLE));
                    assert_eq!(
                        Library::inspect(r)?.vn_sync_summary(1, "v2")?["unconfirmed"],
                        true
                    );
                    if code == 0 {
                        Err(Error::Invalid(OFFLINE))
                    } else {
                        Ok(code)
                    }
                },
            );
            let saved = Library::inspect(r)
                .unwrap()
                .vn_sync_summary(1, "v2")
                .unwrap();
            assert_eq!(result.is_ok(), code == 204);
            assert_eq!(saved["removed"], matches!(code, 0 | 204 | 503));
            assert_eq!(saved["unconfirmed"] == true, matches!(code, 0 | 503));
            assert_eq!(
                account::status(r).unwrap()["invalid"],
                matches!(code, 401 | 403)
            );
        }
    }
}
