//! VNDB queries, account state and v1.7.1 metadata. Transport lives in the desktop app.
pub mod account;
pub mod characters;
pub mod maintenance;
pub mod sync;
use crate::{Error, Library, Result, catalog::strings};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const BAD_ID: &str = "Проверьте идентификатор VNDB";
const BAD_RESPONSE: &str = "Не удалось прочитать ответ VNDB";
const STALE: &str = "Привязка игры изменилась. Откройте карточку заново.";
const SEARCH: &str = "id,title,alttitle,titles.title,titles.latin,titles.lang,titles.main,aliases,released,rating,votecount,developers.name";
const DETAILS: &str = "description,length,length_minutes,languages,olang,platforms,image.url,image.sexual,screenshots.url,screenshots.thumbnail,screenshots.sexual,screenshots.violence,tags.id,tags.name,tags.category,tags.rating,tags.spoiler";

#[derive(Serialize)]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub alt: Option<String>,
    pub released: Option<String>,
    pub developers: Vec<String>,
    pub rating: Option<f64>,
    pub cached: bool,
}

fn by_id(s: &str) -> Result<Option<String>> {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:https?://)?(?:www\.)?vndb\.org/v|v)?([0-9]+)/?$").unwrap()
    });
    let Some(captures) = ID.captures(s.trim()) else {
        return Ok(None);
    };
    let n = captures[1]
        .parse::<i32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(Error::Invalid(BAD_ID))?;
    Ok(Some(format!("v{n}")))
}

pub fn check_id(id: &str) -> Result<()> {
    if by_id(id)?.as_deref() != Some(id) {
        return Err(Error::Invalid(BAD_ID));
    }
    Ok(())
}

pub fn search_query(text: &str) -> Result<Value> {
    let s = text.trim();
    if let Some(id) = by_id(s)? {
        return Ok(json!({"filters":["id","=",id],"fields":SEARCH,"results":1}));
    }
    if s.is_empty()
        || s.chars().count() > 250
        || s.contains('\\')
        || s.contains(":/")
        || s.starts_with('/')
        || s.chars().any(char::is_control)
    {
        return Err(Error::Invalid(
            "Введите название игры, номер или ссылку на vndb.org",
        ));
    }
    Ok(json!({"filters":["search","=",s],"fields":SEARCH,"results":20,"sort":"searchrank"}))
}
pub fn details_query(id: &str) -> Result<Value> {
    check_id(id)?;
    Ok(json!({"filters":["id","=",id],"fields":format!("{SEARCH},{DETAILS}"),"results":1}))
}
pub fn releases_query(id: &str) -> Result<Value> {
    check_id(id)?;
    Ok(
        json!({"filters":["vn","=",["id","=",id]],"fields":"minage,official,producers.name,producers.developer,producers.publisher","results":100}),
    )
}

fn text<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn array<'a>(item: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    item[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v.is_object())
}
fn results(doc: &Value) -> Result<&Vec<Value>> {
    doc["results"]
        .as_array()
        .ok_or(Error::Invalid(BAD_RESPONSE))
}

fn candidate(row: &Value, cached: bool) -> Option<Candidate> {
    let id = text(row, if cached { "VndbId" } else { "id" })?;
    check_id(id).ok()?;
    let title = text(row, if cached { "Title" } else { "title" })?;
    let (alt, released, rating) = if cached {
        ("AltTitle", "Released", "Rating")
    } else {
        ("alttitle", "released", "rating")
    };
    Some(Candidate {
        id: id.into(),
        title: title.into(),
        alt: text(row, alt).map(str::to_owned),
        released: text(row, released).map(str::to_owned),
        rating: row[rating].as_f64().filter(|v| (0.0..=100.0).contains(v)),
        developers: if cached {
            strings(row, "Developers").map(str::to_owned).collect()
        } else {
            array(row, "developers")
                .filter_map(|v| text(v, "name"))
                .map(str::to_owned)
                .collect()
        },
        cached,
    })
}
pub fn candidates(doc: &Value) -> Result<Vec<Candidate>> {
    Ok(results(doc)?
        .iter()
        .filter_map(|v| candidate(v, false))
        .take(20)
        .collect())
}

/// Strip VNDB markup without interpreting HTML. A malformed spoiler stays hidden.
pub fn plain_text(input: &str) -> String {
    markup(input, false)
}

