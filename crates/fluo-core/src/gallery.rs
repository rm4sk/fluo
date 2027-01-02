use crate::{
    ArtKind, ArtState, Error, Library, Result,
    artwork::{decode_image, read_image},
    backup::{linked, valid_name},
};
use serde::Serialize;
use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

/// Only ids and presentation fields cross IPC. Imported paths stay in SQLite.
#[derive(Serialize)]
pub struct Screenshot {
    pub id: i64,
    pub created: String,
    pub added: String,
    pub width: i64,
    pub height: i64,
    pub size: i64,
    pub source: Option<String>,
    pub note: Option<String>,
}

pub(crate) fn ensure_folder(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        fs::create_dir(path)?;
    }
    if linked(path)? || !path.is_dir() {
        return Err(Error::Invalid("Недоступная папка скриншотов"));
    }
    Ok(())
}

impl Library {
    pub fn screenshots(&self, game: i64) -> Result<Vec<Screenshot>> {
        let mut list = self.0.prepare(
            "SELECT id,created_utc,added_utc,width,height,file_size,source,note
            FROM screenshots WHERE game_id=?1 ORDER BY added_utc DESC,id DESC",
        )?;
        let rows = list.query_map([game], |row| {
            Ok(Screenshot {
                id: row.get(0)?,
                created: row.get(1)?,
                added: row.get(2)?,
                width: row.get(3)?,
                height: row.get(4)?,
                size: row.get(5)?,
                source: row.get(6)?,
                note: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn screenshot_path(&self, root: &Path, game: i64, shot: i64) -> Result<PathBuf> {
        let reference: String = self.0.query_row(
            "SELECT file_path FROM screenshots WHERE game_id=?1 AND id=?2",
            [game, shot],
            |row| row.get(0),
        )?;
        let Some(relative) = reference.strip_prefix('@') else {
            return crate::capture::external(root, game, &reference);
        };
        let relative = relative.replace('\\', "/");
        if !valid_name(&relative) || !relative.starts_with(&format!("Screenshots/{game}/")) {
            return Err(Error::Invalid("Изображение вне папки скриншотов игры"));
        }
        let mut path = root.to_path_buf();
        for part in relative.split('/') {
            path.push(part);
            if linked(&path)? {
                return Err(Error::Invalid("Ссылка вместо снимка"));
            }
        }
        Ok(path)
    }

    pub fn screenshot_bytes(
        &self,
        root: &Path,
        game: i64,
        shot: i64,
        thumbnail: bool,
    ) -> Result<Vec<u8>> {
        let path = self.screenshot_path(root, game, shot)?;
        let (bytes, _) = read_image(&path, false)?;
        if !thumbnail {
            return Ok(bytes);
        }
        let decoded = decode_image(&bytes)?;
        let mut output = Cursor::new(Vec::new());
        decoded
            .thumbnail(360, 240)
            .write_to(&mut output, image::ImageFormat::Png)
            .map_err(|_| Error::Invalid("Не удалось создать миниатюру"))?;
        Ok(output.into_inner())
    }

    /// Only a local, validated image belonging to this game may be selected in Explorer.
    pub fn screenshot_for_explorer(&self, root: &Path, game: i64, shot: i64) -> Result<PathBuf> {
        let path = self.screenshot_path(root, game, shot)?;
        let ext = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if !path.is_absolute()
            || !["jpg", "jpeg", "png", "webp"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        {
            return Err(Error::Invalid("Недоступный формат скриншота"));
        }
        read_image(&path, true)?;
        Ok(path)
    }

    /// ClipboardItem accepts PNG. Encode the original pixels, never the thumbnail.
    pub fn screenshot_png(&self, root: &Path, game: i64, shot: i64) -> Result<Vec<u8>> {
        let path = self.screenshot_path(root, game, shot)?;
        let (bytes, format) = read_image(&path, false)?;
        let decoded = decode_image(&bytes)?;
        if format == "png" {
            return Ok(bytes);
        }
        let mut output = Cursor::new(Vec::new());
        decoded
            .write_to(&mut output, image::ImageFormat::Png)
            .map_err(|_| Error::Invalid("Не удалось скопировать изображение"))?;
        Ok(output.into_inner())
    }

    pub fn import_screenshot(&mut self, root: &Path, game: i64, source: &Path) -> Result<i64> {
        let (bytes, ext) = read_image(source, false)?;
        let decoded = decode_image(&bytes)?;
        let (width, height) = (decoded.width(), decoded.height());
        drop(decoded);
        let folder = self.capture_folder(root, game)?;
        let mut file = tempfile::Builder::new()
            .prefix("import_")
            .suffix(&format!(".{ext}"))
            .tempfile_in(&folder.path)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        let reference = folder.reference(file.path())?;
        let modified =
            time::OffsetDateTime::from(fs::metadata(source)?.modified()?).unix_timestamp();
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO screenshots(game_id,file_path,created_utc,added_utc,width,height,file_size,source)
            VALUES(?1,?2,coalesce(strftime('%Y-%m-%dT%H:%M:%f0000Z',?6,'unixepoch'),strftime('%Y-%m-%dT%H:%M:%f0000Z','now')),strftime('%Y-%m-%dT%H:%M:%f0000Z','now'),?3,?4,?5,'import')",
            rusqlite::params![game,reference,width,height,bytes.len() as i64,modified])?;
        let id = tx.last_insert_rowid();
        file.keep().map_err(|e| e.error)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn screenshot_as_banner(&mut self, root: &Path, game: i64, shot: i64) -> Result<()> {
        let expected = self.art_state(game, ArtKind::Banner)?;
        self.screenshot_banner_if_current(root, game, shot, &expected)
    }

    pub fn screenshot_banner_if_current(
        &mut self,
        root: &Path,
        game: i64,
        shot: i64,
        expected: &ArtState,
    ) -> Result<()> {
        let path = self.screenshot_path(root, game, shot)?;
        self.import_art_if_current(root, game, ArtKind::Banner, &path, expected)
    }

    /// Keep the media file. An imported database may refer to a shared copy.
    pub fn remove_screenshot(&mut self, game: i64, shot: i64) -> Result<()> {
        if self.0.execute(
            "DELETE FROM screenshots WHERE game_id=?1 AND id=?2",
            [game, shot],
        )? != 1
        {
            return Err(Error::Invalid("Скриншот не найден"));
        }
        Ok(())
    }
}
