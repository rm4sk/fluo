//! Run with the pinned reference and synthetic paths only. No runtime override
//! for preview builds is needed to exercise the stable layout.
use super::{Layout, Library, Preview, Settings, backup};
use fluo_core::locations::Location;
use std::{fs, path::Path};

#[path = "../../../fluo-core/tests/upstream/reference.rs"]
mod fixture;

fn verify(root: &Path) {
    let data = Library::inspect(root).unwrap().snapshot().unwrap();
    assert_eq!(data.games.len(), 1);
    assert_eq!(data.sessions.len(), 1);
    assert_eq!(data.collections.len(), 1);
    assert_eq!(
        (data.games[0].total_seconds, data.games[0].chars_read),
        (123, 42)
    );
    assert_eq!(Settings::load(root).unwrap().appearance().theme, "Peony");
}

#[test]
#[ignore = "requires full Git history, Windows x64, PowerShell 7, .NET 8 SDK and NuGet"]
fn upstream_171_stable_profiles() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    fixture::build_reference(dir);
    fixture::reference(dir, "Seed");
    let seed = dir.join("Тест Seed 旅");
    let archive = dir.join("from-seed.fluobackup");
    backup::create(&seed, &archive, true).unwrap();

    for portable in [true, false] {
        let area = tempfile::tempdir_in(dir).unwrap();
        let base = area.path();
        let app = base.join("Приложение 旅");
        let local = base.join("Local");
        fs::create_dir(&app).unwrap();
        fs::create_dir(&local).unwrap();
        if portable {
            fs::write(app.join("portable.txt"), b"").unwrap();
        }
        let paths = |app: &Path| {
            Layout::stable(&app.join("Fluo.exe"), || {
                assert!(!portable);
                Some(local.clone())
            })
            .unwrap()
        };
        let (layout, root) = paths(&app);
        assert_eq!(
            root,
            if portable {
                app.join("Data")
            } else {
                local.join("Fluo")
            }
        );
        let owner = Preview::open_at(root.clone(), layout.clone()).unwrap();
        owner.prepare(&archive).unwrap();
        owner.restore().unwrap();
        verify(&root);
        let folder = Location::Backup.prepare_in(&root, &layout).unwrap();
        assert_eq!(folder, root.join("Backups"));
        let saved = folder.join("copy.fluobackup");
        backup::create(&root, &saved, true).unwrap();
        let before = fs::read(&saved).unwrap();
        owner.prepare(&saved).unwrap();
        owner.restore().unwrap();
        verify(&layout.previous(&root));
        drop(owner);

        let next = if portable {
            let moved = base.join("Новое место 旅");
            fs::rename(&app, &moved).unwrap();
            moved
        } else {
            app
        };
        let (layout, reopened) = paths(&next);
        assert_eq!(reopened, if portable { next.join("Data") } else { root });
        let owner = Preview::open_at(reopened.clone(), layout).unwrap();
        verify(&reopened);
        assert_eq!(
            fs::read(reopened.join("Backups/copy.fluobackup")).unwrap(),
            before
        );
        assert!(!next.join("PreviewData").exists());
        drop(owner);

        // The reference reader accepts only a fixed directory under the lab.
        let rollback = dir.join("Тест Rollback 旅");
        fs::rename(&reopened, &rollback).unwrap();
        fixture::reference(dir, "Rollback");
        fs::rename(rollback, reopened).unwrap();
    }
}
