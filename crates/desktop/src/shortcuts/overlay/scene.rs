//! Double-buffered, text-and-icon panel. Coordinates are expressed in DIPs
//! for hit testing and rendering, and rounded only once per edge.
use crate::language::Language;
use windows_sys::{
    Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            ANTIALIASED_QUALITY, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
            CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX,
            DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FillRect, HDC, SRCCOPY,
            SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
        },
    },
    core::w,
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Edit {
    Previous,
    Next,
    Algorithm(usize),
    Mode(usize),
    Softer,
    Sharper,
    Reset,
    Save,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Menu {
    pub name: String,
    pub algorithm: usize,
    pub mode: usize,
    pub sharpness: u8,
    pub saved: bool,
    pub saving: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Button {
    Grip,
    Scale,
    Settings,
    Edit(Edit),
    Fps,
    Shot,
    Minimize,
    Close,
    Pin,
    Hide,
}
pub(super) const BUTTONS: [Button; 8] = [
    Button::Grip,
    Button::Scale,
    Button::Settings,
    Button::Shot,
    Button::Minimize,
    Button::Close,
    Button::Pin,
    Button::Hide,
];
impl Button {
    fn icon(self) -> &'static str {
        match self {
            Self::Settings => "\u{e9e9}",
            Self::Edit(_) | Self::Fps => "",
            Self::Scale => "\u{e740}",
            Self::Grip => "\u{e700}",
            Self::Shot => "\u{e722}",
            Self::Minimize => "\u{e921}",
            Self::Close => "\u{e8bb}",
            Self::Pin => "\u{e718}",
            Self::Hide => "\u{e70e}",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Scene {
    pub language: Language,
    pub scale: f64,
    pub seconds: i64,
    pub chars: i64,
    pub paused: bool,
    pub pinned: bool,
    pub hot: Option<Button>,
    pub flash: bool,
    pub scaling: bool,
    pub show_fps: bool,
    pub rates: Option<[u32; 3]>,
    pub menu: Option<Menu>,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            language: Language::default(),
            scale: 1.,
            seconds: 0,
            chars: 0,
            paused: false,
            pinned: false,
            hot: None,
            flash: false,
            scaling: false,
            show_fps: true,
            rates: None,
            menu: None,
        }
    }
}
impl Scene {
    pub fn hint(&self) -> Option<&'static str> {
        Some(self.language.tr(match self.hot? {
            Button::Edit(_) => return None,
            Button::Fps if self.show_fps => "Скрыть FPS",
            Button::Fps => "Показать FPS",
            Button::Settings if self.menu.is_some() => "Свернуть настройки",
            Button::Settings => "Настроить масштаб",
            Button::Scale if self.scaling => "Выключить масштаб",
            Button::Scale => "Включить масштаб",
            Button::Close => "Закрыть игру",
            Button::Hide => "Скрыть панель",
            Button::Pin if self.pinned => "Открепить панель",
            Button::Pin => "Закрепить панель",
            Button::Grip if self.pinned => "Панель закреплена",
            Button::Grip => "Перетащить панель",
            Button::Minimize => "Свернуть игру",
            Button::Shot if self.flash => "Снимок сохранён",
            Button::Shot => "Сделать скриншот",
        }))
    }
    fn px(&self, n: i32) -> i32 {
        (f64::from(n) * self.scale).round() as i32
    }
    pub fn width(&self) -> i32 {
        self.px(414)
    }
    pub fn height(&self) -> i32 {
        self.px(if self.menu.is_some() { 304 } else { 42 })
    }
    pub fn edges(&self, b: Button) -> [i32; 2] {
        let (x, width) = match b {
            Button::Grip => (0, 28),
            Button::Fps => (91, 69),
            Button::Scale => (166, 34),
            Button::Settings => (200, 34),
            Button::Shot => (234, 34),
            Button::Minimize => (268, 34),
            Button::Close => (302, 34),
            Button::Pin => (341, 34),
            Button::Hide => (375, 34),
            Button::Edit(_) => (0, 0),
        };
        [self.px(x), self.px(x + width)]
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Button> {
        if y < 0 || y >= self.height() {
            return None;
        }
        if y >= self.px(42) {
            let r = self.fps_footer();
            if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
                return Some(Button::Fps);
            }
            return self
                .menu_targets()
                .into_iter()
                .find(|(_, r)| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
                .map(|(edit, _)| Button::Edit(edit));
        }
        std::iter::once(Button::Fps).chain(BUTTONS).find(|&b| {
            let [l, r] = self.edges(b);
            (l..r).contains(&x)
        })
    }
    fn area(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }

    /// The same half-open pixel bounds drive native painting and hit testing.
    pub fn menu_targets(&self) -> Vec<(Edit, RECT)> {
        let mut cells = Vec::with_capacity(18);
        let Some(m) = &self.menu else { return cells };
        cells.push((Edit::Previous, self.area(12, 48, 32, 28)));
        cells.push((Edit::Next, self.area(370, 48, 32, 28)));
        for i in 0..8 {
            cells.push((
                Edit::Algorithm(i),
                self.area(12 + (i as i32 % 4) * 99, 86 + (i as i32 / 4) * 34, 93, 29),
            ));
        }
        for i in 0..4 {
            cells.push((Edit::Mode(i), self.area(12 + i as i32 * 99, 159, 93, 29)));
        }
        if m.algorithm == 0 {
            cells.push((Edit::Softer, self.area(12, 198, 32, 28)));
            cells.push((Edit::Sharper, self.area(370, 198, 32, 28)));
        }
        cells.push((Edit::Reset, self.area(12, 234, 167, 30)));
        if !m.saving {
            cells.push((Edit::Save, self.area(185, 234, 217, 30)));
        }
        cells
    }
    fn fps_footer(&self) -> RECT {
        self.area(12, 269, 390, 28)
    }
    fn draw_menu(
        &self,
        menu: &Menu,
        fill: impl Fn(RECT, u32),
        text: impl Fn(RECT, &str, i32, u32, bool),
    ) {
        const PRIMARY: u32 = 0xfff1ee;
        const SECONDARY: u32 = 0xd7bfb4;
        const SELECTED: u32 = 0xffb49e;
        const ACTIVE: u32 = 0x594432;
        const PANEL: u32 = 0x372b23;
        let tr = |key| self.language.tr(key);
        fill(self.area(12, 41, 390, 1), 0x54433e);
        text(self.area(51, 48, 312, 28), &menu.name, 13, PRIMARY, false);
        for (edit, rect) in self.menu_targets() {
            let (label, on) = match edit {
                Edit::Previous => ("‹", false),
                Edit::Next => ("›", false),
                Edit::Algorithm(i) => (
                    [
                        "FSR 1.0",
                        "Anime4K S",
                        "Anime4K M",
                        "Anime4K L",
                        "Lanczos3",
                        "Bicubic",
                        "Bilinear",
                        "Nearest",
                    ][i],
                    i == menu.algorithm,
                ),
                Edit::Mode(i) => (
                    tr(["Вписать", "Целый ×", "Растянуть", "Заполнить"][i]),
                    i == menu.mode,
                ),
                Edit::Softer => ("−", false),
                Edit::Sharper => ("+", false),
                Edit::Reset => (tr("Сбросить правки"), false),
                Edit::Save if menu.saved => (tr("Сохранено"), true),
                Edit::Save => (tr("Сохранить для игры"), true),
            };
            let hot = self.hot == Some(Button::Edit(edit));
            fill(
                rect,
                if hot {
                    0x665145
                } else if on {
                    ACTIVE
                } else {
                    PANEL
                },
            );
            text(
                rect,
                label,
                if label.chars().count() == 1 { 18 } else { 12 },
                if on { SELECTED } else { PRIMARY },
                false,
            );
        }
        if menu.saving {
            text(
                self.area(185, 234, 217, 30),
                tr("Сохранение…"),
                12,
                SECONDARY,
                false,
            );
        }
        let hint = if menu.algorithm == 0 {
            format!("{}   {}%", tr("Резкость FSR"), menu.sharpness)
        } else {
            tr("Резкость доступна в режиме FSR").into()
        };
        text(self.area(48, 198, 318, 28), &hint, 12, SECONDARY, false);
        let footer = self.fps_footer();
        if self.hot == Some(Button::Fps) {
            fill(footer, ACTIVE);
        }
        let rates = match self.rates {
            _ if !self.show_fps => tr("Показать FPS").into(),
            Some([capture, present, hz]) => {
                let mut info = format!(
                    "{} {capture} FPS      {} {present} FPS",
                    tr("Захват"),
                    tr("Вывод")
                );
                if hz > 0 {
                    info.push_str(&format!("      {} {hz} {}", tr("Экран"), tr("Гц")));
                }
                info
            }
            None if self.scaling => tr("Ожидание данных о кадрах").into(),
            None => tr("Масштабирование выключено").into(),
        };
        text(footer, &rates, 12, SECONDARY, false);
    }

    pub fn time(&self) -> String {
        let n = self.seconds.max(0);
        format!("{}:{:02}:{:02}", n / 3600, (n / 60) % 60, n % 60)
    }
    pub fn detail(&self) -> String {
        if self.flash {
            self.language.tr("Снимок").into()
        } else if self.paused {
            self.language.tr("Пауза").into()
        } else if self.show_fps
            && let Some([capture, fps, _]) = self.rates
        {
            format!("{capture}→{fps} FPS")
        } else if self.chars > 0 {
            format!("{} {}", self.chars, self.language.tr("симв."))
        } else {
            self.language.tr("В игре").into()
        }
    }
    fn rect(&self, l: i32, r: i32, margin: i32) -> RECT {
        RECT {
            left: l,
            top: self.px(margin),
            right: r,
            bottom: self.px(42) - self.px(margin),
        }
    }
    /// The caller owns the target DC. No object remains selected when it is deleted.
    pub fn draw(&self, dest: HDC) {
        if dest.is_null() {
            return;
        }
        let (w, h) = (self.width(), self.height());
        // SAFETY: all GDI objects belong to this paint call. DrawTextW is
        // given a live UTF-16 slice with its explicit length and no mutation flags.
        unsafe {
            let dc = CreateCompatibleDC(dest);
            if dc.is_null() {
                return;
            }
            let bmp = CreateCompatibleBitmap(dest, w, h);
            if bmp.is_null() {
                DeleteDC(dc);
                return;
            }
            let original = SelectObject(dc, bmp);
            let fill = |rect: RECT, color: u32| {
                let brush = CreateSolidBrush(color);
                if !brush.is_null() {
                    FillRect(dc, &rect, brush);
                    DeleteObject(brush);
                }
            };
            fill(
                RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
                0x241914,
            );
            fill(self.rect(self.px(162), self.px(163), 10), 0x54433e);
            let divider = (self.edges(Button::Close)[1] + self.edges(Button::Pin)[0]) / 2;
            fill(self.rect(divider, divider + self.px(1), 10), 0x54433e);
            SetBkMode(dc, TRANSPARENT as i32);
            let text = |mut rect: RECT, s: &str, size: i32, color: u32, icon: bool| {
                let font = CreateFontW(
                    -self.px(size),
                    0,
                    0,
                    0,
                    if icon { 400 } else { 600 },
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    if icon {
                        w!("Segoe MDL2 Assets")
                    } else {
                        w!("Segoe UI")
                    },
                );
                if font.is_null() {
                    return;
                }
                let old = SelectObject(dc, font);
                let content = s.encode_utf16().collect::<Vec<_>>();
                SetTextColor(dc, color);
                DrawTextW(
                    dc,
                    content.as_ptr(),
                    content.len() as i32,
                    &mut rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
                SelectObject(dc, old);
                DeleteObject(font);
            };
            if let Some(hint) = self.hint() {
                text(
                    self.rect(self.px(26), self.px(161), 0),
                    hint,
                    12,
                    if self.hot == Some(Button::Close) {
                        0xa1a3ff
                    } else {
                        0xfff1ee
                    },
                    false,
                );
            } else {
                text(
                    self.rect(self.px(25), self.px(91), 0),
                    &self.time(),
                    13,
                    0xfff1ee,
                    false,
                );
                let [left, right] = self.edges(Button::Fps);
                let detail = self.detail();
                text(
                    self.rect(left, right, 0),
                    &detail,
                    if detail.chars().count() > 9 { 10 } else { 11 },
                    if self.paused { 0x57c8ff } else { 0xbce687 },
                    false,
                );
            }
            for b in BUTTONS {
                let [l, r] = self.edges(b);
                if self.hot == Some(b) {
                    fill(
                        self.rect(l, r, 5),
                        if b == Button::Close {
                            0x39336e
                        } else {
                            0x50403a
                        },
                    );
                }
                let color = match b {
                    Button::Close => 0xa1a3ff,
                    Button::Grip => 0xb39f95,
                    Button::Pin if self.pinned => 0xffb49e,
                    Button::Scale if self.scaling => 0xbce687,
                    Button::Settings if self.menu.is_some() => 0xffb49e,
                    Button::Shot if self.flash => 0xbce687,
                    _ => 0xffefeb,
                };
                text(
                    self.rect(l, r, 0),
                    b.icon(),
                    if b == Button::Grip { 12 } else { 15 },
                    color,
                    true,
                );
            }
            if let Some(menu) = &self.menu {
                self.draw_menu(menu, fill, text);
            }
            BitBlt(dest, 0, 0, w, h, dc, 0, 0, SRCCOPY);
            SelectObject(dc, original);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Language;
    use std::cell::RefCell;

    fn labels(scene: &Scene) -> Vec<String> {
        let out = RefCell::new(Vec::new());
        scene.draw_menu(
            scene.menu.as_ref().unwrap(),
            |_, _| {},
            |_, s, _, _, _| out.borrow_mut().push(s.to_owned()),
        );
        out.into_inner()
    }

    #[test]
    fn menu_translates_controls_but_keeps_profile_name_and_live_readings() {
        let mut scene = Scene {
            language: Language::from_code("en"),
            menu: Some(Menu {
                name: "Сохранить".into(),
                sharpness: 73,
                ..Menu::default()
            }),
            rates: Some([21, 60, 144]),
            ..Scene::default()
        };
        let menu = labels(&scene);
        assert_eq!(menu[0], "Сохранить");
        for expected in [
            "Fit",
            "Save for this game",
            "FSR sharpness   73%",
            "Capture 21 FPS      Output 60 FPS      Display 144 Hz",
        ] {
            assert!(menu.iter().any(|label| label == expected), "{menu:?}");
        }
        scene.menu.as_mut().unwrap().saving = true;
        scene.rates = Some([15, 30, 0]);
        let menu = labels(&scene);
        assert!(menu.iter().any(|label| label == "Saving…"));
        assert!(
            !menu
                .iter()
                .any(|label| label.contains("Hz") || label.contains("Save for"))
        );
        assert_eq!(scene.hit(200, 245), None);
    }

    #[test]
    fn session_fps_toggle_hides_all_rates_and_has_a_separate_hit_area() {
        for scale in [0.65, 1., 1.25, 1.5, 2., 4.] {
            let mut s = Scene {
                scale,
                language: Language::English,
                menu: Some(Menu::default()),
                rates: Some([28, 72, 144]),
                show_fps: false,
                ..Scene::default()
            };
            assert_eq!(s.hit(s.px(120), s.px(20)), Some(Button::Fps));
            assert_eq!(s.hit(s.px(200), s.px(282)), Some(Button::Fps));
            assert_eq!(s.hit(s.edges(Button::Fps)[0] - 1, s.px(20)), None);
            assert_eq!(s.hit(s.px(166), s.px(20)), Some(Button::Scale));
            assert!(labels(&s).iter().any(|label| label == "Show FPS"));
            assert!(!labels(&s).iter().any(|label| label.contains("72")));
            s.hot = Some(Button::Fps);
            assert_eq!(s.hint(), Some("Show FPS"));
            s.show_fps = true;
            assert_eq!(s.hint(), Some("Hide FPS"));
            assert!(labels(&s).iter().any(|label| label.contains("72 FPS")));
        }
    }

    #[test]
    fn translated_hints_and_counts_keep_their_priority() {
        for (code, close, count, pause) in [
            ("en", "Close game", "123 chars", "Paused"),
            ("uk", "Закрити гру", "123 симв.", "Пауза"),
            ("ja", "ゲームを終了", "123 文字", "一時停止"),
            ("unknown", "Закрыть игру", "123 симв.", "Пауза"),
        ] {
            let mut s = Scene {
                language: Language::from_code(code),
                chars: 123,
                hot: Some(Button::Close),
                ..Scene::default()
            };
            assert_eq!(s.hint(), Some(close));
            assert_eq!(s.detail(), count);
            s.rates = Some([1, 23, 60]);
            assert_eq!(s.detail(), "1→23 FPS");
            s.paused = true;
            assert_eq!(s.detail(), pause);
        }
    }
}
