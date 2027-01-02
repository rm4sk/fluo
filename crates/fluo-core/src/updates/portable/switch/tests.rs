use super::*;
use std::io::Cursor;

struct Lab {
    dir: TempDir,
    legacy: Original,
    update: Stage,
}

impl Lab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        fs::create_dir(app.join("Upscaler")).unwrap();
        fs::create_dir(app.join("Data")).unwrap();
        fs::write(app.join("portable.txt"), b"mine").unwrap();
        fs::write(app.join("Data/library.db"), b"before").unwrap();
        fs::write(app.join("personal.txt"), b"unrelated").unwrap();

        let folder = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        let mut legacy = Original::empty(tempfile::tempdir().unwrap());
        legacy
            .retained
            .push(("guide.html".into(), fingerprint(b"guide")));
        fs::write(app.join("guide.html"), b"guide").unwrap();
        for path in [folder.path(), legacy.folder.path()] {
            fs::create_dir(path.join("Upscaler")).unwrap();
        }
        for name in ["runtime.dll", "Upscaler/createdump.exe"] {
            for path in [app, legacy.folder.path()] {
                fs::write(path.join(name), b"original").unwrap();
            }
            legacy.runtime.push((name.into(), fingerprint(b"original")));
        }
        for (i, name) in FILES.iter().enumerate() {
            if [0, 2, 5].contains(&i) {
                let bytes = format!("old {name}");
                fs::write(app.join(name), &bytes).unwrap();
                fs::write(legacy.folder.path().join(name), &bytes).unwrap();
                legacy.files[i] = Some(fingerprint(bytes.as_bytes()));
            }
            let bytes = format!("new {name}");
            fs::write(folder.path().join(name), &bytes).unwrap();
            files.push(fingerprint(bytes.as_bytes()));
        }
        Self {
            dir,
            legacy,
            update: Stage { folder, files },
        }
    }

    fn change(&self, target: Target) -> Result<()> {
        self.legacy.switch(self.dir.path(), &self.update, target)
    }

    fn check(&self, target: Target) {
        let app = self.dir.path();
        assert!(!app.join(PENDING).exists());
        for (i, name) in FILES.iter().enumerate() {
            let path = app.join(name);
            if target == Target::Original && self.legacy.files[i].is_none() {
                assert!(!path.exists());
            } else {
                let prefix = if target == Target::Original {
                    "old"
                } else {
                    "new"
                };
                assert_eq!(
                    fs::read_to_string(path).unwrap(),
                    format!("{prefix} {name}")
                );
            }
        }
        assert_eq!(fs::read(app.join("personal.txt")).unwrap(), b"unrelated");
        assert_eq!(fs::read(app.join("portable.txt")).unwrap(), b"mine");
        assert_eq!(fs::read(app.join("guide.html")).unwrap(), b"guide");
        for (name, _) in &self.legacy.runtime {
            if target == Target::Original {
                assert_eq!(fs::read(app.join(name)).unwrap(), b"original");
            } else {
                assert!(!app.join(name).exists());
            }
        }
    }
}

fn fingerprint(bytes: &[u8]) -> Fingerprint {
    Fingerprint {
        size: bytes.len() as u64,
        hash: Sha256::digest(bytes).into(),
    }
}

#[test]
fn retry_and_reverse_after_every_interruption() {
    for from in [Target::Original, Target::Update] {
        let to = if from == Target::Original {
            Target::Update
        } else {
            Target::Original
        };
        for stop in 0..=FILES.len() + 2 {
            for retry in [from, to] {
                let lab = Lab::new();
                lab.change(from).unwrap();
                let app = lab.dir.path();
                fs::write(app.join("Data/library.db"), b"latest").unwrap();
                let result = lab
                    .legacy
                    .run(app, Mode::Portable, &lab.update, to, |step| {
                        if step == stop {
                            return Err(MISMATCH);
                        }
                        Ok(())
                    });
                assert!(result.is_err());
                assert!(!app.join("Fluo.exe").exists());
                assert!(app.join(PENDING).is_file());
                lab.change(retry).unwrap();
                lab.change(retry).unwrap();
                lab.check(retry);
                assert_eq!(fs::read(app.join("Data/library.db")).unwrap(), b"latest");
            }
        }
    }
}

