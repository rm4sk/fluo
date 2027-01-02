//! Optional bidirectional test. No installed Fluo or real data directory is consulted.
#![cfg(windows)]

use fluo_core::{ArtKind, GameEdit, Library, Settings, StatsChange, backup};
use fluo_core::{locale::LocaleChange, tracking::TrackingChange};
#[path = "upstream/direct.rs"]
mod direct;
#[path = "upstream/reference.rs"]
mod fixture;

use fixture::{build_reference, reference};

#[test]
#[ignore = "requires full Git history, Windows x64, PowerShell 7, .NET 8 SDK and NuGet"]
fn upstream_171_archive_exchange() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    build_reference(dir);
    reference(dir, "Create");

    let (staged, report) = backup::prepare(&dir.join("from-csharp.fluobackup"), dir).unwrap();
    assert_eq!((report.games, report.screenshots), (1, 1));
    let root = staged.path();
    let mut db = Library::open(root).unwrap();
    let initial = db.snapshot().unwrap();
    let first = &initial.games[0];
    assert_eq!(first.title, "Лето 旅");
    assert_eq!(initial.sessions[0].lines_read, 3);
    assert_eq!(initial.collections[0].games, vec![first.id]);
    assert_eq!(
        db.art_bytes(root, first.id, ArtKind::Cover).unwrap(),
        std::fs::read(dir.join("Fluo.App/Assets/fluo.png")).unwrap()
    );
    let gallery = db.screenshots(first.id).unwrap();
    assert_eq!(gallery.len(), 1);
    let original = &gallery[0];
    assert_eq!(original.note.as_deref(), Some("Оригинал 旅"));
    assert_eq!(original.source.as_deref(), Some("manual"));
    let sample = dir.join("Fluo.App/Assets/fluo.png");
    assert_eq!(
        db.screenshot_bytes(root, first.id, original.id, false)
            .unwrap(),
        std::fs::read(&sample).unwrap()
    );
    let imported = db.import_screenshot(root, first.id, &sample).unwrap();
    assert_ne!(original.id, imported);
    db.screenshot_as_banner(root, first.id, imported).unwrap();
    db.edit_game(
        first.id,
        &GameEdit {
            status: 2,
            favorite: true,
            hidden: true,
            notes: "Rust → Fluo".into(),
            review: "Проверка 旅".into(),
            rating: Some(8.7),
            ..GameEdit::default()
        },
    )
    .unwrap();
    let session = db.start_session(first.id, "demo.exe").unwrap();
    db.finish_session(session, 60, 8, 2, false).unwrap();
    let mut settings = Settings::load(root).unwrap();
    let checks = settings.release_preferences(root);
    assert!(!checks.enabled);
    assert_eq!(checks.skipped.as_deref(), Some("1.7.0"));
    let last = time::OffsetDateTime::parse(
        checks.last_check.as_deref().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert_eq!(last.unix_timestamp(), 1_712_345_678);
    settings.set_release_checks(root, true).unwrap();
    settings.skip_release(root, Some("1.8.0")).unwrap();
    settings
        .mark_release_check(
            root,
            time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
        )
        .unwrap();
    let mut launch = db.launch_options(first.id).unwrap();
    assert_eq!(launch.args, "--demo");
    assert_eq!(launch.steam_id, Some(42));
    assert!(launch.via_steam);
    launch.args = "--demo 旅".into();
    launch.extra = "reader.exe".into();
    launch.locale_method = 3;
    launch.locale = "ru-RU".into();
    launch.via_steam = false;
    db.set_launch_options(first.id, &launch).unwrap();
    let mut reader = settings.reading();
    assert!(settings.local_reading(root).is_none());
    assert_eq!(reader.afk, 47);
    assert!(!reader.clipboard && reader.server && !reader.client);
    reader.afk = 54;
    reader.mode = true;
    reader.ignore = false;
    reader.server = false;
    reader.client = true;
    reader.url = "ws://127.0.0.1:7654/hook".to_owned();
    settings.save_reading(root, &reader).unwrap();
    let mut translations = settings.translation_prefs();
    assert!(translations.enabled && translations.auto);
    assert_eq!(
        translations.service,
        fluo_core::translation::Provider::MyMemory
    );
    assert_eq!(translations.target, "it");
    assert!(settings.local_translation(root).is_none());
    translations.service = fluo_core::translation::Provider::Lingva;
    translations.target = "ru".into();
    translations.instance = "https://example.invalid".into();
    settings.save_translation(root, &translations).unwrap();
    assert_eq!(settings.local_translation(root), Some(translations.clone()));
    let mut prefs = settings.vndb_prefs();
    assert!(settings.local_vndb(root).is_none());
    assert!(!prefs.identify);
    assert!(!prefs.banner);
    prefs.banner = true;
    assert_eq!(
        (prefs.threshold, prefs.days, prefs.language.as_str()),
        (83, 17, "original")
    );
    prefs.identify = true;
    prefs.link = false;
    prefs.threshold = 96;
    prefs.days = 25;
    prefs.language = "ru".into();
    settings.save_vndb(root, &prefs).unwrap();
    assert_eq!(settings.local_vndb(root), Some(prefs.clone()));
    let mut scores = Vec::new();
    use fluo_core::vndb::sync::{status_from_server, strip_time};
    let mut mapping = Vec::new();
    for current in 0..=5 {
        for encoded in ["", "1", "2", "3", "4", "1,3", "2,3,4"] {
            mapping.push(serde_json::json!({"current":current,"labels":encoded,"rust":status_from_server(encoded,current)}));
        }
    }
    let notes = "Текст 旅\r\n\r\n[Fluo] Игровое время в лаунчере: 1 ч 4 мин";
    let sync = serde_json::json!({"status":mapping,"note":notes,"stripped":strip_time(notes)});
    std::fs::write(
        dir.join("sync-cases.json"),
        serde_json::to_vec(&sync).unwrap(),
    )
    .unwrap();
    for (query, title, alias) in [
        ("Natsu no tabi", "Natsu no Tabi", "Summer Trip"),
        ("Summer Trip", "Natsu no Tabi", "Summer Trip"),
        ("Summer Trip II", "Summer Trip", "SummerTrip"),
        ("Voyage", "Voyage Remastered", "Summer"),
        ("夏の旅", "夏の旅", "なつ"),
        ("Лето", "Лёто", "Летнее путешествие"),
    ] {
        let score = fluo_core::titles::similarity(query, title)
            .max(0.94 * fluo_core::titles::similarity(query, alias));
        scores.push(serde_json::json!({"query":query,"title":title,"alias":alias,"score":score}));
    }
    std::fs::write(
        dir.join("match-cases.json"),
        serde_json::to_vec(&scores).unwrap(),
    )
    .unwrap();
    let mut cases = Vec::new();
    for text in [
        "旅々〆〻〇\u{200D}\u{e000} 𠮷　。!?🙂\t\n",
        "漢字・かな。１２３！",
        "e\u{301}",
        "https://example.invalid",
        r"D:\本",
        "（長い）文章は……",
        "   ",
    ] {
        for ignore in [true, false] {
            cases.push(serde_json::json!({"text":text,"ignore":ignore,
                "chars":fluo_core::reading::count_chars(text,ignore),
                "likely":fluo_core::reading::likely_line(text)}));
        }
    }
    std::fs::write(
        dir.join("reading-cases.json"),
        serde_json::to_vec(&cases).unwrap(),
    )
    .unwrap();
    let policy = settings.tracking();
    assert_eq!(policy.grace, 13);
    assert!(!policy.foreground);
    assert_eq!(settings.locale_tools().ru_args, r#""C1251""#);
    settings.change_tracking(TrackingChange::MinSeconds(14));
    settings.change_tracking(TrackingChange::IdleMinutes(2));
    settings.change_tracking(TrackingChange::Foreground(true));
    settings
        .change_locale(LocaleChange::Remulator(r"Z:\LRProc.exe".into()))
        .unwrap();
    assert_eq!(settings.appearance().theme, "Peony");
    settings.set_appearance("Lagoon", Some(true)).unwrap();
    let mut options = settings.library_options();
    options.show_hidden = true;
    options.grid = false;
    settings.set_library_options(&options);
    let stats = settings.stats_options();
    assert_eq!((stats.months, stats.top_genres), (18, 15));
    assert_eq!(db.statistics(&stats).unwrap().games, 0);
    settings.change_stats(StatsChange::IncludeHidden(true));
    settings.change_stats(StatsChange::Months(6));
    let report = db.statistics(&settings.stats_options()).unwrap();
    assert_eq!(
        (
            report.games,
            report.screenshots,
            report.average_rating,
            report.ratings[7]
        ),
        (1, 2, Some(8.7), 1)
    );
    let vn=fluo_core::vndb::metadata("v42",&serde_json::json!({"results":[{
        "id":"v42","title":"Summer","alttitle":"夏","titles":[{"title":"Лето","lang":"ru"}],
        "image":{"url":"https://t.vndb.org/cv/01/101.jpg","sexual":0},
        "screenshots":[{"url":"https://t.vndb.org/sf/02/102.jpg","sexual":0,"violence":0}],
        "developers":[{"name":"Sample Studio"}],"description":"Пример [spoiler]удалён[/spoiler]",
        "released":"2026-07-14","rating":87.5,"tags":[{"id":"g104","name":"Comedy","rating":2.4,"spoiler":0}]
    }]}),Some(&serde_json::json!({"results":[{"minage":15,"official":true}]}))).unwrap();
    db.link_vn(first.id, None, "v42", "keep", Some(vn)).unwrap();
    assert!(
        db.vn_art(first.id, "v42", ArtKind::Cover)
            .unwrap()
            .is_none()
    );
    assert!(
        db.vn_art(first.id, "v42", ArtKind::Banner)
            .unwrap()
            .is_none()
    );
    let (editions,_)=fluo_core::editions::parse("v42",&serde_json::json!({"results":[{
        "id":"r56","title":"Перевод","languages":[{"lang":"ru","mtl":true}],"official":false,"patch":true,
        "producers":[{"name":"Sample team","publisher":true}],"vns":[{"id":"v42","rtype":"complete"}]
    }]})).unwrap();
    db.set_edition(first.id, "v42", Some(&editions[0])).unwrap();
    let cast = fluo_core::vndb::characters::fetch("v42", |route, _| {
        Ok(if route=="character" {
            serde_json::json!({"more":false,"results":[{
                "id":"c17","name":"Lina","original":"リナ","aliases":["Lin"],"age":23,"birthday":[8,12],
                "description":"[i]Guide[/i] [spoiler]Plot[/spoiler]",
                "vns":[{"id":"v42","role":"main","spoiler":0}],
                "sex":["f","m"],"traits":[{"id":"i4","name":"Calm","group_name":"Personality","spoiler":1}]
            }]})
        } else {
            serde_json::json!({"results":[{"va":[{"staff":{"id":"s2","name":"Test Voice"},"character":{"id":"c17"}}]}]})
        })
    },||false).unwrap();
    db.save_characters(first.id, "v42", &cast).unwrap();
    db.cache_translation(
        fluo_core::translation::Provider::Lingva,
        "ru",
        "Sample 旅",
        "Пример 旅",
    )
    .unwrap();
    settings.save(root).unwrap();
    let mut rpc = settings.discord_prefs(root);
    assert!(!rpc.enabled);
    rpc.enabled = true;
    rpc.application_id = "123456789012345678".into();
    rpc.mode = "All".into();
    rpc.chars = false;
    rpc.cover = false;
    settings.save_discord(root, &rpc).unwrap();
    assert_eq!(settings.discord_prefs(root), rpc);
    use fluo_core::vndb::account::{self, Identity};
    let user=Identity::parse(&serde_json::json!({"id":"u713","username":"Fluo-Test","permissions":["listread","listwrite"]})).unwrap();
    account::remember(root, &user, b"opaque-test-fixture").unwrap();
    use fluo_core::vndb::sync::{self, Choice};
    let list = sync::fetch("u713", None, |_| {
        Ok(serde_json::json!({"more":false,"results":[{
            "id":"v42","labels":[{"id":1},{"id":11}],"vote":93,"notes":"Список 旅"
        }]}))
    })
    .unwrap();
    let review = db.compare_list("u713", &list, false).unwrap();
    review
        .apply(root, &[Choice::Local, Choice::Later, Choice::Server])
        .unwrap();
    backup::create(root, &dir.join("from-rust.fluobackup"), true).unwrap();
    let copy = backup::stage(&dir.join("from-rust.fluobackup"), dir).unwrap();
    assert!(!copy.path().join("vndb_token.dat").exists());
    assert_eq!(account::status(copy.path()).unwrap()["id"], "u713");
    let restored = Settings::load(copy.path()).unwrap();
    assert!(!restored.release_preferences(copy.path()).enabled);
    assert!(!restored.discord_prefs(copy.path()).enabled);
    assert_eq!(restored.translation_prefs(), translations);
    assert!(restored.local_translation(copy.path()).is_none());
    assert_eq!(restored.vndb_prefs(), prefs);
    assert!(restored.local_vndb(copy.path()).is_none());
    reference(dir, "Restore");
}

#[test]
#[ignore = "requires full Git history, Windows x64, PowerShell 7, .NET 8 SDK and NuGet"]
fn upstream_171_locale_profiles() {
    use fluo_core::locale::{LocaleProgram, ProfileLanguage};
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    build_reference(dir);
    let tools = dir.join("Rust 旅");
    std::fs::create_dir(&tools).unwrap();
    let mut prefs = Settings::default();
    for file in ["LEProc.exe", "LRProc.exe"] {
        std::fs::write(tools.join(file), []).unwrap();
    }
    let folder = tools.display().to_string();
    prefs
        .change_locale(LocaleChange::Emulator(folder.clone()))
        .unwrap();
    prefs
        .change_locale(LocaleChange::Remulator(folder))
        .unwrap();
    for tool in [LocaleProgram::Emulator, LocaleProgram::Remulator] {
        for language in [ProfileLanguage::Japanese, ProfileLanguage::Russian] {
            let plan = prefs.plan_locale_profile(tool, language).unwrap();
            prefs
                .add_locale_profile(tool, language, &plan.stamp)
                .unwrap();
        }
    }
    reference(dir, "Locale");
}
