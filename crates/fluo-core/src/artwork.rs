use crate::{
    Error, Library, Result,
    backup::{linked, valid_name},
};
use image::{ImageFormat, ImageReader};
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;
mod releases;
mod reset;
pub use releases::EditionImage;
pub use reset::{ArtReset, ArtResetPlan};
const CHANGED: &str = "Изображение изменилось. Откройте окно заново.";
const INVALID: &str = "Нужен файл PNG, JPEG или WebP до 16 МиБ и 32 мегапикселей";

#[derive(Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ArtKind {
    Cover,
    Banner,
}

/// A compare-and-swap value only. A path supplied by the UI is never opened.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ArtState {
    pub path: Option<String>,
    pub custom: bool,
}

fn update(
    db: &rusqlite::Connection,
    game: i64,
    kind: ArtKind,
    expected: &ArtState,
    next: Option<&str>,
    custom: bool,
) -> Result<()> {
    let sql = match kind {
        ArtKind::Cover => {
            "UPDATE games SET cover_path=?2,custom_cover=?3
            WHERE id=?1 AND cover_path IS ?4 AND custom_cover=?5"
        }
        ArtKind::Banner => {
            "UPDATE games SET banner_path=?2,custom_banner=?3
            WHERE id=?1 AND banner_path IS ?4 AND custom_banner=?5"
        }
    };
    if db.execute(
        sql,
        rusqlite::params![game, next, custom, expected.path, expected.custom],
    )? != 1
    {
        return Err(Error::Invalid(CHANGED));
    }
    Ok(())
}
impl ArtKind {
    fn folder(self) -> &'static str {
        match self {
            Self::Cover => "Covers",
            Self::Banner => "Banners",
        }
    }
}

pub(crate) fn decode_image(bytes: &[u8]) -> Result<image::DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(192 * 1024 * 1024);
    decoder.limits(limits);
    decoder.decode().map_err(|_| Error::Invalid(INVALID))
}

pub(crate) fn read_image(path: &Path, validate_pixels: bool) -> Result<(Vec<u8>, &'static str)> {
    if linked(path)? || !path.is_file() {
        return Err(Error::Invalid("Недоступный файл изображения"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let ext = validate(&bytes, validate_pixels)?;
    Ok((bytes, ext))
}
fn validate(bytes: &[u8], validate_pixels: bool) -> Result<&'static str> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Invalid(INVALID));
    }
    let format = image::guess_format(bytes).map_err(|_| Error::Invalid(INVALID))?;
    let ext = match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        ImageFormat::WebP => "webp",
        _ => return Err(Error::Invalid(INVALID)),
    };
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader()
        .into_dimensions()
        .map_err(|_| Error::Invalid(INVALID))?;
    if !(1..=12000).contains(&width)
        || !(1..=12000).contains(&height)
        || width * height > 32_000_000
    {
        return Err(Error::Invalid(INVALID));
    }
    if validate_pixels {
        decode_image(bytes)?;
    }
    Ok(ext)
}

impl Library {
    /// Resolve only the requested game's portable art. A path from a restored DB is untrusted.
    pub fn art_bytes(&self, root: &Path, id: i64, kind: ArtKind) -> Result<Vec<u8>> {
        let sql = match kind {
            ArtKind::Cover => "SELECT cover_path FROM games WHERE id=?1",
            ArtKind::Banner => "SELECT banner_path FROM games WHERE id=?1",
        };
        let reference: String = self.0.query_row(sql, [id], |row| row.get(0))?;
        let relative = reference.strip_prefix('@').unwrap_or("").replace('\\', "/");
        if !valid_name(&relative) || relative.split('/').next() != Some(kind.folder()) {
            return Err(Error::Invalid("Путь к изображению вне папки профиля"));
        }
        let mut path = root.to_path_buf();
        for part in relative.split('/') {
            path.push(part);
            if linked(&path)? {
                return Err(Error::Invalid("Ссылка вместо файла изображения"));
            }
        }
        read_image(&path, false).map(|(bytes, _)| bytes)
    }

    pub fn art_state(&self, id: i64, kind: ArtKind) -> Result<ArtState> {
        let sql = match kind {
            ArtKind::Cover => "SELECT cover_path,custom_cover FROM games WHERE id=?1",
            ArtKind::Banner => "SELECT banner_path,custom_banner FROM games WHERE id=?1",
        };
        Ok(self.0.query_row(sql, [id], |row| {
            Ok(ArtState {
                path: row.get(0)?,
                custom: row.get(1)?,
            })
        })?)
    }

