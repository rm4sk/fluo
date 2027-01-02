//! Build the WebView's library response on a blocking worker.
use crate::{Library, LibraryOptions, Preview, Settings, describe};
use fluo_core::{
    Appearance, SessionScope, Snapshot, StatsOptions, locale::LocaleTools, reading::Reading,
    tracking::Tracking,
};
use serde::Serialize;
use tauri::ipc::{InvokeResponseBody, IpcResponse};

#[derive(Serialize)]
struct Response {
    library: Snapshot,
    profile: &'static str,
    resumable: Vec<i64>,
    appearance: Appearance,
    options: LibraryOptions,
    stats: StatsOptions,
    tracking: Tracking,
    tools: LocaleTools,
    reader: Reading,
    reading_enabled: bool,
}

pub(super) fn load(state: &Preview, scope: SessionScope) -> Result<InvokeResponseBody, String> {
    let guard = state.read()?;
    let root = &state.root;
    let settings = Settings::load(root).map_err(describe)?;
    let options = settings.library_options();
    let library = Library::inspect(root)
        .and_then(|db| db.snapshot_for(options.show_ero_tags, scope))
        .map_err(describe)?;
    let response = Response {
        library,
        profile: state.layout.kind(),
        resumable: state.resumable_games()?,
        appearance: settings.appearance(),
        options,
        stats: settings.stats_options(),
        tracking: settings.tracking(),
        tools: settings.locale_tools(),
        reader: settings.reading(),
        reading_enabled: settings.local_reading(root).is_some(),
    };
    drop(guard);
    // Encode once from the owned rows. A serde_json::Value would allocate
    // another tree with a copy of every key in every game and session.
    response.body().map_err(describe)
}

#[cfg(test)]
mod tests {
    use super::SessionScope;
    use crate::{Library, Preview, Settings};
    use fluo_core::locations::Layout;
    use serde_json::{Value, json};
    use tauri::ipc::InvokeResponseBody;

    #[test]
    fn session_scope_matches_navigation_requests() {
        for (request, scope) in [
            (json!("none"), SessionScope::None),
            (json!("all"), SessionScope::All),
            (json!({"game": 42}), SessionScope::Game(42)),
        ] {
            assert_eq!(
                serde_json::from_value::<SessionScope>(request).unwrap(),
                scope
            );
        }
        for request in [
            json!(null),
            json!("game"),
            json!(42),
            json!({"game": "42"}),
            json!("unknown"),
        ] {
            assert!(serde_json::from_value::<SessionScope>(request).is_err());
        }
    }

    #[test]
    fn response_uses_the_compact_catalog_for_all_profiles() {
        let temp = tempfile::tempdir().unwrap();
        for layout in [
            Layout::Preview,
            Layout::Portable,
            Layout::Installed {
                app: temp.path().to_owned(),
            },
        ] {
            let root = temp.path().join(layout.kind());
            let app = Preview::open_at(root.clone(), layout).unwrap();
            let mut db = Library::open(&root).unwrap();
            db.add_game("旅 \"Fluo\" 🌲", r"C:\Lab\旅", "play.exe")
                .unwrap();
            let settings = Settings::load(&root).unwrap();
            let options = settings.library_options();
            let expected = json!({
                "library": db.snapshot_with_tags(options.show_ero_tags).unwrap(),
                "profile": app.layout.kind(),
                "resumable": [],
                "appearance": settings.appearance(),
                "options": options,
                "stats": settings.stats_options(),
                "tracking": settings.tracking(),
                "tools": settings.locale_tools(),
                "reader": settings.reading(),
                "reading_enabled": false
            });
            let InvokeResponseBody::Json(body) = super::load(&app, SessionScope::All).unwrap()
            else {
                panic!("expected a JSON object");
            };
            let actual = serde_json::from_str::<Value>(&body).unwrap();
            assert!(actual["library"]["games"][0].get("metadata").is_none());
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn no_snapshot_during_profile_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let app = Preview::open(temp.path().join("PreviewData")).unwrap();
        let guard = app.exclusive().unwrap();
        assert!(super::load(&app, SessionScope::None).is_err());
        drop(guard);
        assert!(super::load(&app, SessionScope::None).is_ok());
    }
}
