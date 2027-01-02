use fluo_core::{
    Library, Settings,
    scanner::{Change, ScanOptions, Selection, executable_path},
};
use std::{fs, path::Path};

fn put(root: &Path, rel: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"dummy").unwrap();
}
fn options(dir: &Path) -> ScanOptions {
    ScanOptions {
        roots: vec![dir.join("games")],
        excluded: vec![],
        depth: 3,
    }
}
fn choose(row: usize, exe: usize) -> Selection {
    Selection {
        row,
        exe: Some(exe),
    }
}

#[test]
fn preview_does_not_write_and_repeating_import_is_idempotent() {
    let lab = tempfile::tempdir().unwrap();
    let mut db = Library::open(lab.path()).unwrap();
    let opts = options(lab.path());
    put(lab.path(), "games/Summer [eng]/bin/game.exe");
    put(lab.path(), "games/Install/setup.exe");
    let plan = db.preview_scan(&opts, || false).unwrap();
    assert!(db.snapshot().unwrap().games.is_empty());
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.rows[0].action, Change::Add);
    assert_eq!(plan.rows[0].title, "Summer");
    db.apply_scan(&plan, &[choose(0, 0)]).unwrap();
    assert!(db.apply_scan(&plan, &[choose(0, 0)]).is_err());
    let saved = db.snapshot().unwrap();
    assert_eq!(saved.games.len(), 1);
    assert_eq!(saved.games[0].exe.as_deref(), Some(r"bin\game.exe"));
    assert!(db.preview_scan(&opts, || false).unwrap().rows.is_empty());
}

#[test]
fn ambiguity_requires_explicit_choice_and_honors_the_alternate_executable() {
    let lab = tempfile::tempdir().unwrap();
    let mut db = Library::open(lab.path()).unwrap();
    put(lab.path(), "games/Novel/en.exe");
    put(lab.path(), "games/Novel/jpn.exe");
    let plan = db.preview_scan(&options(lab.path()), || false).unwrap();
    assert_eq!(plan.rows[0].suggested, None);
    assert!(
        db.apply_scan(&plan, &[Selection { row: 0, exe: None }])
            .is_err()
    );
    db.apply_scan(&plan, &[choose(0, 1)]).unwrap();
    assert_eq!(
        db.snapshot().unwrap().games[0].exe.as_deref(),
        Some("jpn.exe")
    );
}

#[test]
fn moved_game_keeps_its_unicode_launcher_after_a_patch_changes_case_and_size() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    let mut opts = options(root);
    put(root, "games/История/Данные/СТАРТ.exe");
    let initial = db.preview_scan(&opts, || false).unwrap();
    db.apply_scan(&initial, &[choose(0, 0)]).unwrap();
    let id = db.snapshot().unwrap().games[0].id;

    fs::rename(&opts.roots[0], root.join("offline")).unwrap();
    put(root, "new/ИСТОРИЯ/История.exe");
    put(root, "new/ИСТОРИЯ/данные/Старт.EXE");
    fs::write(root.join("new/ИСТОРИЯ/данные/Старт.EXE"), b"patched").unwrap();
    opts.roots = vec![root.join("new")];

    let plan = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(plan.rows.len(), 1);
    let row = &plan.rows[0];
    assert_eq!(row.action, Change::Move);
    assert_eq!(row.candidates.len(), 2);
    let chosen = row.suggested.unwrap();
    assert_eq!(row.candidates[chosen].relative, r"данные\Старт.EXE");
    db.apply_scan(&plan, &[choose(0, chosen)]).unwrap();
    let saved = db.snapshot().unwrap();
    assert_eq!(saved.games.len(), 1);
    assert_eq!(saved.games[0].id, id);
    assert_eq!(saved.games[0].exe.as_deref(), Some(r"данные\Старт.EXE"));
}

