//! Public activity is built from a whitelist of fields. A restored profile
//! cannot turn on status sharing without a matching local permission.
use crate::{
    ArtKind, Error, Library, Result, Settings, artwork::cdn_url, backup::linked, settings::replace,
    vndb::check_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};
pub const DEFAULT_ID: &str = "1586829481941925930";
const GRANT: &str = "discord-local.json";
const ICON: &str = "https://raw.githubusercontent.com/rm4sk/fluo/main/Fluo.App/Assets/fluo.png";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Prefs {
    pub enabled: bool,
    pub mode: String,
    pub application_id: String,
    pub title: bool,
    pub cover: bool,
    pub button: bool,
    pub chars: bool,
    pub hide_sensitive: bool,
}
impl Prefs {
    pub fn application(&self) -> &str {
        if self.application_id.is_empty() {
            DEFAULT_ID
        } else {
            &self.application_id
        }
    }
    fn validate(&self) -> Result<()> {
        if !matches!(self.mode.as_str(), "All" | "InGame") {
            return Err(Error::Invalid("Выберите режим Discord"));
        }
        let id = self.application();
        if !(15..=20).contains(&id.len())
            || id.starts_with('0')
            || !id.bytes().all(|b| b.is_ascii_digit())
            || id.parse::<u64>().is_err()
        {
            return Err(Error::Invalid(
                "Укажите числовой Discord Application ID или оставьте поле пустым",
            ));
        }
        Ok(())
    }
}
impl Settings {
    pub fn discord_prefs(&self, root: &Path) -> Prefs {
        let val = |key: &str| self.0[key].as_bool().unwrap_or(true);
        let mut p = Prefs {
            enabled: self.0["DiscordRpcEnabled"] == true,
            mode: if self.0["DiscordRpcMode"] == "All" {
                "All"
            } else {
                "InGame"
            }
            .into(),
            application_id: self.0["DiscordClientId"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .into(),
            title: val("DiscordShowGameTitle"),
            cover: val("DiscordShowCover"),
            button: val("DiscordShowVndbButton"),
            chars: val("DiscordShowCharsRead"),
            hide_sensitive: val("DiscordHideNsfw"),
        };
        let path = root.join(GRANT);
        if p.validate().is_err()
            || !path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= 4096)
            || !linked(&path).is_ok_and(|b| !b)
            || fs::read(path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Prefs>(&b).ok())
                .as_ref()
                != Some(&p)
        {
            p.enabled = false;
        }
        p
    }
    pub fn save_discord(&mut self, root: &Path, p: &Prefs) -> Result<()> {
        p.validate()?;
        replace(root, GRANT, b"null")?;
        self.0["DiscordRpcEnabled"] = json!(p.enabled);
        self.0["DiscordRpcMode"] = json!(p.mode);
        self.0["DiscordClientId"] =
            json!((!p.application_id.is_empty()).then_some(&p.application_id));
        self.0["DiscordShowGameTitle"] = json!(p.title);
        self.0["DiscordShowCover"] = json!(p.cover);
        self.0["DiscordShowVndbButton"] = json!(p.button);
        self.0["DiscordShowCharsRead"] = json!(p.chars);
        self.0["DiscordHideNsfw"] = json!(p.hide_sensitive);
        self.save(root)?;
        if p.enabled {
            replace(root, GRANT, &serde_json::to_vec(p)?)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Play {
    pub game: i64,
    pub seconds: i64,
    pub chars: i64,
    pub paused: bool,
}
pub struct Game {
    id: i64,
    title: String,
    hidden: bool,
    pub sensitive: bool,
    vn: Option<String>,
    cover: Option<String>,
}
impl Library {
    pub fn discord_game(&self, id: i64) -> Result<Game> {
        let row=self.0.query_row("SELECT g.title,g.hidden,g.vndb_id,m.json,g.release_info FROM games g LEFT JOIN vn_meta m ON m.vndb_id=g.vndb_id WHERE g.id=?1",[id],|r|{
            Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?))
        })?;
        let (title, hidden, vn, meta, edition) = row;
        let meta: Value = serde_json::from_str(meta.as_deref().unwrap_or("null"))?;
        let edition: Value = serde_json::from_str(edition.as_deref().unwrap_or("null"))?;
        let sensitive = meta["ImageSexual"].as_f64().is_some_and(|s| s >= 1.)
            || meta["AgeRating"].as_f64().is_some_and(|s| s >= 18.)
            || edition["MinAge"].as_f64().is_some_and(|s| s >= 18.)
            || meta["Tags"].as_array().is_some_and(|tags| {
                tags.iter().any(|t| {
                    t["Category"] == "ero" && t["Rating"].as_f64().is_some_and(|v| v >= 2.)
                })
            });
        let vn = vn.filter(|id| check_id(id).is_ok());
        let cover = meta["ImageUrl"]
            .as_str()
            .filter(|url| {
                vn.is_some()
                    && meta["VndbId"].as_str() == vn.as_deref()
                    && cdn_url(url, ArtKind::Cover)
            })
            .map(str::to_owned);
        Ok(Game {
            id,
            title,
            hidden,
            sensitive,
            vn,
            cover,
        })
    }
}
fn compact(title: &str) -> String {
    let mut result = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if result.chars().count() > 120 {
        result = result.chars().take(119).collect();
        result.push('…')
    }
    result
}
fn number(n: i64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}')
        }
        out.push(c)
    }
    out
}

pub fn activity(p: &Prefs, play: Option<&Play>, game: Option<&Game>, now: i64) -> Option<Value> {
    if !p.enabled {
        return None;
    }
    let Some(play) = play else {
        return (p.mode == "All").then(|| {
            json!({"type":0,"details":"В библиотеке","state":"Выбирает визуальную новеллу",
            "assets":{"large_image":ICON,"large_text":"Fluo — Visual Novel Library"}})
        });
    };
    let game = game.filter(|g| !g.hidden && g.id == play.game)?;
    let private = game.sensitive && p.hide_sensitive;
    let reveal = p.title && !private;
    let title = if reveal {
        compact(&game.title)
    } else {
        "Визуальная новелла".into()
    };
    let state = if p.chars && !private && play.chars > 0 {
        let mut s = format!("Прочитано {} симв.", number(play.chars));
        if play.seconds > 0 {
            let rate = (play.chars as f64 * 3600. / play.seconds as f64).round_ties_even() as i64;
            if rate > 0 {
                s += &format!(" · {} симв/ч", number(rate))
            }
        }
        s
    } else if play.paused {
        "На паузе · через Fluo".into()
    } else {
        "Читает через Fluo".into()
    };
    let mut value = json!({"type":0,"name":title,"details":title,"state":state,
        "timestamps":{"start":now.saturating_sub(play.seconds.max(0))},
        "assets":{"large_image":ICON,"large_text":"Fluo"}});
    if reveal
        && p.cover
        && let Some(url) = &game.cover
    {
        value["assets"] =
            json!({"large_image":url,"large_text":title,"small_image":ICON,"small_text":"Fluo"});
    }
    if reveal
        && p.button
        && let Some(vn) = &game.vn
    {
        value["buttons"] =
            json!([{"label":"Открыть в VNDB","url":format!("https://vndb.org/{vn}")}]);
    }
    Some(value)
}
