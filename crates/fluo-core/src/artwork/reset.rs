//! Reset one image without dropping the current one while the network is busy.
use super::{ArtKind, ArtState, CHANGED, VnArt, from_metadata};
use crate::{Error, Library, Result, vndb};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::path::Path;

pub struct ArtResetPlan {
    game: i64,
    vn: String,
    kind: ArtKind,
    expected: ArtState,
    original: Option<String>,
}

pub struct ArtReset {
    image: VnArt,
    original: Option<String>,
    updated: Value,
}

// A linked title can have no cached metadata after a legacy import. Distinguish
// this from the game having been removed or relinked.
fn linked_cache(conn: &Connection, game: i64, vn: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT m.json FROM games g LEFT JOIN vn_meta m ON m.vndb_id=g.vndb_id
         WHERE g.id=?1 AND g.vndb_id=?2",
        params![game, vn],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(Error::Invalid(CHANGED))
}

impl Library {
    pub fn plan_art_reset(
        &self,
        game: i64,
        vn: &str,
        kind: ArtKind,
        expected: &ArtState,
    ) -> Result<ArtResetPlan> {
        vndb::check_id(vn)?;
        if self.art_state(game, kind)? != *expected {
            return Err(Error::Invalid(CHANGED));
        }
        let original = linked_cache(&self.0, game, vn)?;
        Ok(ArtResetPlan {
            game,
            vn: vn.to_owned(),
            kind,
            expected: expected.clone(),
            original,
        })
    }

    pub fn save_art_reset(&mut self, root: &Path, reset: &ArtReset, bytes: &[u8]) -> Result<()> {
        self.save_checked_art(root, &reset.image, bytes, Some(reset))
    }
}

impl ArtResetPlan {
    pub fn query(&self) -> Result<Value> {
        if self.original.is_none() {
            return vndb::details_query(&self.vn);
        }
        let fields = match self.kind {
            ArtKind::Cover => "id,title,image.url,image.sexual",
            ArtKind::Banner => {
                "id,title,screenshots.url,screenshots.thumbnail,screenshots.sexual,screenshots.violence"
            }
        };
        Ok(json!({"filters":["id","=",self.vn],"fields":fields,"results":1}))
    }

    pub fn resolve(self, response: &Value) -> Result<Option<ArtReset>> {
        let fresh = vndb::metadata(&self.vn, response, None)?;
        let Some(image) =
            from_metadata(self.game, &self.vn, self.kind, false, self.expected, &fresh)?.pop()
        else {
            return Ok(None);
        };
        let updated = if let Some(raw) = &self.original {
            let mut stored: Value = serde_json::from_str(raw)?;
            if stored["VndbId"] != self.vn {
                return Err(Error::Invalid(CHANGED));
            }
            let keys: &[&str] = match self.kind {
                ArtKind::Cover => &["ImageUrl", "ImageSexual"],
                ArtKind::Banner => &["Screenshots"],
            };
            for &key in keys {
                stored[key] = fresh[key].clone();
            }
            stored
        } else {
            fresh
        };
        Ok(Some(ArtReset {
            image,
            original: self.original,
            updated,
        }))
    }
}

impl ArtReset {
    pub fn image(&self) -> &VnArt {
        &self.image
    }

    pub fn check(&self, library: &Library) -> Result<()> {
        if library.art_state(self.image.game, self.image.kind)? != self.image.previous
            || linked_cache(&library.0, self.image.game, &self.image.vn)? != self.original
        {
            return Err(Error::Invalid(CHANGED));
        }
        Ok(())
    }

    // Only the requested media fields change in an existing cache. A partial
    // refresh must not extend the lifetime of stale titles or descriptions.
    pub(super) fn write_cache(&self, tx: &rusqlite::Transaction<'_>) -> Result<()> {
        let item = &self.image;
        if linked_cache(tx, item.game, &item.vn)? != self.original {
            return Err(Error::Invalid(CHANGED));
        }
        if self.original.is_some() {
            tx.execute(
                "UPDATE vn_meta SET json=?1 WHERE vndb_id=?2",
                params![self.updated.to_string(), item.vn],
            )?;
        } else {
            let fetched = self.updated["FetchedUtc"]
                .as_str()
                .ok_or(Error::Invalid(CHANGED))?;
            tx.execute(
                "INSERT INTO vn_meta(vndb_id,json,fetched_utc) VALUES(?1,?2,?3)",
                params![item.vn, self.updated.to_string(), fetched],
            )?;
        }
        Ok(())
    }
}