#[test]
fn refuses_local_edits_and_incomplete_installations_before_parking() {
    for name in [
        "README.md",
        "runtime.dll",
        "NOTICES.txt",
        PENDING,
        "Upscaler/Fluo.Upscaler.exe",
    ] {
        let lab = Lab::new();
        let app = lab.dir.path();
        fs::write(app.join(name), b"my file").unwrap();
        assert!(lab.change(Target::Update).is_err());
        assert_eq!(fs::read(app.join(name)).unwrap(), b"my file");
        assert_eq!(fs::read(app.join("Fluo.exe")).unwrap(), b"old Fluo.exe");
    }
    let lab = Lab::new();
    let app = lab.dir.path();
    fs::remove_file(app.join("portable.txt")).unwrap();
    assert!(lab.change(Target::Update).is_err());
    assert!(!app.join(PENDING).exists());
}

#[test]
fn requires_a_verified_stage_and_an_idle_portable_profile() {
    let lab = Lab::new();
    let app = lab.dir.path();
    let lock = File::create(app.join("Fluo.portable.lock")).unwrap();
    lock.lock().unwrap();
    assert!(lab.change(Target::Update).is_err());
    drop(lock);
    fs::write(lab.update.path().join("LICENSE"), b"tampered").unwrap();
    assert!(lab.change(Target::Update).is_err());
    lab.check(Target::Original);
    assert!(Original::from_171(Cursor::new(b"wrong zip"), app).is_err());
}

struct InstalledLab {
    files: Lab,
    local: TempDir,
}

impl InstalledLab {
    fn new() -> Self {
        let files = Lab::new();
        let app = files.dir.path();
        fs::remove_file(app.join("portable.txt")).unwrap();
        fs::write(app.join("unins001.exe"), b"uninstaller").unwrap();
        fs::write(app.join("unins001.dat"), b"ownership").unwrap();
        let local = tempfile::tempdir().unwrap();
        fs::create_dir(local.path().join("Fluo")).unwrap();
        Self { files, local }
    }

    fn change(&self, name: &str, local: &Path, target: Target) -> Result<()> {
        self.files.legacy.switch_installed(
            &self.files.dir.path().join(name),
            local,
            &self.files.update,
            target,
        )
    }
}

#[test]
fn installed_switch_preserves_uninstall_log_and_latest_separate_profile() {
    let lab = InstalledLab::new();
    let app = lab.files.dir.path();
    let local = lab.local.path();
    let data = local.join("Fluo/library.db");
    fs::write(&data, b"before").unwrap();
    lab.change("unins001.exe", local, Target::Update).unwrap();
    lab.files.update.verify(app).unwrap();
    assert_eq!(fs::read(&data).unwrap(), b"before");
    fs::write(&data, b"after").unwrap();
    lab.change("unins001.exe", local, Target::Original).unwrap();
    assert_eq!(fs::read(&data).unwrap(), b"after");
    assert_eq!(fs::read(app.join("unins001.dat")).unwrap(), b"ownership");
    assert_eq!(fs::read(app.join("unins001.exe")).unwrap(), b"uninstaller");
    assert!(!app.join("portable.txt").exists());
    assert!(!app.join("LICENSE").exists());
    assert_eq!(fs::read(app.join("Fluo.exe")).unwrap(), b"old Fluo.exe");
}

#[test]
fn installed_switch_requires_the_registered_pair_and_an_idle_separate_profile() {
    let lab = InstalledLab::new();
    let app = lab.files.dir.path();
    let local = lab.local.path();
    let change = || lab.change("unins001.exe", local, Target::Update);
    for path in [
        local.join("Fluo.lock"),
        app.join("unins001.dat"),
        app.join("unins001.exe"),
    ] {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .unwrap();
        file.lock().unwrap();
        assert!(change().is_err());
    }
    for name in ["portable.txt", "FluoPreview.id", "FluoPreview.build"] {
        fs::write(app.join(name), b"other layout").unwrap();
        assert!(change().is_err());
        fs::remove_file(app.join(name)).unwrap();
    }
    fs::write(app.join("unins000.exe"), b"no matching log").unwrap();
    for name in ["wrong.exe", "unins00x.exe"] {
        fs::write(app.join(name), b"unexpected").unwrap();
        fs::write(app.join(name).with_extension("dat"), b"unrelated").unwrap();
    }
    for name in ["unins000.exe", "wrong.exe", "unins00x.exe", "unins001.dat"] {
        assert!(lab.change(name, local, Target::Update).is_err());
    }
    assert!(lab.change("unins001.exe", app, Target::Update).is_err());
    fs::write(app.join("unins001.dat"), b"").unwrap();
    assert!(change().is_err());
    assert!(!app.join(PENDING).exists());
    assert_eq!(fs::read(app.join("Fluo.exe")).unwrap(), b"old Fluo.exe");
}