    /// Detach the reference only. Other records or backups can share the same file.
    pub fn clear_art(&mut self, id: i64, kind: ArtKind, expected: &ArtState) -> Result<()> {
        if expected.path.is_none() && !expected.custom {
            return Err(Error::Invalid(CHANGED));
        }
        update(&self.0, id, kind, expected, None, false)
    }

    pub fn import_art(&mut self, root: &Path, id: i64, kind: ArtKind, source: &Path) -> Result<()> {
        let expected = self.art_state(id, kind)?;
        self.import_art_if_current(root, id, kind, source, &expected)
    }

    /// The caller obtained the source via the native file chooser. Keep originals intact.
    pub fn import_art_if_current(
        &mut self,
        root: &Path,
        id: i64,
        kind: ArtKind,
        source: &Path,
        expected: &ArtState,
    ) -> Result<()> {
        let (bytes, _) = read_image(source, false)?;
        self.import_art_bytes(root, id, kind, &bytes, expected)
    }

    /// Only native callers with a validated file or downloaded selection use this.
    pub fn import_art_bytes(
        &mut self,
        root: &Path,
        id: i64,
        kind: ArtKind,
        bytes: &[u8],
        expected: &ArtState,
    ) -> Result<()> {
        let ext = validate(bytes, true)?;
        let (temp, reference) = stage(root, id, kind, bytes, ext, true)?;
        let tx = self.0.transaction()?;
        update(&tx, id, kind, expected, Some(&reference), true)?;
        temp.keep().map_err(|e| e.error)?;
        tx.commit()?;
        Ok(())
    }
}
fn stage(
    root: &Path,
    id: i64,
    kind: ArtKind,
    bytes: &[u8],
    ext: &str,
    custom: bool,
) -> Result<(tempfile::NamedTempFile, String)> {
    let folder = kind.folder();
    let destination = root.join(folder);
    fs::create_dir_all(&destination)?;
    if linked(&destination)? {
        return Err(Error::Invalid("Ссылка вместо папки изображений"));
    }
    let mut temp = tempfile::Builder::new()
        .prefix(&format!("{id}_{}_", if custom { "custom" } else { "vndb" }))
        .suffix(&format!(".{ext}"))
        .tempfile_in(&destination)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    let name = temp
        .path()
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or(Error::Invalid("Недопустимое имя файла"))?;
    let reference = format!("@{folder}\\{name}");
    Ok((temp, reference))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Origin {
    Default,
    Screenshot,
    Release,
}

/// Remote images can only originate in linked metadata or a VNDB release query. Never accept
/// a download destination or URL from a webview command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VnArt {
    game: i64,
    vn: String,
    kind: ArtKind,
    previous: ArtState,
    url: String,
    origin: Origin,
}
impl VnArt {
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Validate the complete remote file before exposing a preview to the webview.
pub fn art_thumbnail(bytes: &[u8]) -> Result<Vec<u8>> {
    validate(bytes, false)?;
    let mut png = Cursor::new(Vec::new());
    decode_image(bytes)?
        .thumbnail(960, 540)
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| Error::Invalid(INVALID))?;
    Ok(png.into_inner())
}

pub(crate) fn cdn_url(raw: &str, kind: ArtKind) -> bool {
    let prefix = match kind {
        ArtKind::Cover => "https://t.vndb.org/cv/",
        ArtKind::Banner => "https://t.vndb.org/sf/",
    };
    cdn_path(raw, prefix)
}

fn cdn_path(raw: &str, prefix: &str) -> bool {
    let Some((folder, file)) = raw
        .strip_prefix(prefix)
        .and_then(|path| path.split_once('/'))
    else {
        return false;
    };
    let Some((id, ext)) = file.split_once('.') else {
        return false;
    };
    folder.len() == 2
        && folder.bytes().all(|c| c.is_ascii_digit())
        && (1..=12).contains(&id.len())
        && id.bytes().all(|c| c.is_ascii_digit())
        && matches!(ext, "jpg" | "jpeg" | "png" | "webp")
}

