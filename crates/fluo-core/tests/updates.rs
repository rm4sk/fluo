use fluo_core::updates::{self, PackageKind};
use serde_json::{Value, json};

fn asset(name: &str) -> Value {
    json!({"name":name, "state":"uploaded","size":128,
        "browser_download_url":format!("https://github.com/rm4sk/fluo/releases/download/v2.0.0/{name}")})
}
fn release() -> Value {
    json!({"tag_name":"v2.0.0","prerelease":false,"draft":false,"assets":[
        asset("Fluo-2.0.0-Setup.exe"),asset("Fluo-2.0.0-portable.zip")
    ]})
}
fn parses(doc: &Value) -> bool {
    updates::transition(&serde_json::to_vec(doc).unwrap(), "1.7.1").is_ok()
}

#[test]
fn selects_a_full_package_for_each_client_independently_of_order() {
    let mut doc = release();
    doc["assets"]
        .as_array_mut()
        .unwrap()
        .push(asset("SHA256SUMS.txt"));
    for _ in 0..2 {
        let bytes = serde_json::to_vec(&doc).unwrap();
        let info = updates::transition(&bytes, "1.7.1").unwrap();
        assert_eq!(info.version(), "2.0.0");
        assert_eq!(
            info.package(PackageKind::Portable).name,
            "Fluo-2.0.0-portable.zip"
        );
        let setup = info.package(PackageKind::Installed);
        assert_eq!(setup.name, "Fluo-2.0.0-Setup.exe");
        assert_eq!(setup.size, 128);
        doc["assets"].as_array_mut().unwrap().reverse();
    }
}

#[test]
fn a_transition_must_advance_a_stable_numeric_version() {
    let bytes = serde_json::to_vec(&release()).unwrap();
    for current in [
        "2.0.0",
        "2.0.1",
        "10.0.0",
        "1.7.1-dev.38",
        "1.7",
        "v1.7.1",
        "",
    ] {
        assert!(updates::transition(&bytes, current).is_err(), "{current}");
    }
    assert!(updates::transition(&bytes, "1.17.10").is_ok());
    for name in ["draft", "prerelease"] {
        let mut doc = release();
        doc[name] = json!(true);
        assert!(!parses(&doc));
        doc.as_object_mut().unwrap().remove(name);
        assert!(!parses(&doc));
    }
    for tag in [
        "v2.0",
        "v02.0.0",
        "v2.0.0-beta",
        "2.0.0",
        "v2.0.0/../",
        "v99999999999.0.0",
        "v+2.0.0",
    ] {
        let mut doc = release();
        doc["tag_name"] = json!(tag);
        assert!(!parses(&doc), "{tag}");
    }
}

#[test]
fn mixed_channels_patches_sources_and_ambiguous_names_cannot_ship_as_a_transition() {
    for name in [
        "Fluo-2.0.0-Setup.exe",
        "Fluo-2.0.0-portable.zip",
        "Fluo-Rust-Preview-37-Setup.exe",
        "Fluo-Rust-Preview-37.zip",
        "Fluo-2.0.0-Update.exe",
        "Fluo-2.0.0-update-from-1.7.1.zip",
        "Source.ZIP",
        "Other-Setup.EXE",
        "fluo-2.0.0-PORTABLE.ZIP",
        "../file.zip",
    ] {
        for first in [true, false] {
            let mut doc = release();
            let list = doc["assets"].as_array_mut().unwrap();
            list.insert(if first { 0 } else { 2 }, asset(name));
            assert!(!parses(&doc), "{name}");
        }
    }
    for index in 0..2 {
        let mut doc = release();
        doc["assets"].as_array_mut().unwrap().remove(index);
        assert!(!parses(&doc));
    }
}

#[test]
fn a_name_alone_cannot_validate_an_unavailable_or_misdirected_file() {
    let field = "browser_download_url";
    for (key, value) in [
        ("state", json!("starter")),
        ("size", json!(0)),
        ("size", json!(-1)),
        ("size", json!("123")),
        (
            field,
            json!("https://github.com/example/fluo/releases/download/v2.0.0/Fluo-2.0.0-Setup.exe"),
        ),
        (
            field,
            json!("https://github.com/rm4sk/fluo/releases/download/v1.7.1/Fluo-2.0.0-Setup.exe"),
        ),
        (
            field,
            json!("https://github.com/rm4sk/fluo/releases/download/v2.0.0/Fluo-2.0.0-portable.zip"),
        ),
        (
            field,
            json!("https://github.com/rm4sk/fluo/releases/download/v2.0.0/Fluo-2.0.0-Setup.exe?x"),
        ),
        ("name", json!("Fluo-2.0.1-Setup.exe")),
    ] {
        let mut doc = release();
        doc["assets"][0][key] = value;
        assert!(!parses(&doc), "{key}");
    }
    assert!(updates::transition(b"{", "1.7.1").is_err());
    let mut bytes = serde_json::to_vec(&release()).unwrap();
    bytes.resize(2 * 1024 * 1024 + 1, b' ');
    assert!(updates::transition(&bytes, "1.7.1").is_err());
}

fn listed(doc: &Value) -> fluo_core::Result<updates::Announcement> {
    updates::announcement(&serde_json::to_vec(doc).unwrap(), "1.7.1")
}

