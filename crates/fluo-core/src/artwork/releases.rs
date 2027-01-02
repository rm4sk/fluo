//! Request only public release metadata for a linked VN. The UI receives an
//! ordered list of labels, never a URL that it can substitute on download.
use super::{ArtKind, ArtState, CHANGED, Error, Library, Origin, Result, VnArt, cdn_path};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Serialize)]
pub struct EditionImage {
    id: String,
    title: String,
    languages: Vec<String>,
    width: u32,
    height: u32,
    #[serde(skip)]
    pub art: VnArt,
}

pub(super) fn check(
    conn: &Connection,
    game: i64,
    vn: &str,
    kind: ArtKind,
    expected: &ArtState,
) -> Result<()> {
    crate::vndb::check_id(vn)?;
    let sql = match kind {
        ArtKind::Cover => {
            "SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2 AND cover_path IS ?3 AND custom_cover=?4"
        }
        ArtKind::Banner => {
            "SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2 AND banner_path IS ?3 AND custom_banner=?4"
        }
    };
    if !conn
        .prepare(sql)?
        .exists(params![game, vn, expected.path, expected.custom])?
    {
        return Err(Error::Invalid(CHANGED));
    }
    Ok(())
}

impl EditionImage {
    pub fn check(&self, db: &Library) -> Result<()> {
        let item = &self.art;
        check(&db.0, item.game, &item.vn, item.kind, &item.previous)
    }
}

fn accept<'a>(image: &'a Value, vn: &str, kind: ArtKind) -> Option<(&'a str, u32, u32)> {
    let url = image["url"].as_str()?;
    if !(cdn_path(url, "https://t.vndb.org/rl/") || cdn_path(url, "https://t.vndb.org/cv/"))
        || (!image["vn"].is_null() && image["vn"] != vn)
        || !(0.0..0.5).contains(&image["sexual"].as_f64()?)
        || !(0.0..1.0).contains(&image["violence"].as_f64()?)
    {
        return None;
    }
    let width = image["dims"][0].as_u64()?;
    let height = image["dims"][1].as_u64()?;
    if !(1..=12000).contains(&width)
        || !(1..=12000).contains(&height)
        || width * height > 32_000_000
    {
        return None;
    }
    let category = image["type"].as_str()?;
    let fits = match kind {
        ArtKind::Cover => matches!(category, "pkgfront" | "dig") && height >= width,
        ArtKind::Banner => {
            matches!(category, "pkgfront" | "dig" | "pkgcontent") && width * 5 > height * 6
        }
    };
    fits.then_some((url, width as u32, height as u32))
}

impl Library {
    pub fn edition_art(
        &self,
        game: i64,
        vn: &str,
        kind: ArtKind,
        expected: &ArtState,
        fetch: impl FnOnce(&Value) -> Result<Value>,
    ) -> Result<Vec<EditionImage>> {
        check(&self.0, game, vn, kind, expected)?;
        let result = fetch(&json!({
            "filters":["vn","=",["id","=",vn]],
            "fields":"id,title,languages.lang,vns.id,images.vn,images.type,images.url,images.dims,images.sexual,images.violence",
            "sort":"released","results":100
        }))?;
        check(&self.0, game, vn, kind, expected)?;
        let rows = result["results"]
            .as_array()
            .ok_or(Error::Invalid("Не удалось прочитать список изданий"))?;
        let mut choices = Vec::new();
        let mut seen = HashSet::new();
        for row in rows.iter().take(100) {
            let Some(id) = row["id"].as_str().filter(|s| crate::editions::valid(s)) else {
                continue;
            };
            if !row["vns"]
                .as_array()
                .is_some_and(|links| links.iter().any(|link| link["id"] == vn))
            {
                continue;
            }
            let title: String = row["title"]
                .as_str()
                .unwrap_or(id)
                .chars()
                .take(150)
                .collect();
            let languages: Vec<_> = row["languages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| l["lang"].as_str())
                .filter(|s| s.len() <= 8 && s.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-'))
                .take(12)
                .map(str::to_owned)
                .collect();
            for image in row["images"].as_array().into_iter().flatten() {
                let Some((url, width, height)) = accept(image, vn, kind) else {
                    continue;
                };
                if !seen.insert(url) {
                    continue;
                }
                choices.push(EditionImage {
                    id: id.to_owned(),
                    title: title.clone(),
                    languages: languages.clone(),
                    width,
                    height,
                    art: VnArt {
                        game,
                        vn: vn.to_owned(),
                        kind,
                        previous: expected.clone(),
                        url: url.to_owned(),
                        origin: Origin::Release,
                    },
                });
                if choices.len() == 100 {
                    return Ok(choices);
                }
            }
        }
        Ok(choices)
    }
}
