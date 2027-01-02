use crate::{Error, Library, Result, Settings};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
pub struct GameEdit {
    // Omitted fields leave existing names and genre JSON untouched.
    pub title: Option<String>,
    pub translator: Option<String>,
    pub genres: Option<Vec<String>>,
    pub status: i64,
    pub favorite: bool,
    pub hidden: bool,
    pub notes: String,
    pub review: String,
    pub rating: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change<T> {
    before: T,
    after: T,
}

/// Only fields explicitly edited by the user go over IPC.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamePatch {
    title: Option<Change<String>>,
    translator: Option<Change<String>>,
    genres: Option<Change<Vec<String>>>,
    status: Option<Change<i64>>,
    favorite: Option<Change<bool>>,
    hidden: Option<Change<bool>>,
    notes: Option<Change<String>>,
    review: Option<Change<String>>,
    rating: Option<Change<Option<f64>>>,
}

fn matches_edit<T: PartialEq>(change: &Option<Change<T>>, current: T) -> bool {
    change
        .as_ref()
        .is_none_or(|c| c.before == current || c.after == current)
}

impl GamePatch {
    fn compatible(&self, db: &rusqlite::Connection, id: i64) -> Result<bool> {
        use rusqlite::OptionalExtension;
        db.query_row(
            "SELECT title,COALESCE(translator,''),custom_genres,status,favorite,hidden,
             COALESCE(notes,''),COALESCE(user_review,''),user_rating FROM games WHERE id=?1",
            [id],
            |row| {
                let genres = row
                    .get::<_, Option<String>>(2)?
                    .and_then(|value| serde_json::from_str::<Vec<String>>(&value).ok())
                    .unwrap_or_default();
                Ok(matches_edit(&self.title, row.get(0)?)
                    && matches_edit(&self.translator, row.get(1)?)
                    && matches_edit(&self.genres, genres)
                    && matches_edit(&self.status, row.get(3)?)
                    && matches_edit(&self.favorite, row.get(4)?)
                    && matches_edit(&self.hidden, row.get(5)?)
                    && matches_edit(&self.notes, row.get(6)?)
                    && matches_edit(&self.review, row.get(7)?)
                    && matches_edit(&self.rating, row.get(8)?))
            },
        )
        .optional()?
        .ok_or(Error::Invalid("Игра не найдена"))
    }
}

struct Fields<'a> {
    title: Option<&'a str>,
    translator: Option<&'a str>,
    genres: Option<&'a [String]>,
    status: Option<i64>,
    favorite: Option<bool>,
    hidden: Option<bool>,
    notes: Option<&'a str>,
    review: Option<&'a str>,
    // Outer None keeps the original value. Some(None) clears it.
    rating: Option<Option<f64>>,
}

/// Context actions change one field without saving a potentially stale editor draft.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickChange {
    Favorite(bool),
    Hidden(bool),
    Status(i64),
}

impl Library {
    pub fn change_game(&mut self, id: i64, action: QuickChange) -> Result<()> {
        let (sql, value) = match action {
            QuickChange::Favorite(v) => ("UPDATE games SET favorite=?2 WHERE id=?1", i64::from(v)),
            QuickChange::Hidden(v) => ("UPDATE games SET hidden=?2 WHERE id=?1", i64::from(v)),
            QuickChange::Status(v @ 0..=5) => ("UPDATE games SET status=?2 WHERE id=?1", v),
            QuickChange::Status(_) => return Err(Error::Invalid("Неизвестный статус игры")),
        };
        if self.0.execute(sql, [id, value])? != 1 {
            return Err(Error::Invalid("Игра не найдена"));
        }
        Ok(())
    }

    pub fn edit_game(&mut self, id: i64, edit: &GameEdit) -> Result<()> {
        Fields {
            title: edit.title.as_deref(),
            translator: edit.translator.as_deref(),
            genres: edit.genres.as_deref(),
            status: Some(edit.status),
            favorite: Some(edit.favorite),
            hidden: Some(edit.hidden),
            notes: Some(&edit.notes),
            review: Some(&edit.review),
            rating: Some(edit.rating),
        }
        .write(&self.0, id)
    }