#[test]
fn announcement_compares_versions_numerically_without_requiring_installers() {
    for (tag, result, newer) in [
        ("v1.7.1", "1.7.1", false),
        ("1.7", "1.7.0", false),
        ("Fluo-1.10.0", "1.10.0", true),
        ("2.0.0", "2.0.0", true),
    ] {
        let doc = json!({"tag_name":tag, "draft":false,"prerelease":false,
          "html_url":"https://example.invalid","body":"One\r\nTwo","name":"Fluo"});
        let release = listed(&doc).unwrap();
        assert_eq!(release.version, result);
        assert_eq!(release.newer, newer);
        assert_eq!(release.notes, "One\nTwo");
        assert!(!parses(&doc));
    }
}

#[test]
fn announcement_rejects_ambiguous_or_unpublished_data() {
    for key in ["draft", "prerelease"] {
        let mut doc = release();
        doc[key] = json!(true);
        assert!(listed(&doc).is_err());
        doc.as_object_mut().unwrap().remove(key);
        assert!(listed(&doc).is_err());
    }
    for tag in [
        "v2.1.0-beta",
        "2",
        "v2.1.0.9",
        "2.9.4/1.1",
        "v1.+2.0",
        "v2147483648.1.0",
        "",
    ] {
        let mut doc = release();
        doc["tag_name"] = json!(tag);
        assert!(listed(&doc).is_err(), "{tag}");
    }
    let bytes = serde_json::to_vec(&release()).unwrap();
    assert!(updates::announcement(&bytes, "bad").is_err());
    let mut huge = bytes;
    huge.resize(updates::MAX_METADATA_BYTES + 1, b' ');
    assert!(updates::announcement(&huge, "1.7.1").is_err());
}

#[test]
fn announcement_only_exposes_bounded_plain_text() {
    let mut doc = release();
    doc["name"] = Value::Null;
    doc["body"] = Value::Null;
    let item = listed(&doc).unwrap();
    assert!(item.notes.is_empty());
    assert!(item.title.is_empty());
    doc["name"] = json!("Fluo\n\u{202e} 旅");
    doc["body"] = json!("旅".repeat(9000));
    doc["html_url"] = json!("https://example.invalid/fake");
    let item = listed(&doc).unwrap();
    assert!(!item.title.contains(['\n', '\u{202e}']));
    assert_eq!(item.notes.chars().count(), 8001);
    assert!(item.notes.ends_with('…'));
    let fields = serde_json::to_value(&item).unwrap();
    assert_eq!(fields.as_object().unwrap().len(), 4);
    assert!(!fields.to_string().contains("example.invalid"));
}

#[test]
fn startup_requires_local_opt_in_even_if_legacy_auto_install_is_on() {
    use fluo_core::{Library, Settings, backup};
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    Library::open(r).unwrap();
    let file = r.join("settings.json");
    std::fs::write(
        &file,
        br#"{"SchemaVersion":2,"CheckUpdatesOnStartup":true,"AutoInstallUpdates":true,"Other":17}"#,
    )
    .unwrap();
    let mut settings = Settings::load(r).unwrap();
    assert!(!settings.release_preferences(r).enabled);
    settings.set_release_checks(r, true).unwrap();
    assert!(Settings::load(r).unwrap().release_preferences(r).enabled);
    let zip = r.join("data.fluobackup");
    backup::create(r, &zip, false).unwrap();
    let copy = backup::stage(&zip, r).unwrap();
    assert!(
        !Settings::load(copy.path())
            .unwrap()
            .release_preferences(copy.path())
            .enabled
    );
    settings.set_release_checks(r, false).unwrap();
    assert!(!Settings::load(r).unwrap().release_preferences(r).enabled);
    let doc: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(doc["CheckUpdatesOnStartup"], false);
    assert_eq!(doc["AutoInstallUpdates"], true);
    assert_eq!(doc["Other"], 17);
}

#[test]
fn release_checks_respect_the_twenty_hour_boundary_and_clock_changes() {
    use fluo_core::Settings;
    use time::{Duration, OffsetDateTime};
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let mut settings = Settings::load(r).unwrap();
    let t = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
    assert!(!settings.release_preferences(r).due(t));
    settings.set_release_checks(r, true).unwrap();
    assert!(settings.release_preferences(r).due(t));
    settings.mark_release_check(r, t).unwrap();
    let prefs = Settings::load(r).unwrap().release_preferences(r);
    assert!(!prefs.due(t + Duration::hours(20) - Duration::seconds(1)));
    assert!(prefs.due(t + Duration::hours(20)));
    assert!(prefs.due(t - Duration::days(1)));
    assert!(prefs.last_check.as_deref().unwrap().ends_with('Z'));
}

#[test]
fn skip_is_scoped_to_one_numeric_release_and_can_be_undone() {
    use fluo_core::Settings;
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let mut settings = Settings::load(r).unwrap();
    for invalid in ["", "v2.1.0", "01.2.3", "2.1.0-rc", "2.1.0.exe"] {
        assert!(settings.skip_release(r, Some(invalid)).is_err());
    }
    settings.skip_release(r, Some("2.1.0")).unwrap();
    let prefs = Settings::load(r).unwrap().release_preferences(r);
    assert_eq!(prefs.skipped.as_deref(), Some("2.1.0"));
    settings.skip_release(r, None).unwrap();
    assert!(
        Settings::load(r)
            .unwrap()
            .release_preferences(r)
            .skipped
            .is_none()
    );
}