#[test]
fn conflicting_fingerprint_and_alternate_launcher_leave_both_originals_unmatched() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    let mut opts = options(root);
    opts.roots = vec![root.join("a"), root.join("b")];
    put(root, "a/Story/Story.exe");
    put(root, "b/Story/other.exe");
    let initial = db.preview_scan(&opts, || false).unwrap();
    db.apply_scan(&initial, &[choose(0, 0), choose(1, 0)])
        .unwrap();
    fs::rename(&opts.roots[0], root.join("offline-a")).unwrap();
    fs::rename(&opts.roots[1], root.join("offline-b")).unwrap();

    put(root, "new/Story/Story.exe");
    put(root, "new/Story/OTHER.exe");
    opts.roots = vec![root.join("new")];
    let plan = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(plan.rows.len(), 3);
    assert_eq!(plan.rows[0].action, Change::Add);
    assert_eq!(plan.rows[1].action, Change::Missing);
    assert_eq!(plan.rows[1].folder, root.join("a/Story"));
    assert_eq!(plan.rows[2].action, Change::Missing);
    assert_eq!(plan.rows[2].folder, root.join("b/Story"));

    // A second candidate with the same folder and a different set of launchers
    // must still find the unclaimed original, even after an ambiguous lookup.
    put(root, "second/Story/other.exe");
    opts.roots.push(root.join("second"));
    let plan = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(plan.rows.len(), 3);
    assert_eq!(plan.rows[0].action, Change::Add);
    assert_eq!(plan.rows[1].action, Change::Move);
    assert_eq!(plan.rows[1].previous, Some(root.join("b/Story")));
    assert_eq!(plan.rows[2].action, Change::Missing);
    assert_eq!(plan.rows[2].folder, root.join("a/Story"));
}

#[test]
#[ignore = "creates 5,000 temporary folders, run with --release --ignored --nocapture"]
fn large_move_preview_preserves_the_entire_library() {
    use std::time::Instant;

    const COUNT: usize = 5_000;
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    let mut opts = options(root);
    for id in 0..COUNT {
        put(root, &format!("games/Novel {id:04} 旅/game{id:04}.exe"));
    }
    let initial = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(initial.rows.len(), COUNT);
    assert!(initial.rows.iter().all(|row| row.action == Change::Add));
    let choices: Vec<_> = (0..COUNT).map(|row| choose(row, 0)).collect();
    assert_eq!(db.apply_scan(&initial, &choices).unwrap(), COUNT);
    let known = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(known.known, COUNT);
    assert!(known.rows.is_empty());
    let before = db.snapshot().unwrap();
    let destination = root.join("Перенос");
    fs::rename(&opts.roots[0], &destination).unwrap();
    opts.roots = vec![destination.clone()];

    let scan = || {
        let started = Instant::now();
        let plan = db.preview_scan(&opts, || false).unwrap();
        eprintln!("{COUNT} moves in {:?}", started.elapsed());
        plan
    };
    for _ in 0..2 {
        assert_eq!(scan().rows.len(), COUNT);
    }
    let plan = scan();
    assert_eq!(plan.checked, COUNT);
    assert_eq!(plan.rows.len(), COUNT);
    assert!(plan.unreadable.is_empty());
    for row in &plan.rows {
        assert_eq!(row.action, Change::Move);
        assert_eq!(row.suggested, Some(0));
        assert_eq!(
            row.previous.as_ref().unwrap().file_name(),
            row.folder.file_name()
        );
    }
    assert_eq!(db.apply_scan(&plan, &choices).unwrap(), COUNT);
    let after = db.snapshot().unwrap();
    assert_eq!(after.games.len(), COUNT);
    let expected: std::collections::HashMap<_, _> = before
        .games
        .iter()
        .map(|game| (game.id, Path::new(&game.folder).file_name().unwrap()))
        .collect();
    for game in &after.games {
        assert_eq!(
            Path::new(&game.folder),
            destination.join(expected[&game.id])
        );
    }
    let again = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(again.known, COUNT);
    assert!(again.rows.is_empty());
}