    /// Check only changed fields while holding the SQLite writer lock.
    /// On conflict return false without saving any part of the draft.
    pub fn patch_game(&mut self, id: i64, edit: &GamePatch) -> Result<bool> {
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !edit.compatible(&tx, id)? {
            return Ok(false);
        }
        Fields {
            title: edit.title.as_ref().map(|c| c.after.as_str()),
            translator: edit.translator.as_ref().map(|c| c.after.as_str()),
            genres: edit.genres.as_ref().map(|c| c.after.as_slice()),
            status: edit.status.as_ref().map(|c| c.after),
            favorite: edit.favorite.as_ref().map(|c| c.after),
            hidden: edit.hidden.as_ref().map(|c| c.after),
            notes: edit.notes.as_ref().map(|c| c.after.as_str()),
            review: edit.review.as_ref().map(|c| c.after.as_str()),
            rating: edit.rating.as_ref().map(|c| c.after),
        }
        .write(&tx, id)?;
        tx.commit()?;
        Ok(true)
    }
}

impl Fields<'_> {
    fn write(self, db: &rusqlite::Connection, id: i64) -> Result<()> {
        if self.status.is_some_and(|s| !(0..=5).contains(&s)) {
            return Err(Error::Invalid("Неизвестный статус игры"));
        }
        let rating = self.rating.flatten().map(|r| (r * 10.).round() / 10.);
        if rating.is_some_and(|r| !(1.0..=10.0).contains(&r)) {
            return Err(Error::Invalid("Оценка должна быть от 1 до 10"));
        }
        let title = self.title.map(str::trim);
        if title == Some("") {
            return Err(Error::Invalid("Введите название игры"));
        }
        let translator = self.translator.map(str::trim);
        let genres = self.genres.map(|names| {
            let mut seen = std::collections::HashSet::new();
            let unique: Vec<_> = names
                .iter()
                .map(|name| name.trim())
                .filter(|name| !name.is_empty() && seen.insert(name.to_lowercase()))
                .collect();
            json!(unique).to_string()
        });
        let review = self.review.map(str::trim);
        let rows = db.execute(
            "UPDATE games SET status=COALESCE(?2,status),favorite=COALESCE(?3,favorite),
             notes=COALESCE(?4,notes),hidden=COALESCE(?5,hidden),
             user_review=CASE WHEN ?6 IS NULL THEN user_review ELSE NULLIF(?6,'') END,
             user_rating=CASE WHEN ?11 THEN ?7 ELSE user_rating END,
             title=COALESCE(?8,title),translator=CASE WHEN ?9 IS NULL THEN translator ELSE NULLIF(?9,'') END,
             custom_genres=COALESCE(?10,custom_genres) WHERE id=?1",
            params![id, self.status, self.favorite, self.notes, self.hidden, review, rating, title, translator, genres,self.rating.is_some()],
        )?;
        if rows != 1 {
            return Err(Error::Invalid("Игра не найдена"));
        }
        Ok(())
    }
}

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
pub enum SortKey {
    #[default]
    Title,
    Playtime,
    Added,
    LastPlayed,
    VndbRating,
    UserRating,
    Year,
}

#[derive(Serialize, Deserialize)]
pub struct LibraryOptions {
    pub sort: SortKey,
    pub descending: bool,
    pub show_hidden: bool,
    #[serde(default)]
    pub categories: BTreeMap<String, bool>,
    pub split_filters: bool,
    pub show_ero_tags: bool,
    pub hide_spoiler_tags: bool,
    pub detect_steam: bool,
    pub compact: bool,
    pub grid: bool,
    pub width: f64,
    pub blur: bool,
}

impl Settings {
    pub(crate) fn detect_steam(&self) -> bool {
        self.0["SteamDetectVn"] != false
    }

    pub fn library_options(&self) -> LibraryOptions {
        LibraryOptions {
            categories: self.0["SidebarCategoryVisibility"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(key, value)| value.as_bool().map(|visible| (key.clone(), visible)))
                .collect(),
            sort: serde_json::from_value(self.0["SortBy"].clone()).unwrap_or_default(),
            descending: self.0["SortDescending"].as_bool().unwrap_or_default(),
            split_filters: self.0["SplitFilterPanels"].as_bool().unwrap_or(true),
            hide_spoiler_tags: self.0["HideSpoilerTags"] != false,
            detect_steam: self.detect_steam(),
            show_ero_tags: self.0["ShowEroTags"].as_bool().unwrap_or_default(),
            show_hidden: self.0["ShowHiddenGames"].as_bool().unwrap_or_default(),
            grid: self.0["ViewMode"].as_str() != Some("List"),
            width: self.0["CoverWidth"]
                .as_f64()
                .unwrap_or(180.)
                .clamp(120., 320.),
            blur: self.0["BlurNsfwCovers"].as_bool().unwrap_or(true),
            compact: self.0["CompactTopNav"].as_bool().unwrap_or_default(),
        }
    }