fn markup(input: &str, show_spoilers: bool) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\[(/?spoiler|/?(?:b|i|u|s|quote|raw|code|url)|url=[^\]]*)\]").unwrap()
    });
    static BLANK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").unwrap());
    let mut start = 0;
    let mut depth = 0usize;
    let mut plain = String::new();
    for token in TAG.find_iter(input) {
        if show_spoilers || depth == 0 {
            plain.push_str(&input[start..token.start()]);
        }
        if token.as_str().eq_ignore_ascii_case("[spoiler]") {
            depth += 1;
        }
        if token.as_str().eq_ignore_ascii_case("[/spoiler]") {
            depth = depth.saturating_sub(1);
        }
        start = token.end();
    }
    if show_spoilers || depth == 0 {
        plain.push_str(&input[start..]);
    }
    BLANK
        .replace_all(plain.replace("\r\n", "\n").trim(), "\n\n")
        .into_owned()
}

/// Text and display metadata for the details pane, including older caches.
pub fn novel_details(doc: &Value) -> Value {
    let items = |key| {
        let mut seen = std::collections::HashSet::new();
        strings(doc, key)
            .map(str::trim)
            .filter(|s| !s.is_empty() && seen.insert(*s))
            .collect::<Vec<_>>()
    };
    let title = text(doc, "Title");
    let alt = text(doc, "AltTitle");
    let mut seen: std::collections::HashSet<_> = title.into_iter().chain(alt).collect();
    let alternates: Vec<_> = array(doc, "Titles")
        .filter_map(|row| text(row, "Title"))
        .chain(strings(doc, "Aliases").map(str::trim))
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .take(12)
        .collect();
    json!({
        "title":title.unwrap_or_default(),"alt":alt,"alternates":alternates,
        "description":text(doc, "Description").map(plain_text),
        "released":text(doc,"Released"),
        "rating":doc["Rating"].as_f64().filter(|n|(0.0..=100.0).contains(n)),
        "votes":doc["VoteCount"].as_u64().filter(|&n|n<=i32::MAX as u64),
        "length":doc["LengthMinutes"].as_u64().filter(|n|(1..=i32::MAX as u64).contains(n)),
        "lengthCategory":doc["LengthCategory"].as_u64().filter(|n|(1..=5).contains(n)),
        "age":doc["AgeRating"].as_u64().filter(|&n|n<=99),
        "languages":items("Languages"),"originalLanguages":items("OriginalLanguages"),
        "platforms":items("Platforms"),"publishers":items("Publishers"),"developers":items("Developers"),
        "fetched":text(doc,"FetchedUtc")
    })
}

pub fn pick_title<'a>(doc: &'a Value, lang: &str) -> Result<&'a str> {
    let language = |code: &str| {
        array(doc, "Titles")
            .find(|v| v["Lang"] == code)
            .and_then(|v| text(v, "Title"))
    };
    match lang {
        "original" => text(doc, "AltTitle"),
        "ru" => language("ru").or_else(|| language("en")),
        "en" => language("en"),
        "romaji" => None,
        _ => return Err(Error::Invalid("Неизвестный язык названия")),
    }
    .or_else(|| text(doc, "Title"))
    .ok_or(Error::Invalid(BAD_RESPONSE))
}

// Fluo.Core/Vndb/VndbMarkup.cs, GenreMap from v1.7.1.
fn mapped(id: &str) -> &'static [&'static str] {
    match id {
        "g96" => &["Романтика"],
        "g97" => &["Романтика", "Юри"],
        "g98" => &["Романтика", "Яой (BL)"],
        "g2002" => &["Яой (BL)"],
        "g104" => &["Комедия"],
        "g142" => &["Комедия", "Повседневность"],
        "g150" => &["Комедия", "Повседневность"],
        "g151" => &["Комедия", "Школа"],
        "g356" => &["Комедия", "Пародия"],
        "g147" => &["Драма"],
        "g168" => &["Драма"],
        "g453" => &["Драма", "Повседневность"],
        "g454" => &["Повседневность"],
        "g19" => &["Мистерия"],
        "g153" => &["Мистерия", "Детектив"],
        "g323" => &["Детектив"],
        "g7" => &["Ужасы"],
        "g3280" => &["Ужасы"],
        "g3520" => &["Ужасы", "Психологическое"],
        "g2" => &["Фэнтези"],
        "g1765" => &["Фэнтези", "Тёмное фэнтези"],
        "g105" => &["Научная фантастика"],
        "g106" => &["Научная фантастика"],
        "g682" => &["Научная фантастика", "Киберпанк"],
        "g53" => &["Научная фантастика"],
        "g249" => &["Путешествия во времени"],
        "g12" => &["Экшен"],
        "g789" => &["Триллер"],
        "g324" => &["Триллер"],
        "g596" => &["Накигэ"],
        "g693" => &["Уцугэ"],
        "g214" => &["Нукигэ"],
        "g542" => &["Отомэ"],
        "g199" => &["Спорт"],
        "g772" => &["Антиутопия"],
        "g68" => &["Постапокалипсис"],
        "g46" => &["Военное"],
        "g456" => &["Военное"],
        "g322" => &["Криминал"],
        "g6" => &["Сверхспособности"],
        "g709" => &["Кинетическая новелла"],
        "g2180" => &["Исекай"],
        "g368" => &["Музыка"],
        _ => &[],
    }
}

