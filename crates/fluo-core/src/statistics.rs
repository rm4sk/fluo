mod activity;

use crate::{
    Library, Result, Settings,
    catalog::{genres, strings},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct StatsOptions {
    pub include_hidden: bool,
    pub months: i64,
    pub top_genres: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsChange {
    IncludeHidden(bool),
    Months(i64),
    TopGenres(i64),
}

impl Settings {
    // StatsViewModel reads a wider range than SettingsViewModel allows the user to enter.
    pub fn stats_options(&self) -> StatsOptions {
        StatsOptions {
            include_hidden: self.0["StatsIncludeHidden"].as_bool().unwrap_or(false),
            months: self.0["StatsMonths"].as_i64().unwrap_or(12).clamp(1, 60),
            top_genres: self.0["StatsTopGenres"].as_i64().unwrap_or(10).clamp(3, 50),
        }
    }

    pub fn change_stats(&mut self, change: StatsChange) {
        match change {
            StatsChange::IncludeHidden(value) => self.0["StatsIncludeHidden"] = json!(value),
            StatsChange::Months(value) => self.0["StatsMonths"] = json!(value.clamp(3, 36)),
            StatsChange::TopGenres(value) => self.0["StatsTopGenres"] = json!(value.clamp(3, 30)),
        }
    }
}

type Series = Vec<(String, u64)>;

#[derive(Default, Serialize)]
pub struct Statistics {
    activity: activity::Activity,
    pub games: u64,
    pub seconds: u64,
    pub played: u64,
    pub linked: u64,
    pub screenshots: u64,
    pub average_rating: Option<f64>,
    pub rated: u64,
    pub by_status: [u64; 6],
    pub ratings: [u64; 10],
    pub years: BTreeMap<i32, u64>,
    pub top_games: Vec<(i64, u64)>,
    pub genres: Series,
    pub genre_seconds: Series,
    pub developers: Series,
    pub tags: Series,
}

#[derive(Default)]
struct Counts(BTreeMap<String, u64>);

impl Counts {
    fn add(&mut self, key: &str, value: u64) {
        if key.trim().is_empty() {
            return;
        }
        let entry = self.0.entry(key.to_owned()).or_default();
        *entry = entry.saturating_add(value);
    }

    fn top(self, n: usize) -> Series {
        let mut rows: Series = self.0.into_iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));
        rows.truncate(n);
        rows
    }
}

impl Library {
    /// Query only on demand. The tag rules here are stricter than the library filters.
    /// No path stored in an imported database is opened to build this report.
    pub fn statistics(&self, options: &StatsOptions) -> Result<Statistics> {
        let db = self.0.unchecked_transaction()?;
        let mut summary = Self::game_summary(&db, options)?;
        summary.activity = activity::load(&db, options)?;
        db.commit()?;
        Ok(summary)
    }

    fn game_summary(db: &rusqlite::Connection, options: &StatsOptions) -> Result<Statistics> {
        let mut query = db.prepare(
            "SELECT g.id, g.status, g.total_seconds, g.user_rating, g.vndb_id IS NOT NULL,
                    g.custom_genres, v.json,
                    (SELECT COUNT(*) FROM screenshots AS s WHERE s.game_id=g.id)
             FROM games AS g LEFT JOIN vn_meta AS v ON v.vndb_id=g.vndb_id
             WHERE ?1 OR g.hidden=0 ORDER BY g.title,g.id",
        )?;
        let mut rows = query.query([options.include_hidden])?;
        let mut summary = Statistics::default();
        let mut by_genre = Counts::default();
        let mut played_genre = Counts::default();
        let mut tags = Counts::default();
        let mut developers = Counts::default();
        let mut ratings_sum = 0.0;
        while let Some(row) = rows.next()? {
            summary.games += 1;
            let status = row.get::<_, i64>(1)?;
            if let Some(count) = summary.by_status.get_mut(status as usize) {
                *count += 1;
            }
            let seconds = row.get::<_, i64>(2)?.max(0) as u64;
            if seconds > 0 {
                summary.played += 1;
                summary.seconds = summary.seconds.saturating_add(seconds);
                summary.top_games.push((row.get(0)?, seconds));
            }
            if let Some(rating) = row.get::<_, Option<f64>>(3)?.filter(|r| r.is_finite()) {
                ratings_sum += rating;
                summary.rated += 1;
                if (1.0..11.0).contains(&rating) {
                    summary.ratings[rating as usize - 1] += 1;
                }
            }
            summary.linked += u64::from(row.get::<_, bool>(4)?);
            summary.screenshots += row.get::<_, i64>(7)? as u64;
            let cached: Value = row
                .get::<_, Option<String>>(6)?
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            if let Some(year) = cached["Released"]
                .as_str()
                .and_then(|s| s.get(..4))
                .and_then(|s| s.parse::<i32>().ok())
            {
                *summary.years.entry(year).or_default() += 1;
            }
            for name in genres(&cached, row.get(5)?).0 {
                by_genre.add(&name, 1);
                if seconds > 0 {
                    played_genre.add(&name, seconds);
                }
            }
            for name in strings(&cached, "Developers") {
                developers.add(name, 1);
            }
            for tag in cached["Tags"].as_array().into_iter().flatten() {
                if (tag.get("Category").is_none() || tag["Category"] == "cont")
                    && (tag.get("Spoiler").is_none() || tag["Spoiler"] == 0)
                    && tag["Rating"].as_f64().is_some_and(|v| v >= 1.5)
                    && let Some(name) = tag["Name"].as_str()
                {
                    tags.add(name, 1);
                }
            }
        }
        if summary.rated > 0 {
            summary.average_rating =
                Some((ratings_sum / summary.rated as f64 * 10.).round_ties_even() / 10.);
        }
        summary.top_games.sort_by_key(|r| std::cmp::Reverse(r.1));
        summary.top_games.truncate(10);
        let limit = options.top_genres.clamp(3, 50) as usize;
        summary.genres = by_genre.top(limit);
        summary.genre_seconds = played_genre.top(limit);
        summary.tags = tags.top(15);
        summary.developers = developers.top(10);
        Ok(summary)
    }
}
