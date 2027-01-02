//! ReleaseInfo compatibility. Only the edition chosen for a game is written.
use crate::{Error, Library, Result, vndb::check_id};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Edition {
    pub id: String,
    pub title: String,
    pub rtype: Option<String>,
    pub languages: Vec<String>,
    pub mtl: bool,
    pub official: bool,
    pub patch: bool,
    pub freeware: bool,
    pub released: Option<String>,
    pub platforms: Vec<String>,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    pub min_age: Option<i32>,
}

pub(crate) fn valid(id: &str) -> bool {
    id.strip_prefix('r').is_some_and(|s| {
        s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<i32>().is_ok_and(|n| n > 0)
    })
}
pub fn page_query(id: &str, page: u8) -> Result<Value> {
    check_id(id)?;
    if !(1..=3).contains(&page) {
        return Err(Error::Invalid("Недопустимый номер страницы"));
    }
    Ok(json!({
        "filters":["vn","=",["id","=",id]],
        "fields":"id,title,alttitle,released,minage,official,patch,freeware,platforms,languages.lang,languages.mtl,vns.id,vns.rtype,producers.name,producers.developer,producers.publisher",
        "sort":"released","results":100,"page":page
    }))
}
fn add(names: &mut Vec<String>, value: &Value) {
    if let Some(s) = value.as_str().map(str::trim).filter(|s| !s.is_empty())
        && !names.iter().any(|name| name == s)
    {
        names.push(s.to_owned());
    }
}

pub fn parse(vn: &str, doc: &Value) -> Result<(Vec<Edition>, bool)> {
    check_id(vn)?;
    let rows = doc["results"]
        .as_array()
        .ok_or(Error::Invalid("Не удалось прочитать список изданий"))?;
    let mut list = Vec::new();
    for row in rows.iter().take(100) {
        let Some(id) = row["id"].as_str().filter(|s| valid(s)) else {
            continue;
        };
        let Some(link) = row["vns"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["id"] == vn)
        else {
            continue;
        };
        let mut item = Edition {
            id: id.into(),
            title: row["title"].as_str().unwrap_or(id).to_owned(),
            rtype: link["rtype"].as_str().map(str::to_owned),
            released: row["released"].as_str().map(str::to_owned),
            min_age: row["minage"]
                .as_i64()
                .filter(|v| (0..=99).contains(v))
                .map(|n| n as i32),
            official: row["official"].as_bool().unwrap_or(true),
            patch: row["patch"] == true,
            freeware: row["freeware"] == true,
            ..Default::default()
        };
        for l in row["languages"].as_array().into_iter().flatten() {
            add(&mut item.languages, &l["lang"]);
            item.mtl |= l["mtl"] == true;
        }
        for p in row["platforms"].as_array().into_iter().flatten() {
            add(&mut item.platforms, p);
        }
        for p in row["producers"].as_array().into_iter().flatten() {
            if p["publisher"] == true {
                add(&mut item.publishers, &p["name"]);
            }
            if p["developer"] == true {
                add(&mut item.developers, &p["name"]);
            }
        }
        list.push(item);
    }
    Ok((list, doc["more"] == true))
}

pub fn fetch(
    vn: &str,
    mut post: impl FnMut(&Value) -> Result<Value>,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Edition>> {
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for page in 1..=3 {
        if cancelled() {
            return Err(Error::Invalid("Запрос отменён"));
        }
        let (rows, more) = parse(vn, &post(&page_query(vn, page)?)?)?;
        list.extend(rows.into_iter().filter(|row| seen.insert(row.id.clone())));
        if !more {
            break;
        }
    }
    Ok(list)
}

impl Library {
    pub fn edition_link(&self, game: i64, vn: &str, expected: &str) -> Result<String> {
        let selected = self
            .edition(game, vn)?
            .filter(|row| row.id == expected && !row.id.starts_with("r0"))
            .ok_or(Error::Invalid(
                "Привязка игры изменилась. Выберите издание заново.",
            ))?;
        Ok(format!("https://vndb.org/{}", selected.id))
    }

    pub fn edition(&self, game: i64, vn: &str) -> Result<Option<Edition>> {
        check_id(vn)?;
        let raw: Option<String> = self.0.query_row(
            "SELECT release_info FROM games WHERE id=?1 AND vndb_id=?2",
            params![game, vn],
            |r| r.get(0),
        )?;
        Ok(raw
            .and_then(|s| serde_json::from_str::<Edition>(&s).ok())
            .filter(|row| valid(&row.id)))
    }
    pub fn set_edition(&mut self, game: i64, vn: &str, item: Option<&Edition>) -> Result<()> {
        check_id(vn)?;
        if item.is_some_and(|row| !valid(&row.id)) {
            return Err(Error::Invalid("Недопустимое издание"));
        }
        let json = item.map(serde_json::to_string).transpose()?;
        if self.0.execute(
            "UPDATE games SET release_info=?3 WHERE id=?1 AND vndb_id=?2",
            params![game, vn, json],
        )? != 1
        {
            return Err(Error::Invalid(
                "Привязка игры изменилась. Выберите издание заново.",
            ));
        }
        Ok(())
    }
}
