//! Logical overlay state and profile settings. Window ownership, DPI and
//! painting stay in the Windows process.
use crate::{Error, Library, Result, Settings};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{path::Path, time::Duration};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub enabled: bool,
    pub hide: bool,
    pub show_fps: bool,
    pub seconds: u8,
}

impl Settings {
    pub fn overlay(&self) -> Prefs {
        Prefs {
            enabled: self.0["OverlayEnabled"] != false,
            hide: self.0["OverlayAutoHide"] != false,
            show_fps: self.0["OverlayShowFps"] != false,
            seconds: self.0["OverlayAutoHideSeconds"]
                .as_i64()
                .unwrap_or(3)
                .clamp(1, 60) as u8,
        }
    }
    pub fn save_overlay(&mut self, root: &Path, p: &Prefs) -> Result<()> {
        if !(1..=60).contains(&p.seconds) {
            return Err(Error::Invalid("Выберите задержку от 1 до 60 секунд"));
        }
        self.0["OverlayEnabled"] = json!(p.enabled);
        self.0["OverlayAutoHide"] = json!(p.hide);
        self.0["OverlayShowFps"] = json!(p.show_fps);
        self.0["OverlayAutoHideSeconds"] = json!(p.seconds);
        self.save(root)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Placement {
    #[default]
    TopCenter,
    TopLeft,
    TopRight,
    BottomCenter,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub placement: Placement,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub opacity: f64,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            placement: Placement::TopCenter,
            x: 0.5,
            y: 0.,
            scale: 1.,
            opacity: 0.85,
        }
    }
}
impl Library {
    pub fn overlay_layout(&self, s: &Settings, game: i64) -> Result<Layout> {
        let Some(doc) = self.game_profile(s, game)? else {
            return Ok(Layout::default());
        };
        Ok(Layout::from_profile(&doc))
    }
}
impl Layout {
    pub(crate) fn from_profile(doc: &serde_json::Value) -> Self {
        let num = |key: &str, fallback: f64| {
            doc[key]
                .as_f64()
                .filter(|v| v.is_finite())
                .unwrap_or(fallback)
        };
        let x = num("OverlayX", -1.);
        let y = num("OverlayY", -1.);
        Self {
            placement: match doc["OverlayPosition"].as_str() {
                Some("TopLeft") => Placement::TopLeft,
                Some("TopRight") => Placement::TopRight,
                Some("BottomCenter") => Placement::BottomCenter,
                Some("Custom") if x >= 0. && y >= 0. => Placement::Custom,
                _ => Placement::TopCenter,
            },
            x: x.clamp(0., 1.),
            y: y.clamp(0., 1.),
            scale: num("OverlayScale", 1.).clamp(0.65, 2.0),
            opacity: num("OverlayOpacity", 0.85).clamp(0.2, 1.),
        }
    }
}
impl Layout {
    /// Coordinates are signed, including monitors left of or above the primary one.
    pub fn origin(&self, client: [i32; 4], size: [i32; 2], bounds: [i32; 4]) -> [i32; 2] {
        let [l, t, r, b] = client;
        let [w, h] = size;
        let center = l + (r - l - w) / 2;
        let [x, y] = match self.placement {
            Placement::TopCenter => [center, t + 2],
            Placement::TopLeft => [l + 8, t + 2],
            Placement::TopRight => [r - w - 8, t + 2],
            Placement::BottomCenter => [center, b - h - 6],
            Placement::Custom => [
                l + (self.x * f64::from(r - l)).round() as i32 - w / 2,
                t + (self.y * f64::from(b - t)).round() as i32,
            ],
        };
        [
            x.clamp(bounds[0], (bounds[2] - w).max(bounds[0])),
            y.clamp(bounds[1], (bounds[3] - h).max(bounds[1])),
        ]
    }
}

#[derive(Default)]
pub struct Visibility {
    pub pinned: bool,
    hidden: bool,
    focused: bool,
    collapsed: bool,
    hovered: bool,
    last: Duration,
}
impl Visibility {
    fn reveal(&mut self, now: Duration) {
        self.last = now;
        self.collapsed = false;
        self.hovered = false;
    }
    pub fn toggle(&mut self, now: Duration) {
        self.hidden = !self.hidden && !self.collapsed;
        self.reveal(now);
    }
    pub fn update(&mut self, p: &Prefs, now: Duration, focused: bool, hover: bool) -> bool {
        if !focused || !p.enabled || self.hidden {
            self.focused = false;
            return false;
        }
        if !self.focused {
            self.reveal(now);
            self.focused = true;
        }
        if hover {
            self.last = now;
            self.hovered = true;
        }
        let delay = if self.hovered {
            Duration::from_millis(350)
        } else {
            Duration::from_secs(u64::from(p.seconds))
        };
        self.collapsed = p.hide && !self.pinned && now.saturating_sub(self.last) >= delay;
        !self.collapsed
    }
}
