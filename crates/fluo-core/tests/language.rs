use fluo_core::Settings;
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;

#[test]
fn language_uses_csharp_codes_independently_of_vndb_and_themes() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("settings.json");
    fs::write(&file,json!({"SchemaVersion":2,"Language":" JA ","VndbTitleLanguage":"original","Theme":"Peony","UnknownField":42}).to_string()).unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap();
    assert_eq!(prefs.appearance().language, "ja");
    for code in ["en", "uk", "ja", "ru"] {
        prefs.set_language(code).unwrap();
        prefs.save(dir.path()).unwrap();
        prefs = Settings::load(dir.path()).unwrap();
        assert_eq!(prefs.appearance().language, code);
        let raw: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(raw["Language"], code);
        assert_eq!(raw["VndbTitleLanguage"], "original");
        assert_eq!(raw["Theme"], "Peony");
        assert_eq!(raw["UnknownField"], 42);
    }
    assert!(prefs.set_language("xx").is_err());
    assert_eq!(prefs.appearance().language, "ru");
}

#[test]
fn unsupported_imported_language_is_preserved_when_changing_the_theme() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("settings.json");
    fs::write(&file, br#"{"SchemaVersion":2,"Language":"de"}"#).unwrap();
    let mut prefs = Settings::load(dir.path()).unwrap();
    assert_eq!(prefs.appearance().language, "ru");
    prefs.set_appearance("Dark", None).unwrap();
    prefs.save(dir.path()).unwrap();
    let raw: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(raw["Language"], "de");
}
