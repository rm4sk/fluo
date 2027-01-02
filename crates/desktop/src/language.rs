//! The native UI and Svelte share one embedded translation catalog.
//! Only static interface labels can be passed for translation.
use std::{collections::HashMap, sync::LazyLock};

static MESSAGES: LazyLock<HashMap<String, [String; 3]>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../ui/src/messages.json")).unwrap_or_default()
});

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Language {
    #[default]
    Russian,
    English,
    Ukrainian,
    Japanese,
}

impl Language {
    pub fn from_code(code: &str) -> Self {
        match code {
            "en" => Self::English,
            "uk" => Self::Ukrainian,
            "ja" => Self::Japanese,
            _ => Self::Russian,
        }
    }

    pub fn tr(self, key: &'static str) -> &'static str {
        let index = match self {
            Self::Russian => return key,
            Self::English => 0,
            Self::Ukrainian => 1,
            Self::Japanese => 2,
        };
        MESSAGES.get(key).map_or(key, |row| row[index].as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_ui_shares_the_catalog_and_falls_back_to_the_source_label() {
        assert_eq!(Language::English.tr("Библиотека"), "Library");
        assert_eq!(Language::Ukrainian.tr("Настройки"), "Налаштування");
        assert_eq!(Language::Japanese.tr("Библиотека"), "ライブラリ");
        assert_eq!(Language::English.tr("Missing key"), "Missing key");
    }
}
