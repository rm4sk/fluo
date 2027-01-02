#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod activation;
mod backups;
mod discord;
mod family;
mod gallery;
mod language;
mod launch;
mod placement;
mod play;
mod reading;
mod scan;
mod shortcuts;
mod snapshot;
mod statistics;
mod steamgrid;
mod translation;
mod vndb;
mod windows;

use fluo_core::locations::Location;
use fluo_core::{ArtKind, ArtState, GamePatch, Library, LibraryOptions, Settings, backup};
use serde_json::{Value, json};
use std::sync::Arc;
mod profile;
mod release;
use profile::Preview;
use tauri::{Manager, State};

fn describe(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tauri::command]
async fn snapshot(
    state: State<'_, Arc<Preview>>,
    scope: fluo_core::SessionScope,
) -> Result<tauri::ipc::InvokeResponseBody, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || snapshot::load(&owner, scope))
        .await
        .map_err(describe)?
}

#[tauri::command]
fn set_language(state: State<'_, Arc<Preview>>, language: String) -> Result<(), String> {
    let _guard = state.read()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    settings.set_language(&language).map_err(describe)?;
    settings.save(&state.root).map_err(describe)?;
    state
        .shortcuts
        .set_language(language::Language::from_code(&language))
}

#[tauri::command]
fn set_font(state: State<'_, Arc<Preview>>, font: String) -> Result<(), String> {
    let _guard = state.read()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    settings.set_font(&font).map_err(describe)?;
    settings.save(&state.root).map_err(describe)
}

#[tauri::command]
fn appearance(
    state: State<'_, Arc<Preview>>,
    theme: String,
    animations: Option<bool>,
) -> Result<(), String> {
    let _guard = state.read()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    settings
        .set_appearance(&theme, animations)
        .map_err(describe)?;
    settings.save(&state.root).map_err(describe)
}

#[tauri::command]
async fn add_game(state: State<'_, Arc<Preview>>) -> Result<Option<i64>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("Игра", &["exe"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path();
    let folder = path
        .parent()
        .and_then(|p| p.to_str())
        .ok_or("Некорректная папка")?;
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Нет названия")?;
    let exe = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Нет файла")?;
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.add_game(title, folder, exe))
        .map(Some)
        .map_err(describe)
}

#[tauri::command]
fn remove_session(
    state: State<'_, Arc<Preview>>,
    expected: fluo_core::Session,
) -> Result<(), String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.remove_session(&expected))
        .map_err(describe)
}

#[tauri::command]
fn edit_game(state: State<'_, Arc<Preview>>, game: i64, edit: GamePatch) -> Result<bool, String> {
    let _guard = state.read()?;
    let saved = Library::open(&state.root)
        .and_then(|mut db| db.patch_game(game, &edit))
        .map_err(describe)?;
    if saved {
        state.discord.wake();
        state.auto_sync.wake();
    }
    Ok(saved)
}

#[tauri::command]
fn library_options(state: State<'_, Arc<Preview>>, options: LibraryOptions) -> Result<(), String> {
    let _guard = state.read()?;
    let mut settings = Settings::load(&state.root).map_err(describe)?;
    settings.set_library_options(&options);
    settings.save(&state.root).map_err(describe)
}

#[tauri::command]
fn change_game(
    state: State<'_, Arc<Preview>>,
    game: i64,
    change: fluo_core::QuickChange,
) -> Result<(), String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.change_game(game, change))
        .map_err(describe)?;
    state.discord.wake();
    state.auto_sync.wake();
    Ok(())
}

#[tauri::command]
async fn older_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    folder: String,
) -> Result<fluo_core::OlderArt, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        Library::inspect(&owner.root)
            .and_then(|db| db.older_art(game, &folder))
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn remove_entry(
    state: State<'_, Arc<Preview>>,
    game: i64,
    exclude: bool,
    media_folder: Option<String>,
    older_stamp: Option<String>,
) -> Result<Option<String>, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        owner.remove_entry(game, exclude, media_folder, older_stamp)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
fn create_collection(
    state: State<'_, Arc<Preview>>,
    name: String,
    game: Option<i64>,
) -> Result<i64, String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.create_collection_for(&name, game))
        .map_err(describe)
}