#[test]
fn stale_and_invalid_choices_roll_back_the_whole_batch() {
    let lab = tempfile::tempdir().unwrap();
    let mut db = Library::open(lab.path()).unwrap();
    put(lab.path(), "games/A/main.exe");
    put(lab.path(), "games/B/main.exe");
    let plan = db.preview_scan(&options(lab.path()), || false).unwrap();
    assert!(db.apply_scan(&plan, &[choose(0, 0), choose(0, 0)]).is_err());
    assert!(db.apply_scan(&plan, &[choose(0, 0), choose(1, 1)]).is_err());
    fs::write(lab.path().join("games/B/main.exe"), b"changed size").unwrap();
    assert!(db.apply_scan(&plan, &[choose(0, 0), choose(1, 0)]).is_err());
    assert!(db.snapshot().unwrap().games.is_empty());
}

#[test]
fn moved_folder_retains_game_id_history_and_collection() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    put(root, "games/Novel/game.exe");
    let mut opts = options(root);
    let initial = db.preview_scan(&opts, || false).unwrap();
    db.apply_scan(&initial, &[choose(0, 0)]).unwrap();
    let id = db.snapshot().unwrap().games[0].id;
    let col = db.create_collection("Next").unwrap();
    db.set_member(col, id, true).unwrap();
    let session = db.start_session(id, "game.exe").unwrap();
    db.finish_session(session, 42, 18, 3, false).unwrap();
    fs::rename(root.join("games"), root.join("moved")).unwrap();
    opts.roots = vec![root.join("moved")];
    let plan = db.preview_scan(&opts, || false).unwrap();
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.rows[0].action, Change::Move);
    db.apply_scan(&plan, &[choose(0, 0)]).unwrap();
    let data = db.snapshot().unwrap();
    assert_eq!(data.games.len(), 1);
    assert_eq!(data.games[0].id, id);
    assert_eq!(
        data.games[0].folder,
        root.join("moved").join("Novel").to_str().unwrap()
    );
    assert_eq!(data.games[0].total_seconds, 42);
    assert_eq!(data.collections[0].games, [id]);
}

#[test]
fn missing_and_returned_updates_are_confirmed_without_deleting_history() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut db = Library::open(root).unwrap();
    fs::create_dir(root.join("games")).unwrap();
    db.add_game("A", root.join("games/Absent").to_str().unwrap(), "game.exe")
        .unwrap();
    for state in [Change::Missing, Change::Returned] {
        let plan = db.preview_scan(&options(root), || false).unwrap();
        assert_eq!(plan.rows[0].action, state);
        db.apply_scan(&plan, &[Selection { row: 0, exe: None }])
            .unwrap();
        assert_eq!(
            db.snapshot().unwrap().games[0].missing,
            state == Change::Missing
        );
        put(root, "games/Absent/game.exe");
    }
}

#[test]
fn relative_executable_must_stay_inside_the_game() {
    let lab = tempfile::tempdir().unwrap();
    put(lab.path(), "game/bin/run.exe");
    put(lab.path(), "outside.exe");
    let game = lab.path().join("game");
    assert_eq!(
        executable_path(&game, r"bin\run.exe").unwrap(),
        game.join("bin/run.exe")
    );
    for file in [
        r"..\outside.exe",
        "../outside.exe",
        r"C:\Games\start.exe",
        r"\tmp.exe",
        r"\\example\test.exe",
        "bin/run.exe:bad.exe",
        "bin/missing.exe",
    ] {
        assert!(executable_path(&game, file).is_err(), "{file}");
    }
}

#[test]
fn scanner_preferences_keep_legacy_fields_and_deduplicate_roots() {
    let lab = tempfile::tempdir().unwrap();
    let root = lab.path();
    let mut s = Settings::load(root).unwrap();
    let mut opts = options(root);
    opts.roots.push(root.join("Games"));
    opts.excluded.push(root.join("games/Skip"));
    opts.depth = 20;
    s.set_scan_options(&opts).unwrap();
    s.save(root).unwrap();
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(value["ScanDepth"], 8);
    assert_eq!(value["ScanRoots"].as_array().unwrap().len(), 1);
    assert_eq!(
        Settings::load(root).unwrap().scan_options().excluded,
        opts.excluded
    );
}
