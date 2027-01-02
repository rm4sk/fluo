//! Hotkeys use the Windows virtual key and MOD_* values from Fluo 1.7.1.
use crate::{Error, Library, Result, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Action {
    ToggleUpscale,
    ToggleOverlay,
    MinimizeGame,
    RestoreGame,
    Screenshot,
}
pub const ACTIONS: [Action; 5] = [
    Action::ToggleUpscale,
    Action::ToggleOverlay,
    Action::MinimizeGame,
    Action::RestoreGame,
    Action::Screenshot,
];
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::ToggleUpscale => "Масштабирование",
            Action::ToggleOverlay => "Оверлей",
            Action::MinimizeGame => "Свернуть игру",
            Action::RestoreGame => "Вернуть игру",
            Action::Screenshot => "Сделать скриншот",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Action::ToggleUpscale => "ToggleUpscale",
            Action::ToggleOverlay => "ToggleOverlay",
            Action::MinimizeGame => "MinimizeGame",
            Action::RestoreGame => "RestoreGame",
            Action::Screenshot => "Screenshot",
        }
    }
    fn default_key(self) -> u16 {
        u16::from(match self {
            Self::ToggleUpscale => b'U',
            Self::ToggleOverlay => b'O',
            Self::MinimizeGame => b'M',
            Self::RestoreGame => b'G',
            Self::Screenshot => b'S',
        })
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chord {
    pub key: u16,
    pub modifiers: u16,
    pub enabled: bool,
}
impl Chord {
    pub fn active(self) -> bool {
        self.enabled && self.key != 0
    }
    fn valid(self) -> bool {
        self.modifiers <= 15
            && matches!(self.key,0|8|9|13|19|20|27|32..=40|44..=46|48..=57|65..=90|96..=135|144|145|186..=192|219..=222|226)
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
pub struct Controls {
    pub enabled: bool,
    pub keys: BTreeMap<Action, Chord>,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            enabled: true,
            keys: ACTIONS
                .into_iter()
                .map(|action| {
                    (
                        action,
                        Chord {
                            key: action.default_key(),
                            modifiers: 3,
                            enabled: true,
                        },
                    )
                })
                .collect(),
        }
    }
}
impl Controls {
    pub fn chord(&self, action: Action) -> Chord {
        self.keys.get(&action).copied().unwrap_or(Chord {
            enabled: false,
            key: 0,
            modifiers: 0,
        })
    }
    pub fn validate(&self) -> Result<()> {
        if self.keys.len() != ACTIONS.len() || self.keys.values().any(|k| !k.valid()) {
            return Err(Error::Invalid("Проверьте сочетания клавиш"));
        }
        let mut used = HashSet::new();
        if self.enabled
            && self
                .keys
                .values()
                .any(|k| k.active() && !used.insert((k.modifiers, k.key)))
        {
            return Err(Error::Invalid("Для разных действий нужны разные сочетания"));
        }
        Ok(())
    }
    fn read(value: &Value, enabled: bool) -> Self {
        let mut opts = Self {
            enabled,
            ..Self::default()
        };
        for (action, key) in &mut opts.keys {
            let src = &value[action.name()];
            if src.is_null() {
                continue;
            }
            let number = |field: &str| {
                src[field]
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or_default()
            };
            key.key = number("Key");
            key.modifiers = number("Modifiers");
            key.enabled = src["Enabled"].as_bool().unwrap_or(true);
            if !key.valid() {
                *key = Chord {
                    key: 0,
                    modifiers: 0,
                    enabled: false,
                };
            }
        }
        opts
    }
}
impl Settings {
    pub fn controls(&self) -> Controls {
        Controls::read(&self.0["Hotkeys"], self.0["HotkeysEnabled"] != false)
    }
    pub fn save_controls(&mut self, root: &Path, p: &Controls) -> Result<()> {
        p.validate()?;
        self.0["HotkeysEnabled"] = json!(p.enabled);
        let keys = &mut self.0["Hotkeys"];
        if !keys.is_object() {
            *keys = json!({});
        }
        for (action, key) in &p.keys {
            let target = &mut keys[action.name()];
            if !target.is_object() {
                *target = json!({});
            }
            target["Key"] = json!(key.key);
            target["Modifiers"] = json!(key.modifiers);
            target["Enabled"] = json!(key.enabled);
        }
        self.save(root)
    }
}
impl Library {
    pub fn game_controls(&self, s: &Settings, game: i64) -> Result<Controls> {
        Ok(s.controls_for(&self.game_profile(s, game)?.unwrap_or_default()))
    }
}
impl Settings {
    pub(crate) fn controls_for(&self, v: &Value) -> Controls {
        let global = self.controls();
        if global.enabled && v["UseCustomHotkeys"] == true {
            return Controls::read(&v["Hotkeys"], true);
        }
        global
    }
}