#[test]
fn installed_switch_recovers_in_either_direction_without_a_portable_marker() {
    for (from, to) in [
        (Target::Original, Target::Update),
        (Target::Update, Target::Original),
    ] {
        for stop in 0..=FILES.len() + 2 {
            for retry in [from, to] {
                let lab = InstalledLab::new();
                let app = lab.files.dir.path();
                let local = lab.local.path();
                let owner = app.join("unins001.exe");
                let mode = Mode::Installed {
                    uninstaller: &owner,
                    local,
                };
                lab.change("unins001.exe", local, from).unwrap();
                let result = lab
                    .files
                    .legacy
                    .run(app, mode, &lab.files.update, to, |step| {
                        if step == stop {
                            return Err(MISMATCH);
                        }
                        Ok(())
                    });
                assert!(result.is_err());
                assert!(!app.join("Fluo.exe").exists());
                assert!(app.join(PENDING).is_file());
                lab.change("unins001.exe", local, retry).unwrap();
                assert!(!app.join("portable.txt").exists());
                assert_eq!(fs::read(app.join("unins001.dat")).unwrap(), b"ownership");
                assert!(!app.join(PENDING).exists());
                if retry == Target::Update {
                    lab.files.update.verify(app).unwrap();
                } else {
                    assert_eq!(fs::read(app.join("Fluo.exe")).unwrap(), b"old Fluo.exe");
                    assert!(!app.join("LICENSE").exists());
                }
            }
        }
    }
}

#[test]
fn installed_switch_rejects_partly_replaced_files_without_a_pending_marker() {
    let lab = InstalledLab::new();
    let app = lab.files.dir.path();
    fs::copy(
        lab.files.update.path().join("Fluo.exe"),
        app.join("Fluo.exe"),
    )
    .unwrap();
    assert!(
        lab.change("unins001.exe", lab.local.path(), Target::Update)
            .is_err()
    );
    assert_eq!(fs::read(app.join("README.md")).unwrap(), b"old README.md");
    assert!(!app.join(PENDING).exists());
}

#[test]
fn rollback_preserves_edits_to_shipped_files_and_detects_a_missing_dependency() {
    let lab = Lab::new();
    lab.change(Target::Update).unwrap();
    let app = lab.dir.path();
    fs::write(app.join("LICENSE"), b"updated by owner").unwrap();
    assert!(lab.change(Target::Original).is_err());
    assert_eq!(fs::read(app.join("LICENSE")).unwrap(), b"updated by owner");
    fs::write(app.join("LICENSE"), b"new LICENSE").unwrap();
    fs::remove_file(app.join("guide.html")).unwrap();
    assert!(lab.change(Target::Original).is_err());
    lab.update.verify(app).unwrap();
}

#[test]
fn runtime_retirement_is_exact_and_rejects_damaged_or_edited_copies() {
    let lab = Lab::new();
    let app = lab.dir.path();
    let custom = app.join("custom.dll");
    fs::write(&custom, b"keep me").unwrap();
    let library = app.join("runtime.dll");
    fs::remove_file(&library).unwrap();
    assert!(lab.change(Target::Update).is_err());
    assert!(!app.join(PENDING).exists());
    fs::write(&library, b"original").unwrap();
    lab.change(Target::Update).unwrap();
    lab.check(Target::Update);
    fs::write(&library, b"local edit").unwrap();
    assert!(lab.change(Target::Original).is_err());
    assert_eq!(fs::read(&library).unwrap(), b"local edit");
    fs::remove_file(&library).unwrap();
    fs::write(lab.legacy.folder.path().join("runtime.dll"), b"broken").unwrap();
    assert!(lab.change(Target::Original).is_err());
    lab.check(Target::Update);
    assert_eq!(fs::read(custom).unwrap(), b"keep me");
}

#[test]
fn complete_robocopy_overlay_can_be_retired_and_rolled_back() {
    let lab = Lab::new();
    let app = lab.dir.path();
    for name in FILES {
        fs::copy(lab.update.path().join(name), app.join(name)).unwrap();
    }
    lab.change(Target::Update).unwrap();
    lab.check(Target::Update);
    lab.change(Target::Original).unwrap();
    lab.check(Target::Original);
}