pub fn metadata(id: &str, doc: &Value, releases: Option<&Value>) -> Result<Value> {
    check_id(id)?;
    let row = results(doc)?
        .first()
        .ok_or(Error::Invalid("Запись VNDB не найдена"))?;
    let item = candidate(row, false)
        .filter(|c| c.id == id)
        .ok_or(Error::Invalid(BAD_RESPONSE))?;
    let titles:Vec<_>=array(row,"titles").filter_map(|v|Some(json!({
        "Title":text(v,"title")?,"Latin":text(v,"latin"),"Lang":text(v,"lang"),"Main":v["main"]==true
    }))).collect();
    let mut tags:Vec<_>=array(row,"tags").filter_map(|v|Some(json!({
        "Id":text(v,"id")?,"Name":text(v,"name")?,"Category":text(v,"category").unwrap_or("cont"),
        "Rating":v["rating"].as_f64().unwrap_or(0.0),"Spoiler":v["spoiler"].as_i64().unwrap_or(0).clamp(0,2)
    }))).collect();
    let weight = |v: &Value| v["Rating"].as_f64().unwrap_or_default();
    tags.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    let mut genres = vec![];
    for tag in tags
        .iter()
        .filter(|v| v["Spoiler"] == 0 && weight(v) >= 1.2)
    {
        for &name in mapped(tag["Id"].as_str().unwrap_or_default()) {
            if !genres.contains(&name) {
                genres.push(name);
            }
        }
    }
    let list = |key: &str| strings(row, key).collect::<Vec<_>>();
    let screenshots:Vec<_>=array(row,"screenshots").filter_map(|s|Some(json!({
        "Url":text(s,"url")?,"Thumbnail":text(s,"thumbnail"),"Sexual":s["sexual"].as_f64().unwrap_or(2.0),
        "Violence":s["violence"].as_f64().unwrap_or(2.0)
    }))).collect();
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|_| Error::Invalid("Ошибка времени"))?;
    let mut cache = json!({
        "VndbId":id,"Title":item.title,"AltTitle":item.alt,"Titles":titles,"Aliases":list("aliases"),
        "Description":text(row,"description").map(plain_text),"Released":item.released,
        "Rating":item.rating,"VoteCount":row["votecount"].as_u64().unwrap_or(0).min(i32::MAX as u64),
        "LengthMinutes":row["length_minutes"].as_i64().filter(|n|(0..=i32::MAX as i64).contains(n)),
        "LengthCategory":row["length"].as_i64().filter(|n|(1..=5).contains(n)),
        "Languages":list("languages"),"OriginalLanguages":text(row,"olang").into_iter().collect::<Vec<_>>(),
        "Platforms":list("platforms"),"Developers":item.developers,
        "ImageUrl":text(&row["image"],"url"),"ImageSexual":row["image"]["sexual"].as_f64().unwrap_or_default(),
        "Screenshots":screenshots,"Tags":tags,"Genres":genres,"FetchedUtc":now
    });
    if let Some(rows) = releases.and_then(|v| v["results"].as_array()) {
        let mut publishers = Vec::new();
        let mut age = None;
        for rel in rows {
            if rel["official"] != false {
                age = age.max(rel["minage"].as_i64().filter(|n| (0..=99).contains(n)));
            }
            for company in array(rel, "producers") {
                if company["publisher"] == true
                    && let Some(n) = text(company, "name")
                    && !publishers.contains(&n)
                {
                    publishers.push(n);
                }
            }
        }
        cache["AgeRating"] = json!(age);
        cache["Publishers"] = json!(publishers);
    }
    Ok(cache)
}

