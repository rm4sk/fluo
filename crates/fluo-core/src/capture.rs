//! Captured pixels are produced by the native window worker. Neither a target
//! window nor an arbitrary image destination can be submitted by the webview.
use crate::{
    Error, Library, Result, Settings,
    backup::{linked, valid_name},
    gallery::ensure_folder,
    settings::replace,
};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

const LOCAL: &str = "screenshots-local.json";
const FOLDER: &str = "Выберите доступную локальную папку скриншотов";
const BAD: &str = "Не удалось сохранить снимок игрового окна";

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct Prefs {
    pub format: String,
    pub quality: u8,
    pub sound: bool,
    pub prefix: String,
}
impl Settings {
    pub fn capture(&self) -> Prefs {
        let s = &self.0;
        Prefs {
            format: if s["ScreenshotFormat"] == "jpg" {
                "jpg"
            } else {
                "png"
            }
            .into(),
            quality: s["JpegQuality"].as_i64().unwrap_or(92).clamp(50, 100) as u8,
            sound: s["ScreenshotSound"] != false,
            prefix: s["ScreenshotPrefix"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(240)
                .collect(),
        }
    }
    pub fn save_capture(&mut self, root: &Path, p: &Prefs) -> Result<()> {
        if !matches!(p.format.as_str(), "png" | "jpg")
            || !(50..=100).contains(&p.quality)
            || p.prefix.chars().count() > 240
            || p.prefix.contains('\0')
        {
            return Err(Error::Invalid("Проверьте параметры скриншота"));
        }
        self.0["ScreenshotFormat"] = json!(p.format);
        self.0["ScreenshotSound"] = json!(p.sound);
        self.0["JpegQuality"] = json!(p.quality);
        self.0["ScreenshotPrefix"] = json!((!p.prefix.trim().is_empty()).then_some(&p.prefix));
        self.save(root)
    }
    pub fn choose_capture_directory(&mut self, root: &Path, chosen: Option<&Path>) -> Result<()> {
        let value = if let Some(path) = chosen {
            check_directory(path)?;
            let text = path.to_str().ok_or(Error::Invalid(FOLDER))?;
            Some(text)
        } else {
            None
        };
        replace(root, LOCAL, b"")?;
        self.0["ScreenshotsFolder"] = json!(value);
        self.save(root)?;
        if let Some(text) = value {
            replace(root, LOCAL, &serde_json::to_vec(text)?)?;
        }
        Ok(())
    }
    pub fn capture_directory(&self, root: &Path) -> Result<Option<PathBuf>> {
        let Some(value) = self.0["ScreenshotsFolder"]
            .as_str()
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        let grant = root.join(LOCAL);
        if !grant.is_file()
            || linked(&grant)?
            || grant.metadata()?.len() > 65536
            || fs::read(grant)? != serde_json::to_vec(value)?
        {
            return Ok(None);
        }
        let path = Path::new(value);
        check_directory(path)?;
        Ok(Some(path.into()))
    }
}

fn check_directory(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path.to_string_lossy().starts_with(r"\\")
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || !path.is_dir()
    {
        return Err(Error::Invalid(FOLDER));
    }
    for p in path.ancestors() {
        if linked(p)? {
            return Err(Error::Invalid(FOLDER));
        }
    }
    Ok(())
}

pub(crate) fn external(root: &Path, game: i64, reference: &str) -> Result<PathBuf> {
    let base = Settings::load(root)?
        .capture_directory(root)?
        .ok_or(Error::Invalid(FOLDER))?;
    let dir = base.join(game.to_string());
    let path = Path::new(reference);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Invalid(FOLDER))?;
    if dir.join(name) != path
        || !valid_name(&format!("Screenshots/{game}/{name}"))
        || linked(&dir)?
        || linked(path)?
    {
        return Err(Error::Invalid(FOLDER));
    }
    Ok(path.to_owned())
}