#[tauri::command]
fn rename_collection(
    state: State<'_, Arc<Preview>>,
    collection: i64,
    name: String,
) -> Result<(), String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.rename_collection(collection, &name))
        .map_err(describe)
}

#[tauri::command]
fn delete_collection(state: State<'_, Arc<Preview>>, collection: i64) -> Result<(), String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.delete_collection(collection))
        .map_err(describe)
}

#[tauri::command]
fn membership(
    state: State<'_, Arc<Preview>>,
    collection: i64,
    game: i64,
    add: bool,
) -> Result<(), String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.set_member(collection, game, add))
        .map_err(describe)
}

#[tauri::command]
async fn read_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    kind: ArtKind,
) -> Result<tauri::ipc::Response, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        Library::inspect(&owner.root)
            .and_then(|db| db.art_bytes(&owner.root, game, kind))
            .map(tauri::ipc::Response::new)
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn choose_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    kind: ArtKind,
    expected: ArtState,
) -> Result<bool, String> {
    let owner = Arc::clone(state.inner());
    let lang = {
        let _guard = owner.read()?;
        let settings = Settings::load(&owner.root).map_err(describe)?;
        language::Language::from_code(&settings.appearance().language)
    };
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title(lang.tr(match kind {
            ArtKind::Cover => "Выберите обложку",
            ArtKind::Banner => "Выберите баннер",
        }))
        .add_filter(lang.tr("Изображение"), &["png", "jpg", "jpeg", "webp"])
        .pick_file()
        .await
    else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.read()?;
        Library::open(&owner.root)
            .and_then(|mut db| {
                db.import_art_if_current(&owner.root, game, kind, file.path(), &expected)
            })
            .map(|()| true)
            .map_err(describe)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
fn clear_art(
    state: State<'_, Arc<Preview>>,
    game: i64,
    kind: ArtKind,
    expected: ArtState,
) -> Result<(), String> {
    let _guard = state.read()?;
    Library::open(&state.root)
        .and_then(|mut db| db.clear_art(game, kind, &expected))
        .map_err(describe)
}

#[tauri::command]
async fn create_backup(state: State<'_, Arc<Preview>>, screenshots: bool) -> Result<Value, String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = owner.exclusive()?;
        let dir = Location::Backup
            .prepare_in(&owner.root, &owner.layout)
            .map_err(describe)?;
        let name = format!("Fluo-{}.fluobackup", profile::timestamp()?);
        let report =
            backup::create(&owner.root, &dir.join(&name), screenshots).map_err(describe)?;
        Ok(json!({"name":name,"report":report,"path":dir.join(&name)}))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn check_backup(
    state: State<'_, Arc<Preview>>,
    name: Option<String>,
) -> Result<Option<Value>, String> {
    let owner = Arc::clone(state.inner());
    owner.cancel()?;
    let dir = Location::Backup
        .display_path_in(&owner.root, &owner.layout)
        .map_err(describe)?;
    let path = if let Some(name) = name {
        if !name.starts_with("Fluo-")
            || !name.ends_with(".fluobackup")
            || name.contains(['/', '\\', ':'])
            || name.contains("..")
        {
            return Err("Неизвестный архив".into());
        }
        dir.join(name)
    } else {
        let mut picker =
            rfd::AsyncFileDialog::new().add_filter("Резервная копия Fluo", &["fluobackup"]);
        if dir.is_dir() {
            picker = picker.set_directory(&dir)
        }
        let Some(file) = picker.pick_file().await else {
            return Ok(None);
        };
        file.path().to_owned()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let report = owner.prepare(&path)?;
        Ok(Some(
            json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),"report":report,
                "previous":owner.layout.previous(&owner.root)}),
        ))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn apply_backup(state: State<'_, Arc<Preview>>, confirmed: bool) -> Result<(), String> {
    let owner = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        if confirmed {
            owner.restore()
        } else {
            owner.cancel()
        }
    })
    .await
    .map_err(describe)?
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?;
    let mut context = tauri::generate_context!();
    let scope = activation::scope(&context.config().identifier, &exe.canonicalize()?);
    context.config_mut().identifier = scope;
    let inbox = Arc::new(activation::Inbox::default());
    if let Some(game) =
        activation::parse_play(std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()))
    {
        inbox.request(game);
    }
    let requests = Arc::clone(&inbox);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(move |app, args, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            if let Some(game) = activation::parse_play(args) {
                requests.request(game);
            }
        }))
        .manage(inbox)
        .manage(placement::WebviewMemory::default())
        .manage(placement::UnsavedEdits::default())
        .on_window_event(placement::on_event)
        .setup(|app| {
            // Preview builds must never discover or migrate an installed Fluo profile.
            let paths = profile::launch_paths(&std::env::current_exe()?, || app.path().local_data_dir().ok());
            let (layout,root) = match paths {
                Ok(paths)=>paths,
                Err(_) => {
                    rfd::MessageDialog::new()
                        .set_title("Fluo")
                        .set_level(rfd::MessageLevel::Error)
                        .set_description("Не удалось открыть профиль Fluo. Проверьте доступ к папке приложения и данным пользователя.\n\nUnable to open the Fluo profile. Check access to the application and user data folders.")
                        .show();
                    app.handle().exit(1);
                    return Ok(());
                }
            };
            // Tauri normally creates the window before setup and panics on
            // failure. Handle that error before opening or migrating any data.
            // The release runtime displays its own English dialog if asked
            // to create a WebView without WebView2. Probe before the call
            // and keep the same recovery path for other creation errors.
            if tauri::webview_version().is_err()
                || tauri::WebviewWindowBuilder::from_config(
                    app.handle(),
                    &placement::initial(app, &root),
                )
                .and_then(|builder| builder.build())
                .is_err()
            {
                let result = rfd::MessageDialog::new()
                    .set_title("Fluo")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(profile::runtime_message(&root))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show();
                if result == rfd::MessageDialogResult::Yes && windows::open_runtime_page().is_err()
                {
                    rfd::MessageDialog::new()
                        .set_title("Fluo")
                        .set_description(windows::WEBVIEW_PAGE)
                        .show();
                }
                app.handle().exit(2);
                return Ok(());
            }
            let owner = match Preview::open_at(root.clone(),layout) {
                Ok(owner) => Arc::new(owner),
                Err(err) => {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    rfd::MessageDialog::new()
                        .set_title("Fluo")
                        .set_level(rfd::MessageLevel::Error)
                        .set_description(profile::failure_message(&root, err.as_ref()))
                        .show();
                    app.handle().exit(1);
                    return Ok(());
                }
            };
            owner.discord.start(Arc::downgrade(&owner))?;
            owner.shortcuts.start(Arc::downgrade(&owner))?;
            owner.auto_sync.start(Arc::downgrade(&owner))?;
            app.manage(owner);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            activation::watch_shortcuts,
            activation::create_game_shortcut,
            snapshot,
            placement::mark_unsaved_edits,
            about::preview_info,
            release::check_official_release,
            release::release_preferences,
            release::open_releases,
            about::open_preview_folder,
            about::open_project,
            remove_session,
            shortcuts::window_preferences,
            shortcuts::game_window,
            shortcuts::close_game,
            shortcuts::list_game_windows,
            shortcuts::select_game_window,
            shortcuts::scaling_profiles,
            shortcuts::set_upscaler_enabled,
            shortcuts::save_scaling,
            shortcuts::choose_scaling,
            shortcuts::delete_scaling,
            shortcuts::save_shortcuts,
            shortcuts::save_overlay,
            shortcuts::save_screenshots,
            shortcuts::screenshots_folder,
            discord::discord_status,
            discord::set_discord,
            appearance,
            set_language,
            set_font,
            add_game,
            scan::folder::pick_game_folder,
            scan::folder::cancel_game_folder,
            scan::folder::apply_game_folder,
            scan::scan_options,
            scan::relocation::preview_paths,
            scan::relocation::cancel_paths,
            scan::relocation::confirm_paths,
            scan::pick_folders,
            scan::remove_folder,
            scan::set_depth,
            scan::set_schedule,
            scan::scan_library,
            scan::cancel_scan,
            scan::apply_scan,
            scan::keep_steam_game,
            edit_game,
            change_game,
            older_art,
            remove_entry,
            library_options,
            statistics::statistics,
            statistics::change_stats,
            statistics::disk_usage,
            statistics::cancel_disk_usage,
            create_collection,
            rename_collection,
            delete_collection,
            membership,
            gallery::screenshots,
            gallery::screenshot_image,
            gallery::screenshot_png,
            gallery::open_screenshot_folder,
            gallery::reveal_screenshot,
            gallery::screenshot_banner,
            gallery::remove_screenshot,
            gallery::import_screenshots,
            read_art,
            choose_art,
            clear_art,
            vndb::media::replace_vn_art,
            vndb::media::reset_vn_art,
            vndb::frames::vn_banner_keys,
            vndb::frames::preview_vn_banner,
            vndb::frames::list_edition_art,
            vndb::frames::preview_edition_art,
            vndb::frames::save_art_preview,
            steamgrid::grid_key_status,
            steamgrid::grid_key_save,
            steamgrid::grid_key_remove,
            steamgrid::grid_search,
            steamgrid::grid_images,
            steamgrid::grid_preview,
            steamgrid::grid_save,
            steamgrid::grid_close,
            vndb::frames::discard_art_preview,
            create_backup,
            backups::check_scheduled_backup,
            backups::backup_preferences,
            backups::save_backup_preferences,
            backups::backup_destination,
            check_backup,
            apply_backup,
            vndb::media::vn_art_status,
            vndb::media::fetch_vn_art,
            vndb::account::vn_account_status,
            vndb::account::background::vn_automatic,
            vndb::account::background::set_vn_automatic,
            vndb::account::compare_vn_list,
            vndb::account::review::vn_sync_queue,
            vndb::account::review::vn_sync_summary,
            vndb::account::review::vn_sync_activity,
            vndb::account::review::reset_vn_sync,
            vndb::account::removal::remove_vn_from_list,
            vndb::account::review::apply_vn_review,
            vndb::account::review::discard_vn_review,
            vndb::account::review::send_vn_queue,
            vndb::account::review::set_vn_playtime,
            vndb::account::review::vn_notes,
            vndb::account::review::edit_vn_notes,
            vndb::account::verify_vn_account,
            vndb::account::disconnect_vn_account,
            vndb::selected_edition,
            vndb::cast::vn_cast,
            vndb::cast::open_vn_entry,
            vndb::queue::vndb_status,
            vndb::queue::set_vndb,
            vndb::queue::start_vndb_queue,
            vndb::queue::stop_vndb_queue,
            translation::translation_state,
            translation::set_translation,
            translation::translate_description,
            translation::cancel_translation,
            translation::clear_translation_cache,
            vndb::fetch_editions,
            vndb::choose_edition,
            vndb::find_vn,
            vndb::cancel_vn,
            vndb::vn_info,
            vndb::bind_vn,
            vndb::unbind_vn,
            play::launch_options,
            play::preview_locale,
            play::locale_tool_status,
            play::plan_locale_profile,
            play::add_locale_profile,
            play::steam_client,
            scan::detect_launch_files,
            scan::cancel_launch_detection,
            play::open_game_folder,
            play::open_game_steam,
            play::open_game_vndb,
            play::change_tracking,
            play::change_locale,
            play::set_reading,
            play::stop_reading,
            play::pick_launch_path,
            play::set_launch_options,
            play::play,
            play::resume_game
        ])
        .build(context)?;
    // The Tauri plugin has forwarded same-executable requests during build.
    // Reserve the legacy session before setup reads the profile on Ready.
    let _legacy = match activation::legacy::acquire() {
        Ok(owner) => owner,
        Err(error) => {
            let text = if error.kind() == std::io::ErrorKind::WouldBlock {
                "Закройте другую копию Fluo и повторите запуск.\n\nClose the other Fluo instance and try again."
            } else {
                "Не удалось проверить, запущена ли другая копия Fluo.\n\nCould not check for another Fluo instance."
            };
            rfd::MessageDialog::new()
                .set_title("Fluo")
                .set_level(rfd::MessageLevel::Error)
                .set_description(text)
                .show();
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit)
            && let Some(owner) = app.try_state::<Arc<Preview>>()
        {
            owner.shortcuts.stop();
            owner.discord.stop();
            owner.auto_sync.stop(&owner);
        }
    });
    Ok(())
}