fn candidates(
    conn: &rusqlite::Connection,
    game: i64,
    vn: &str,
    kind: ArtKind,
    pinned: bool,
) -> Result<Vec<VnArt>> {
    crate::vndb::check_id(vn)?;
    let query = match kind {
        ArtKind::Cover => {
            "SELECT g.cover_path,g.custom_cover,m.json FROM games g JOIN vn_meta m ON m.vndb_id=g.vndb_id WHERE g.id=?1 AND g.vndb_id=?2"
        }
        ArtKind::Banner => {
            "SELECT g.banner_path,g.custom_banner,m.json FROM games g JOIN vn_meta m ON m.vndb_id=g.vndb_id WHERE g.id=?1 AND g.vndb_id=?2"
        }
    };
    let (previous, custom, raw): (Option<String>, bool, String) =
        conn.query_row(query, rusqlite::params![game, vn], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    let metadata: serde_json::Value = serde_json::from_str(&raw)?;
    from_metadata(
        game,
        vn,
        kind,
        pinned,
        ArtState {
            path: previous,
            custom,
        },
        &metadata,
    )
}

fn from_metadata(
    game: i64,
    vn: &str,
    kind: ArtKind,
    pinned: bool,
    previous: ArtState,
    metadata: &serde_json::Value,
) -> Result<Vec<VnArt>> {
    if metadata["VndbId"] != vn {
        return Ok(Vec::new());
    }
    let make = |url: &str| VnArt {
        game,
        vn: vn.to_owned(),
        kind,
        previous: previous.clone(),
        url: url.to_owned(),
        origin: if pinned {
            Origin::Screenshot
        } else {
            Origin::Default
        },
    };
    let mut seen = std::collections::HashSet::new();
    Ok(match kind {
        ArtKind::Cover => metadata["ImageUrl"]
            .as_str()
            .filter(|s| cdn_url(s, kind))
            .into_iter()
            .map(make)
            .collect(),
        ArtKind::Banner => metadata["Screenshots"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|shot| {
                let safe = (0.0..0.5).contains(&shot["Sexual"].as_f64()?)
                    && (0.0..1.0).contains(&shot["Violence"].as_f64()?);
                shot["Url"].as_str().filter(|s| safe && cdn_url(s, kind))
            })
            .filter(|url| seen.insert(*url))
            .take(if pinned { 64 } else { 1 })
            .map(make)
            .collect(),
    })
}

impl Library {
    pub fn vn_art(&self, game: i64, vn: &str, kind: ArtKind) -> Result<Option<VnArt>> {
        Ok(candidates(&self.0, game, vn, kind, false)?
            .pop()
            .filter(|item| !item.previous.custom))
    }

    /// Manual choices stay pinned, including the first image when chosen explicitly.
    pub fn banner_choices(&self, game: i64, vn: &str, expected: &ArtState) -> Result<Vec<VnArt>> {
        let items = candidates(&self.0, game, vn, ArtKind::Banner, true)?;
        if items.first().is_some_and(|v| &v.previous != expected) {
            return Err(Error::Invalid(CHANGED));
        }
        Ok(items)
    }

    /// Only an explicit replacement request can opt out of manual image protection.
    pub fn replacement_art(
        &self,
        game: i64,
        vn: &str,
        kind: ArtKind,
        expected: &ArtState,
    ) -> Result<Option<VnArt>> {
        let item = candidates(&self.0, game, vn, kind, false)?.pop();
        if item.as_ref().is_some_and(|v| &v.previous != expected) {
            return Err(Error::Invalid(CHANGED));
        }
        Ok(item)
    }

    /// The downloaded bytes are decoded before any profile change. A second
    /// check in an immediate transaction protects newer art and manual choices.
    pub fn save_vn_art(&mut self, root: &Path, item: &VnArt, bytes: &[u8]) -> Result<()> {
        self.save_checked_art(root, item, bytes, None)
    }

    fn save_checked_art(
        &mut self,
        root: &Path,
        item: &VnArt,
        bytes: &[u8],
        reset: Option<&ArtReset>,
    ) -> Result<()> {
        let ext = validate(bytes, true)?;
        let game = item.game;
        let kind = item.kind;
        let pinned = item.origin != Origin::Default;
        let same = item.previous.custom == pinned
            && item.previous.path.is_some()
            && self.art_bytes(root, game, kind).is_ok_and(|b| b == bytes);
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(reset) = reset {
            reset.write_cache(&tx)?;
        }
        if item.origin == Origin::Release {
            releases::check(&tx, game, &item.vn, kind, &item.previous)?;
        } else if !candidates(&tx, game, &item.vn, kind, pinned)?.contains(item) {
            return Err(Error::Invalid("Привязка или изображение изменились"));
        }
        if same {
            tx.commit()?;
            return Ok(());
        }
        let (temp, reference) = stage(root, game, kind, bytes, ext, pinned)?;
        update(&tx, game, kind, &item.previous, Some(&reference), pinned)?;
        temp.keep().map_err(|e| e.error)?;
        tx.commit()?;
        Ok(())
    }
}