pub fn base_name(prefix: &str, title: &str, stamp: &str) -> Result<String> {
    if stamp.len() != 19
        || !stamp.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 | 13 | 16 => c == b'-',
            10 => c == b'_',
            _ => c.is_ascii_digit(),
        })
    {
        return Err(Error::Invalid(BAD));
    }
    let pattern = regex::Regex::new(r"(?i)\{game\}").map_err(|_| Error::Invalid(BAD))?;
    let title = title.chars().take(160).collect::<String>();
    let expanded = pattern.replace_all(prefix, regex::NoExpand(&title));
    let mut clean = String::new();
    let mut units = 0;
    for ch in expanded.trim().chars() {
        let ch = if ch.is_control()
            || r#"<>:"/\|?*"#.contains(ch)
            || (ch == '.' && clean.ends_with('.'))
        {
            '_'
        } else {
            ch
        };
        units += ch.len_utf16();
        if units > 80 {
            break;
        }
        clean.push(ch);
    }
    let clean = clean.trim_end_matches([' ', '.']);
    let sep = if clean.is_empty() || clean.ends_with(['_', '-']) {
        ""
    } else {
        "_"
    };
    let name = format!("{clean}{sep}{stamp}");
    if !valid_name(&format!("Screenshots/1/{name}.png")) {
        return Ok(format!("_{stamp}"));
    }
    Ok(name)
}
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}
pub enum Source {
    Hotkey,
    Manual,
    Overlay,
    Upscaled,
}
impl Frame {
    /// Decode only the renderer's private temporary PNG. Use the same bounds as save_frame.
    pub fn from_png(path: &Path) -> Result<Self> {
        use image::{DynamicImage, ImageDecoder, codecs::png::PngDecoder};
        let decoder = PngDecoder::new(std::io::BufReader::new(fs::File::open(path)?))
            .map_err(|_| Error::Invalid(BAD))?;
        let (width, height) = decoder.dimensions();
        if !(1..=12000).contains(&width)
            || !(1..=12000).contains(&height)
            || width * height > 32_000_000
        {
            return Err(Error::Invalid(BAD));
        }
        let rgb = DynamicImage::from_decoder(decoder)
            .map_err(|_| Error::Invalid(BAD))?
            .into_rgb8()
            .into_raw();
        Ok(Self { width, height, rgb })
    }
    fn encode(&self, p: &Prefs) -> Result<Vec<u8>> {
        let (w, h) = (self.width, self.height);
        if !(1..=12000).contains(&w)
            || !(1..=12000).contains(&h)
            || w * h > 32_000_000
            || self.rgb.len() != (w * h * 3) as usize
        {
            return Err(Error::Invalid(BAD));
        }
        let mut bytes = Vec::new();
        if p.format == "jpg" {
            JpegEncoder::new_with_quality(&mut bytes, p.quality).write_image(
                &self.rgb,
                w,
                h,
                ExtendedColorType::Rgb8,
            )
        } else {
            PngEncoder::new(&mut bytes).write_image(&self.rgb, w, h, ExtendedColorType::Rgb8)
        }
        .map_err(|_| Error::Invalid(BAD))?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(Error::Invalid(
                "Снимок больше 16 МиБ. Выберите JPEG в настройках.",
            ));
        }
        Ok(bytes)
    }
}
pub(crate) struct CaptureFolder {
    pub(crate) path: PathBuf,
    game: i64,
    external: bool,
}

impl CaptureFolder {
    fn new(root: &Path, game: i64, settings: &Settings) -> Result<Self> {
        let chosen = settings.capture_directory(root)?;
        let external = chosen.is_some();
        let base = chosen.unwrap_or_else(|| root.join("Screenshots"));
        ensure_folder(&base)?;
        let path = base.join(game.to_string());
        ensure_folder(&path)?;
        Ok(Self {
            path,
            game,
            external,
        })
    }

    pub(crate) fn reference(&self, file: &Path) -> Result<String> {
        if self.external {
            return Ok(file.to_str().ok_or(Error::Invalid(FOLDER))?.to_owned());
        }
        let name = file
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or(Error::Invalid("Неверное имя снимка"))?;
        Ok(format!("@Screenshots\\{}\\{name}", self.game))
    }
}

impl Library {
    pub(crate) fn capture_folder(&self, root: &Path, game: i64) -> Result<CaptureFolder> {
        self.0
            .query_row("SELECT 1 FROM games WHERE id=?1", [game], |_| Ok(()))?;
        CaptureFolder::new(root, game, &Settings::load(root)?)
    }

    pub fn screenshot_folder(&self, root: &Path, game: i64) -> Result<PathBuf> {
        Ok(self.capture_folder(root, game)?.path)
    }

    pub fn save_frame(
        &mut self,
        root: &Path,
        game: i64,
        frame: Frame,
        source: Source,
        stamp: &str,
    ) -> Result<i64> {
        let title: String =
            self.0
                .query_row("SELECT title FROM games WHERE id=?1", [game], |r| r.get(0))?;
        let s = Settings::load(root)?;
        let p = s.capture();
        let base = base_name(&p.prefix, &title, stamp)?;
        let bytes = frame.encode(&p)?;
        let folder = CaptureFolder::new(root, game, &s)?;
        let mut file = tempfile::NamedTempFile::new_in(&folder.path)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        let kind = match source {
            Source::Hotkey => "hotkey",
            Source::Manual => "manual",
            Source::Overlay => "overlay",
            Source::Upscaled => "upscaled",
        };
        for i in 1..=9999 {
            let suffix = if i == 1 {
                String::new()
            } else {
                format!("_{i}")
            };
            let name = format!("{base}{suffix}.{}", p.format);
            let dest = folder.path.join(name);
            let reference = folder.reference(&dest)?;
            let tx = self.0.transaction()?;
            tx.execute("INSERT INTO screenshots(game_id,file_path,created_utc,added_utc,width,height,file_size,source)
            VALUES(?1,?2,strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),?3,?4,?5,?6)",
            params![game,reference,frame.width,frame.height,bytes.len() as i64,kind])?;
            let id = tx.last_insert_rowid();
            match file.persist_noclobber(&dest) {
                Ok(_) => {
                    tx.commit()?;
                    return Ok(id);
                }
                Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {
                    file = e.file;
                }
                Err(e) => return Err(e.error.into()),
            }
        }
        Err(Error::Invalid(BAD))
    }
}
