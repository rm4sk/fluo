use fluo_core::{
    Library,
    translation::{Provider, parse, segments, translate},
};
use serde_json::json;
use tempfile::tempdir;

#[test]
fn restored_settings_never_authorize_outbound_translation() {
    use fluo_core::Settings;
    let dir = tempdir().unwrap();
    let imported = tempdir().unwrap();
    let root = dir.path();
    let mut settings = Settings::load(root).unwrap();
    let mut p = settings.translation_prefs();
    assert!(!p.enabled && !p.auto);
    assert_eq!(p.target, "ru");
    p.enabled = true;
    p.auto = true;
    p.service = Provider::Lingva;
    p.instance = "https://example.org".into();
    settings.save_translation(root, &p).unwrap();
    let mut saved = Settings::load(root).unwrap();
    assert_eq!(saved.local_translation(root), Some(p.clone()));
    saved.save(imported.path()).unwrap();
    let restored = Settings::load(imported.path()).unwrap();
    assert_eq!(restored.translation_prefs(), p);
    assert!(restored.local_translation(imported.path()).is_none());
    p.target = "bad".into();
    assert!(settings.save_translation(root, &p).is_err());
    p.target = "en".into();
    p.enabled = false;
    settings.save_translation(root, &p).unwrap();
    assert!(saved.local_translation(root).is_none());
    assert!(settings.local_translation(root).is_none());
}

#[test]
fn utf8_and_utf16_limits_split_long_words_without_loss() {
    let text = format!("A\n{} 旅。\n\nКонец", "🍀語".repeat(2200));
    for (provider, limit) in [
        (Provider::Google, 4000),
        (Provider::Lingva, 1200),
        (Provider::MyMemory, 450),
    ] {
        let parts = segments(provider, &text);
        assert!(parts.iter().all(|p| if provider == Provider::MyMemory {
            p.len() <= limit
        } else {
            p.encode_utf16().count() <= limit
        }));
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().all(|p| !p.is_empty()));
    }
}
#[test]
fn each_provider_accepts_its_own_response_shape_and_handles_errors() {
    assert_eq!(
        parse(Provider::Google, &json!([[["Здравствуй, "], ["мир!"]]])).unwrap(),
        "Здравствуй, мир!"
    );
    assert_eq!(
        parse(
            Provider::MyMemory,
            &json!({"responseStatus":200,"responseData":{"translatedText":"A &amp; B &#x65E5;"}})
        )
        .unwrap(),
        "A & B 日"
    );
    assert_eq!(
        parse(Provider::Lingva, &json!({"translation":"Привет"})).unwrap(),
        "Привет"
    );
    assert!(
        parse(
            Provider::MyMemory,
            &json!({"responseStatus":"429","responseData":{"translatedText":"Quota exceeded"}})
        )
        .is_err()
    );
    for p in [Provider::Google, Provider::Lingva, Provider::MyMemory] {
        assert!(parse(p, &json!({"error":"bad"})).is_err());
    }
}
#[test]
fn cache_is_exact_and_cancellation_never_writes_a_partial_response() {
    let dir = tempdir().unwrap();
    let mut db = Library::open(dir.path()).unwrap();
    let svc = Provider::Lingva;
    let input = "A summer\n\njourney";
    assert!(db.translation(svc, "ru", input).unwrap().is_none());
    let result = translate(
        svc,
        input,
        |s| Ok(json!({"translation":s.to_uppercase()})),
        || false,
    )
    .unwrap();
    assert_eq!(result, "A SUMMER\n\nJOURNEY");
    db.cache_translation(svc, "ru", input, &result).unwrap();
    let db = Library::inspect(dir.path()).unwrap();
    assert_eq!(db.translation(svc, "ru", input).unwrap().unwrap(), result);
    assert!(
        db.translation(svc, "ru", "A summer\njourney")
            .unwrap()
            .is_none()
    );
    assert!(db.translation(svc, "de", input).unwrap().is_none());
    assert!(
        db.translation(Provider::Google, "ru", input)
            .unwrap()
            .is_none()
    );
    assert!(db.translation(svc, "bad|lang", input).is_err());
    let cancelled = std::cell::Cell::new(false);
    assert!(
        translate(
            svc,
            "Uncached",
            |_| {
                cancelled.set(true);
                Ok(json!({"translation":"Новый"}))
            },
            || cancelled.get()
        )
        .is_err()
    );
    assert!(db.translation(svc, "ru", "Uncached").unwrap().is_none());
}