fn cached(db: &Connection, id: &str) -> Result<Option<Value>> {
    check_id(id)?;
    let raw: Option<String> = db
        .query_row("SELECT json FROM vn_meta WHERE vndb_id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(|v| v["VndbId"] == id))
}

impl Library {
    pub fn cached_vn(&self, id: &str) -> Result<Option<Value>> {
        cached(&self.0, id)
    }

    pub fn search_cached(&self, term: &str) -> Result<Vec<Candidate>> {
        let term = term.trim().to_lowercase();
        let id = by_id(&term)?;
        let mut stmt = self
            .0
            .prepare("SELECT vndb_id,json FROM vn_meta ORDER BY fetched_utc DESC,vndb_id")?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            if id.as_ref().is_some_and(|s| *s != key) {
                continue;
            }
            let raw: String = row.get(1)?;
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(item) = candidate(&v, true).filter(|c| c.id == key) else {
                continue;
            };
            let matched =
                id.is_some()
                    || term.is_empty()
                    || [Some(item.title.as_str()), item.alt.as_deref()]
                        .into_iter()
                        .flatten()
                        .chain(strings(&v, "Aliases"))
                        .chain(array(&v, "Titles").flat_map(|t| {
                            [text(t, "Title"), text(t, "Latin")].into_iter().flatten()
                        }))
                        .any(|s| s.to_lowercase().contains(&term));
            if matched {
                out.push(item);
            }
            if out.len() == 25 {
                break;
            }
        }
        Ok(out)
    }

    /// Cache replacement and game binding are committed together. Updating a
    /// novel must not discard the separate character cache or extension fields.
    pub fn link_vn(
        &mut self,
        game: i64,
        expected: Option<&str>,
        id: &str,
        lang: &str,
        update: Option<Value>,
    ) -> Result<()> {
        check_id(id)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::write_vn(&tx, game, expected, id, lang, update)?;
        tx.commit()?;
        Ok(())
    }

    fn write_vn(
        tx: &Connection,
        game: i64,
        expected: Option<&str>,
        id: &str,
        lang: &str,
        update: Option<Value>,
    ) -> Result<()> {
        let old = cached(tx, id)?;
        let mut doc = old.clone().unwrap_or_else(|| json!({}));
        if let Some(update) = update {
            if update["VndbId"] != id || candidate(&update, true).is_none() {
                return Err(Error::Invalid(BAD_RESPONSE));
            }
            let fetched = text(&update, "FetchedUtc").ok_or(Error::Invalid(BAD_RESPONSE))?;
            doc.as_object_mut()
                .ok_or(Error::Invalid(BAD_RESPONSE))?
                .extend(
                    update
                        .as_object()
                        .ok_or(Error::Invalid(BAD_RESPONSE))?
                        .clone(),
                );
            tx.execute("INSERT INTO vn_meta(vndb_id,json,fetched_utc) VALUES(?1,?2,?3)
                ON CONFLICT(vndb_id) DO UPDATE SET json=excluded.json,fetched_utc=excluded.fetched_utc",params![id,doc.to_string(),fetched])?;
        } else if old.is_none() {
            return Err(Error::Invalid(
                "Сохранённых данных нет. Попробуйте поиск в VNDB.",
            ));
        }
        let title = if lang == "keep" {
            None
        } else {
            Some(pick_title(&doc, lang)?)
        };
        let affected = tx.execute(
            "UPDATE games SET
            release_info=CASE WHEN vndb_id=?2 THEN release_info ELSE NULL END,
            title=COALESCE(?3,title),vndb_id=?2,identify_state=1,
            meta_updated_utc=(SELECT fetched_utc FROM vn_meta WHERE vndb_id=?2)
            WHERE id=?1 AND vndb_id IS ?4",
            params![game, id, title, expected],
        )?;
        if affected != 1 {
            return Err(Error::Invalid(STALE));
        }
        if expected != Some(id) {
            tx.execute("DELETE FROM vndb_sync_state WHERE game_id=?1", [game])?;
        }
        Ok(())
    }

    pub fn unlink_vn(&mut self, game: i64, expected: &str) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE games SET vndb_id=NULL,release_info=NULL,meta_updated_utc=NULL,identify_state=4
            WHERE id=?1 AND vndb_id=?2",
            params![game, expected],
        )? != 1
        {
            return Err(Error::Invalid(STALE));
        }
        tx.execute("DELETE FROM vndb_sync_state WHERE game_id=?1", [game])?;
        tx.commit()?;
        Ok(())
    }
}