#[cfg(windows)]
#[test]
fn blocked_replacement_and_manual_edit_during_recovery() {
    use std::os::windows::fs::OpenOptionsExt;
    let lab = Lab::new();
    let app = lab.dir.path();
    let readme = app.join("README.md");
    // Permit verification reads, deny the atomic replace while this file is open.
    let reader = File::options()
        .read(true)
        .share_mode(1)
        .open(&readme)
        .unwrap();
    assert!(lab.change(Target::Update).is_err());
    assert!(app.join(PENDING).is_file());
    assert!(!app.join("Fluo.exe").exists());
    drop(reader);
    fs::write(&readme, b"local fix").unwrap();
    assert!(lab.change(Target::Original).is_err());
    assert_eq!(fs::read(&readme).unwrap(), b"local fix");
    fs::write(&readme, b"old README.md").unwrap();
    lab.change(Target::Original).unwrap();
    lab.check(Target::Original);
}

#[cfg(windows)]
#[test]
fn rejects_junction_even_if_every_file_matches() {
    let lab = Lab::new();
    let app = lab.dir.path();
    let outside = tempfile::tempdir().unwrap();
    fs::rename(app.join("Upscaler"), outside.path().join("target")).unwrap();
    let status = std::process::Command::new("powershell.exe")
        .current_dir(app).env("FLUO_TEST_TARGET", outside.path().join("target"))
        .args(["-NonInteractive", "-NoProfile", "-Command",
            "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path ./Upscaler -Target $env:FLUO_TEST_TARGET | Out-Null"])
        .status().unwrap();
    assert!(status.success());
    assert!(lab.change(Target::Update).is_err());
    assert!(!app.join(PENDING).exists());
    assert_eq!(
        fs::read(outside.path().join("target/Fluo.Upscaler.exe")).unwrap(),
        b"old Upscaler/Fluo.Upscaler.exe"
    );
    fs::remove_dir(app.join("Upscaler")).unwrap();
}

#[test]
fn runtime_locale_subdirs_are_pruned_on_upgrade_restored_on_rollback_and_keep_user_files() {
    let mut lab = Lab::new();
    let app = lab.dir.path();
    let ru = app.join("ru");
    let ja = app.join("ja");
    fs::create_dir(&ru).unwrap();
    fs::create_dir(&ja).unwrap();
    fs::create_dir(lab.legacy.folder.path().join("ru")).unwrap();
    fs::create_dir(lab.legacy.folder.path().join("ja")).unwrap();
    for name in ["ru/Fluo.resources.dll", "ja/Fluo.resources.dll"] {
        fs::write(app.join(name), b"original").unwrap();
        fs::write(lab.legacy.folder.path().join(name), b"original").unwrap();
        lab.legacy
            .runtime
            .push((name.into(), fingerprint(b"original")));
    }
    // User placed a custom note inside ru/, while ja/ contains only legacy runtime files.
    fs::write(ru.join("custom.txt"), b"keep").unwrap();

    lab.change(Target::Update).unwrap();
    lab.check(Target::Update);
    assert!(
        !ja.exists(),
        "empty legacy locale directory should be removed"
    );
    assert!(
        ru.is_dir(),
        "locale directory with user file must be preserved"
    );
    assert_eq!(fs::read(ru.join("custom.txt")).unwrap(), b"keep");

    lab.change(Target::Original).unwrap();
    lab.check(Target::Original);
    assert_eq!(
        fs::read(ja.join("Fluo.resources.dll")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read(ru.join("Fluo.resources.dll")).unwrap(),
        b"original"
    );
    assert_eq!(fs::read(ru.join("custom.txt")).unwrap(), b"keep");
}

#[cfg(windows)]
#[test]
fn installed_switch_handles_locked_file_and_recovers_on_all_users_layout() {
    use std::os::windows::fs::OpenOptionsExt;
    let lab = InstalledLab::new();
    let app = lab.files.dir.path();
    let local = lab.local.path();
    let readme = app.join("README.md");
    let holder = File::options()
        .read(true)
        .share_mode(1)
        .open(&readme)
        .unwrap();
    assert!(lab.change("unins001.exe", local, Target::Update).is_err());
    assert!(app.join(PENDING).is_file());
    assert!(!app.join("Fluo.exe").exists());
    drop(holder);
    // Retry to completion, then roll back cleanly.
    lab.change("unins001.exe", local, Target::Update).unwrap();
    lab.files.update.verify(app).unwrap();
    lab.change("unins001.exe", local, Target::Original).unwrap();
    assert_eq!(fs::read(app.join("Fluo.exe")).unwrap(), b"old Fluo.exe");
    assert_eq!(fs::read(app.join("unins001.dat")).unwrap(), b"ownership");
}
