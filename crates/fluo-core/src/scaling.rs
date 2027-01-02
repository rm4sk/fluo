//! Fluo 1.7.1 shares each profile document with the overlay and hotkey editors.
use crate::{Error, Library, Result, Settings};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Options {
    pub algorithm: String,
    pub sharpness: f64,
    pub scale_mode: String,
    pub target_width: u32,
    pub target_height: u32,
    pub capture_method: String,
    pub draw_cursor: bool,
    pub cursor_capture: bool,
    pub adjust_cursor_speed: bool,
    pub v_sync: bool,
    pub auto_start: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            algorithm: "fsr".into(),
            sharpness: 0.3,
            scale_mode: "fit".into(),
            target_width: 0,
            target_height: 0,
            capture_method: "auto".into(),
            draw_cursor: true,
            cursor_capture: true,
            adjust_cursor_speed: true,
            v_sync: true,
            auto_start: false,
        }
    }
}
impl Options {
    pub fn validate(&self) -> Result<()> {
        if !matches!(
            self.algorithm.as_str(),
            "nearest"
                | "bilinear"
                | "bicubic"
                | "lanczos"
                | "fsr"
                | "anime4k_s"
                | "anime4k_m"
                | "anime4k_l"
        ) || !matches!(
            self.scale_mode.as_str(),
            "fit" | "integer" | "stretch" | "fill"
        ) || !matches!(self.capture_method.as_str(), "auto" | "wgc" | "gdi")
            || !(0.0..=1.0).contains(&self.sharpness)
        {
            return Err(Error::Invalid("Проверьте параметры масштабирования"));
        }
        if (self.target_width == 0) != (self.target_height == 0)
            || self.target_width.max(self.target_height) > 16384
        {
            return Err(Error::Invalid(
                "Укажите обе стороны до 16 384 пикселей или 0 × 0 для всего монитора",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub game: Option<i64>,
    pub builtin: bool,
    pub options: Options,
    pub users: u32,
    #[serde(skip)]
    pub controls: crate::controls::Controls,
    #[serde(skip)]
    pub layout: crate::overlay::Layout,
}
#[derive(Serialize)]
pub struct Profiles {
    pub enabled: bool,
    pub items: Vec<Item>,
    pub active: i64,
    pub assigned: Option<i64>,
    pub default: i64,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Destination {
    Edit,
    Copy { name: String },
    Individual { game: i64 },
}

fn available(db: &Connection, id: i64, game: Option<i64>) -> Result<()> {
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM upscale_profiles WHERE id=?1 AND (game_id IS NULL OR game_id=?2))",
        params![id,game],|r|r.get::<_,bool>(0))? {
        return Err(Error::Invalid("Этот профиль недоступен"));
    }
    Ok(())
}
fn assign(db: &Connection, game: i64, id: Option<i64>) -> Result<()> {
    if let Some(id) = id {
        available(db, id, Some(game))?;
    }
    if db.execute(
        "UPDATE games SET upscale_profile_id=?1 WHERE id=?2",
        params![id, game],
    )? == 0
    {
        return Err(Error::Invalid("Игра не найдена"));
    }
    Ok(())
}

impl Settings {
    pub fn upscaler_enabled(&self) -> bool {
        self.0["UpscalerEnabled"].as_bool().unwrap_or(true)
    }

    pub fn save_upscaler_enabled(&mut self, root: &Path, enabled: bool) -> Result<()> {
        self.0["UpscalerEnabled"] = serde_json::Value::Bool(enabled);
        self.save(root)
    }
}

impl Library {
    // All consumers resolve the same profile, including when a saved default is stale.
    fn resolve(&self, s: &Settings, game: Option<i64>) -> Result<Option<(i64, String)>> {
        Ok(self
            .0
            .query_row(
                "SELECT p.id,p.json FROM upscale_profiles p LEFT JOIN games g ON g.id=?1
             WHERE (?1 IS NULL OR g.id IS NOT NULL) AND (p.game_id IS NULL OR p.game_id=g.id)
             AND (p.id=g.upscale_profile_id OR p.game_id=g.id OR p.id=?2 OR p.is_builtin=1)
             ORDER BY CASE WHEN p.id=g.upscale_profile_id THEN 0 WHEN p.game_id=g.id THEN 1
               WHEN p.id=?2 THEN 2 ELSE 3 END,p.id LIMIT 1",
                params![game, s.0["DefaultProfileId"].as_i64()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }
    pub(crate) fn game_profile(&self, s: &Settings, game: i64) -> Result<Option<Value>> {
        Ok(self
            .resolve(s, Some(game))?
            .and_then(|(_, raw)| serde_json::from_str(&raw).ok()))
    }
    pub fn game_scaling(&self, s: &Settings, game: i64) -> Result<Options> {
        let (_, raw) = self
            .resolve(s, Some(game))?
            .ok_or(Error::Invalid("Нет профиля для игры"))?;
        let options: Options = serde_json::from_str(&raw)?;
        options.validate()?;
        Ok(options)
    }
    pub fn scaling(&self, s: &Settings, game: Option<i64>) -> Result<Profiles> {
        let default = self
            .resolve(s, None)?
            .ok_or(Error::Invalid("Нет встроенных профилей"))?
            .0;
        let active = self
            .resolve(s, game)?
            .ok_or(Error::Invalid("Игра не найдена"))?
            .0;
        let mut stmt=self.0.prepare(
           "SELECT p.id,p.name,p.game_id,p.is_builtin,p.json,(SELECT COUNT(*) FROM games WHERE upscale_profile_id=p.id)
            FROM upscale_profiles p WHERE game_id IS NULL OR game_id=?1 ORDER BY is_builtin DESC,game_id IS NOT NULL,p.name,p.id")?;
        let mut items = Vec::new();
        let mut rows = stmt.query([game])?;
        while let Some(row) = rows.next()? {
            let doc: Value = serde_json::from_str(&row.get::<_, String>(4)?)?;
            items.push(Item {
                id: row.get(0)?,
                name: row.get(1)?,
                game: row.get(2)?,
                builtin: row.get(3)?,
                controls: s.controls_for(&doc),
                layout: crate::overlay::Layout::from_profile(&doc),
                options: serde_json::from_value(doc)?,
                users: row.get(5)?,
            });
        }
        let assigned = self
            .0
            .query_row(
                "SELECT upscale_profile_id FROM games WHERE id=?1",
                [game],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(Profiles {
            enabled: s.upscaler_enabled(),
            items,
            default,
            active,
            assigned,
        })
    }
    pub fn assign_scaling(&mut self, game: i64, id: Option<i64>) -> Result<()> {
        let tx = self.0.transaction()?;
        assign(&tx, game, id)?;
        tx.commit()?;
        Ok(())
    }
    pub fn set_default_scaling(
        &self,
        s: &mut Settings,
        root: &Path,
        id: Option<i64>,
    ) -> Result<()> {
        if let Some(id) = id {
            available(&self.0, id, None)?;
        }
        s.0["DefaultProfileId"] = json!(id);
        s.save(root)
    }
    pub fn save_scaling(
        &mut self,
        source: i64,
        options: &Options,
        dest: Destination,
    ) -> Result<i64> {
        self.store_scaling(source, options, dest, None)
    }

    pub fn save_live_scaling(
        &mut self,
        source: i64,
        game: i64,
        options: &Options,
        layout: crate::overlay::Layout,
    ) -> Result<i64> {
        self.store_scaling(
            source,
            options,
            Destination::Individual { game },
            Some(layout),
        )
    }

    fn store_scaling(
        &mut self,
        source: i64,
        options: &Options,
        dest: Destination,
        layout: Option<crate::overlay::Layout>,
    ) -> Result<i64> {
        options.validate()?;
        let tx = self.0.transaction()?;
        let mut id = source;
        let mut create = None;
        let mut owner = None;
        let mut base = source;
        match dest {
            Destination::Edit => {}
            Destination::Copy { name } => {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 128 {
                    return Err(Error::Invalid("Введите название до 128 символов"));
                }
                create = Some(name.to_string());
            }
            Destination::Individual { game } => {
                available(&tx, source, Some(game))?;
                owner = Some(game);
                if let Some(local) = tx
                    .query_row(
                        "SELECT id FROM upscale_profiles WHERE game_id=?1 ORDER BY id LIMIT 1",
                        [game],
                        |r| r.get(0),
                    )
                    .optional()?
                {
                    id = local;
                    base = local;
                } else {
                    create = Some(tx.query_row(
                        "SELECT 'Профиль: ' || title FROM games WHERE id=?1",
                        [game],
                        |r| r.get(0),
                    )?);
                }
            }
        }
        let raw: String = tx.query_row(
            "SELECT json FROM upscale_profiles WHERE id=?1",
            [base],
            |r| r.get(0),
        )?;
        let mut doc: Value = serde_json::from_str(&raw)?;
        let target = doc
            .as_object_mut()
            .ok_or(Error::Invalid("Повреждён профиль масштабирования"))?;
        if let Value::Object(fields) = serde_json::to_value(options)? {
            target.extend(fields);
        }
        if let Some(layout) = layout {
            use crate::overlay::Placement;
            if !(0.0..=1.0).contains(&layout.x)
                || !(0.0..=1.0).contains(&layout.y)
                || !(0.65..=2.0).contains(&layout.scale)
                || !(0.2..=1.0).contains(&layout.opacity)
            {
                return Err(Error::Invalid("Проверьте положение панели"));
            }
            target.insert(
                "OverlayPosition".into(),
                json!(match layout.placement {
                    Placement::TopCenter => "TopCenter",
                    Placement::TopLeft => "TopLeft",
                    Placement::TopRight => "TopRight",
                    Placement::BottomCenter => "BottomCenter",
                    Placement::Custom => "Custom",
                }),
            );
            let (x, y) = if layout.placement == Placement::Custom {
                (layout.x, layout.y)
            } else {
                (-1., -1.)
            };
            target.insert("OverlayX".into(), json!(x));
            target.insert("OverlayY".into(), json!(y));
            target.insert("OverlayScale".into(), json!(layout.scale));
            target.insert("OverlayOpacity".into(), json!(layout.opacity));
        }
        if let Some(name) = create {
            tx.execute(
                "INSERT INTO upscale_profiles(name,game_id,json) VALUES(?1,?2,?3)",
                params![name, owner, doc.to_string()],
            )?;
            id = tx.last_insert_rowid();
        } else {
            tx.execute(
                "UPDATE upscale_profiles SET json=?1 WHERE id=?2",
                params![doc.to_string(), id],
            )?;
        }
        if let Some(game) = owner {
            assign(&tx, game, Some(id))?;
        }
        tx.commit()?;
        Ok(id)
    }
    pub fn delete_scaling(&mut self, s: &mut Settings, root: &Path, id: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        if tx.execute(
            "DELETE FROM upscale_profiles WHERE id=?1 AND is_builtin=0",
            [id],
        )? != 1
        {
            return Err(Error::Invalid("Нельзя удалить этот профиль"));
        }
        tx.execute(
            "UPDATE games SET upscale_profile_id=NULL WHERE upscale_profile_id=?1",
            [id],
        )?;
        if s.0["DefaultProfileId"].as_i64() == Some(id) {
            s.0["DefaultProfileId"] = Value::Null;
            return s.commit_with(root, tx);
        }
        tx.commit()?;
        Ok(())
    }
}