    pub fn set_library_options(&mut self, options: &LibraryOptions) {
        self.0["SortBy"] = json!(options.sort);
        self.0["SortDescending"] = json!(options.descending);
        self.0["SplitFilterPanels"] = json!(options.split_filters);
        self.0["HideSpoilerTags"] = json!(options.hide_spoiler_tags);
        self.0["SteamDetectVn"] = json!(options.detect_steam);
        self.0["ShowEroTags"] = json!(options.show_ero_tags);
        self.0["SidebarCategoryVisibility"] = json!(options.categories);
        self.0["ShowHiddenGames"] = json!(options.show_hidden);
        self.0["CompactTopNav"] = json!(options.compact);
        self.0["ViewMode"] = json!(if options.grid { "Grid" } else { "List" });
        self.0["CoverWidth"] = json!(options.width.clamp(120., 320.));
        self.0["BlurNsfwCovers"] = json!(options.blur);
    }
}

#[derive(Default, PartialEq, Serialize)]
pub struct Metadata {
    pub manual_translator: Option<String>,
    pub custom_genres: Vec<String>,
    pub search: Vec<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub developers: Vec<String>,
    pub translators: Vec<String>,
    pub sensitive: bool,
    pub released: Option<String>,
    pub rating: Option<f64>,
}

pub(crate) fn strings<'a>(object: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    object[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

pub(crate) fn genres(cached: &Value, custom_genres: Option<String>) -> (Vec<String>, Vec<String>) {
    let mut genres: Vec<_> = strings(cached, "Genres").map(str::to_owned).collect();
    let custom_genres = custom_genres
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default();
    for name in &custom_genres {
        if !name.trim().is_empty()
            && !genres
                .iter()
                .any(|g| g.to_lowercase() == name.to_lowercase())
        {
            genres.push(name.clone());
        }
    }
    (genres, custom_genres)
}

impl Metadata {
    pub(crate) fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    // Only send search/sort fields to the webview. A stale VNDB cache is optional.
    pub(crate) fn read(
        json: Option<String>,
        translator: Option<String>,
        release: Option<String>,
        custom_genres: Option<String>,
        show_ero_tags: bool,
    ) -> Self {
        let cached: Value = json
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut names = vec![];
        for title in [&cached["Title"], &cached["AltTitle"]]
            .into_iter()
            .filter_map(Value::as_str)
        {
            names.push(title);
        }
        for item in cached["Titles"].as_array().into_iter().flatten() {
            names.extend(
                [item["Title"].as_str(), item["Latin"].as_str()]
                    .into_iter()
                    .flatten(),
            );
        }
        names.extend(strings(&cached, "Aliases"));
        let developers: Vec<_> = strings(&cached, "Developers").map(str::to_owned).collect();
        let mut translators = vec![];
        if let Some(t) = translator.as_ref().filter(|s| !s.trim().is_empty()) {
            translators.extend(
                t.split([',', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            );
        } else if let Some(info) = release.and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
            translators.extend(strings(&info, "Publishers").map(str::to_owned));
        }
        let (genres, custom_genres) = genres(&cached, custom_genres);
        let tags = cached["Tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["Spoiler"].is_null() || t["Spoiler"].as_i64() == Some(0))
            .filter(|t| t["Rating"].as_f64().is_some_and(|x| x >= 1.0))
            .filter(|t| show_ero_tags || t["Category"] != "ero")
            .filter_map(|t| t["Name"].as_str())
            .filter(|name| !name.trim().is_empty())
            .map(str::to_owned)
            .collect();
        let search = names
            .into_iter()
            .map(str::to_owned)
            .chain(developers.iter().chain(&translators).cloned())
            .collect();
        Self {
            custom_genres,
            manual_translator: translator,
            genres,
            tags,
            developers,
            translators,
            search,
            sensitive: cached["ImageSexual"].as_f64().is_some_and(|v| v >= 1.),
            released: cached["Released"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            rating: cached["Rating"].as_f64(),
        }
    }
}
