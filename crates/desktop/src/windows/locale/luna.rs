//! Locate LunaTranslator's bundled locale tools without asking the shell to
//! launch, repair or update its shortcuts.
use ::windows::{
    Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW, GetLogicalDrives},
        System::{Com::CoTaskMemFree, WindowsProgramming::DRIVE_FIXED},
        UI::Shell::{
            FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs,
            FOLDERID_PublicDesktop, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        },
    },
    core::{GUID, HSTRING},
};
use fluo_core::launch::{local_directory, tool_path};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

fn known_folder(id: GUID) -> Option<PathBuf> {
    // SAFETY: Windows allocates a terminated path on success. Copy it before
    // freeing the allocation, including when its text is not valid UTF-16.
    unsafe {
        let path = SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let dir = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        dir.map(PathBuf::from)
    }
}

fn fixed_drives() -> Vec<PathBuf> {
    // SAFETY: the bitmask has one bit per drive and each HSTRING is live for the call.
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, letter)| format!("{letter}:\\"))
        .filter(|root| unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) == DRIVE_FIXED })
        .map(PathBuf::from)
        .collect()
}

fn validate(root: &Path) -> Option<PathBuf> {
    tool_path(&root.join("LunaTranslator.exe")).ok()?;
    let dir = root.join("files/Locale");
    local_directory(&dir).ok()?;
    Some(dir)
}

fn shortcut(folder: &Path) -> Option<PathBuf> {
    local_directory(folder).ok()?;
    let mut pending = vec![(folder.to_owned(), 0)];
    // A redirected Desktop may contain entire game collections. Bound the work
    // and never descend through junctions or ordinary symbolic links.
    let mut remaining = 4096usize;
    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries {
            remaining = remaining.checked_sub(1)?;
            let Ok(entry) = entry else { continue };
            let Ok(info) = entry.metadata() else { continue };
            if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                continue;
            }
            if info.is_dir() {
                if depth < 4 {
                    pending.push((entry.path(), depth + 1))
                }
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.ends_with(".lnk")
                && name.contains("luna")
                && let Some(target) = crate::activation::link::target(&entry.path())
                && target
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("LunaTranslator.exe"))
                && let Some(dir) = target.parent().and_then(validate)
            {
                return Some(dir);
            }
        }
    }
    None
}

fn find(folders: &[PathBuf], drives: &[PathBuf], local: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = folders.iter().find_map(|folder| shortcut(folder)) {
        return Some(dir);
    }
    for drive in drives {
        for prefix in ["", "Programs", "Program Files", "Tools", "Games"] {
            if let Some(dir) = validate(&drive.join(prefix).join("LunaTranslator")) {
                return Some(dir);
            }
        }
    }
    validate(&local?.join("LunaTranslator"))
}

pub(super) fn directory() -> Option<PathBuf> {
    static CACHE: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().ok()?;
    if let Some((at, dir)) = &*cache
        && at.elapsed() < Duration::from_secs(60)
    {
        return dir
            .as_ref()
            .and_then(|path| validate(path.parent()?.parent()?));
    }
    let folders: Vec<_> = [
        FOLDERID_Programs,
        FOLDERID_CommonPrograms,
        FOLDERID_Desktop,
        FOLDERID_PublicDesktop,
    ]
    .into_iter()
    .filter_map(known_folder)
    .collect();
    let result = find(
        &folders,
        &fixed_drives(),
        known_folder(FOLDERID_LocalAppData).as_deref(),
    );
    *cache = Some((Instant::now(), result.clone()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn portable(root: &Path) -> PathBuf {
        let locale = root.join("files/Locale");
        fs::create_dir_all(&locale).unwrap();
        fs::write(root.join("LunaTranslator.exe"), []).unwrap();
        locale
    }

    #[test]
    fn reads_shortcut_target_without_executing_or_rewriting_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Programs/翻訳");
        fs::create_dir_all(&folder).unwrap();
        let app = dir.path().join("カスタム 旅");
        let locale = portable(&app);
        let target = app.join("LunaTranslator.exe");
        let lnk = crate::activation::link::save(&folder, &target, &target, "Luna переводчик", 17)
            .unwrap();
        let bytes = fs::read(&lnk).unwrap();
        let found = find(&[dir.path().join("Programs")], &[], None).unwrap();
        assert_eq!(
            fs::canonicalize(found).unwrap(),
            fs::canonicalize(locale).unwrap()
        );
        assert_eq!(fs::read(&lnk).unwrap(), bytes);
    }

    #[test]
    fn checks_all_standard_directories_and_requires_both_files_and_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("Programs/LunaTranslator");
        fs::create_dir_all(apps.join("files/Locale")).unwrap();
        let drive = [dir.path().to_path_buf()];
        assert!(find(&[], &drive, None).is_none());
        let local = portable(&dir.path().join("Local/LunaTranslator"));
        assert_eq!(
            find(&[], &drive, Some(&dir.path().join("Local"))),
            Some(local)
        );
        let base = portable(&dir.path().join("Games/LunaTranslator"));
        assert_eq!(
            find(&[], &drive, Some(&dir.path().join("Local"))),
            Some(base)
        );
    }

    #[test]
    fn ignores_broken_links_and_shortcuts_for_different_programs() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Other");
        portable(&app);
        fs::write(dir.path().join("broken Luna.lnk"), b"broken").unwrap();
        let target = app.join("other.exe");
        fs::write(&target, []).unwrap();
        crate::activation::link::save(dir.path(), &target, &target, "LUNA", 25).unwrap();
        assert_eq!(find(&[dir.path().to_path_buf()], &[], None), None);
    }
}
