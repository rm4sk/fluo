//! SteamGridDB metadata and encrypted profile storage. Keys are encrypted by
//! Windows in the desktop layer before entering the profile.
use crate::{ArtKind, Error, Library, Result, backup::is_link, settings::replace};
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashSet, fs, io::Read, path::Path};
use time::OffsetDateTime;
const FILE: &str = "sgdb_key.dat";
const LIMIT: u64 = 64 * 1024;
const INVALID: &str = "Не удалось прочитать ответ SteamGridDB";
const BAD_KEY: &str = "Проверьте ключ SteamGridDB в настройках VNDB.";

pub fn load(root: &Path) -> Result<Vec<u8>> {
    let path = root.join(FILE);
    let meta = fs::symlink_metadata(&path).map_err(|_| Error::Invalid(BAD_KEY))?;
    if is_link(&meta) || !meta.is_file() || meta.len() > LIMIT {
        return Err(Error::Invalid(BAD_KEY));
    }
    let mut blob = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut blob)?;
    if blob.is_empty() || blob.len() as u64 > LIMIT {
        return Err(Error::Invalid(BAD_KEY));
    }
    Ok(blob)
}

pub fn store(root: &Path, encrypted: Option<&[u8]>) -> Result<()> {
    let path = root.join(FILE);
    let exists = match fs::symlink_metadata(&path) {
        Ok(meta) if is_link(&meta) || !meta.is_file() => return Err(Error::Invalid(BAD_KEY)),
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    if let Some(data) = encrypted {
        if data.is_empty() || data.len() as u64 > LIMIT {
            return Err(Error::Invalid(BAD_KEY));
        }
        replace(root, FILE, data)?;
    } else if exists {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[derive(Clone, Serialize)]
pub struct Match {
    pub id: u32,
    name: String,
    year: Option<i32>,
}

#[derive(Clone, Serialize)]
pub struct Image {
    width: u64,
    height: u64,
    style: String,
    author: String,
    #[serde(skip)]
    url: String,
}
impl Image {
    pub fn url(&self) -> &str {
        &self.url
    }
}

fn text(field: &Value) -> String {
    field
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect()
}
fn data(doc: &Value) -> Result<&Value> {
    if doc["success"] != true {
        return Err(Error::Invalid(INVALID));
    }
    Ok(&doc["data"])
}
pub fn games(doc: &Value) -> Result<Vec<Match>> {
    let rows = match data(doc)? {
        Value::Array(rows) => rows.as_slice(),
        one @ Value::Object(_) => std::slice::from_ref(one),
        _ => return Err(Error::Invalid(INVALID)),
    };
    let mut seen = HashSet::new();
    Ok(rows
        .iter()
        .take(100)
        .filter_map(|row| {
            let id = u32::try_from(row["id"].as_u64()?).ok()?;
            let name = text(&row["name"]);
            if id == 0 || name.is_empty() || !seen.insert(id) {
                return None;
            }
            let year = row["release_date"]
                .as_i64()
                .filter(|t| *t > 0)
                .and_then(|secs| OffsetDateTime::from_unix_timestamp(secs).ok())
                .map(|date| date.year());
            Some(Match { id, name, year })
        })
        .collect())
}
fn valid_url(url: &str, kind: ArtKind) -> bool {
    let prefix = match kind {
        ArtKind::Cover => "https://cdn2.steamgriddb.com/grid/",
        ArtKind::Banner => "https://cdn2.steamgriddb.com/hero/",
    };
    url.strip_prefix(prefix)
        .and_then(|s| s.split_once('.'))
        .is_some_and(|(id, ext)| {
            (16..=64).contains(&id.len())
                && id.bytes().all(|c| c.is_ascii_hexdigit())
                && matches!(ext, "png" | "jpg" | "jpeg" | "webp")
        })
}
pub fn images(doc: &Value, kind: ArtKind) -> Result<Vec<Image>> {
    let rows = data(doc)?.as_array().ok_or(Error::Invalid(INVALID))?;
    let mut seen = HashSet::new();
    Ok(rows
        .iter()
        .take(100)
        .filter_map(|row| {
            let url = row["url"].as_str()?;
            let width = row["width"].as_u64()?;
            let height = row["height"].as_u64()?;
            let fits = match kind {
                ArtKind::Cover => height >= width,
                ArtKind::Banner => width > height,
            };
            if !fits
                || !(1..=12000).contains(&width)
                || !(1..=12000).contains(&height)
                || width * height > 32_000_000
                || row["nsfw"] != false
                || row["humor"] == true
                || row["animated"] == true
                || !valid_url(url, kind)
                || !seen.insert(url)
            {
                return None;
            }
            Some(Image {
                width,
                height,
                style: text(&row["style"]),
                author: text(&row["author"]["name"]),
                url: url.to_owned(),
            })
        })
        .collect())
}

impl Library {
    pub fn steam_library_link(&self, game: i64) -> Result<String> {
        let app = self.steam_app(game)?;
        Ok(format!("steam://nav/games/details/{app}"))
    }

    pub fn steam_app(&self, game: i64) -> Result<u32> {
        let id: Option<i64> = self.0.query_row(
            "SELECT steam_app_id FROM games WHERE id=?1",
            [game],
            |row| row.get(0),
        )?;
        id.and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0)
            .ok_or(Error::Invalid("У игры нет номера Steam"))
    }
}
