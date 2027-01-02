//! VNDB character data remains in vn_meta in the VnCharacter v2 format.
//! Only a filtered, plain-text projection is returned to the webview.
use super::{array, cached, check_id, markup, results, text};
use crate::{Error, Library, Result, catalog::strings};
use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const FIELDS: &str = "id,name,original,aliases,description,image.url,image.sexual,image.violence,blood_type,height,weight,bust,waist,hips,cup,age,birthday,sex,vns.id,vns.role,vns.spoiler,traits.id,traits.name,traits.spoiler,traits.group_name";
const ACTORS: &str = "va.note,va.staff.id,va.staff.name,va.staff.original,va.character.id";
const BAD: &str = "Не удалось прочитать список персонажей VNDB";
const CANCELLED: &str = "Загрузка персонажей отменена";
const STALE: &str = "Привязка игры изменилась";
const LIMIT: usize = 500;

fn role(s: &str) -> u8 {
    match s {
        "main" => 0,
        "primary" => 1,
        "side" => 2,
        "appears" => 3,
        _ => 4,
    }
}
fn number(prefix: char, s: &str) -> Option<u32> {
    let id = s.strip_prefix(prefix)?.parse::<u32>().ok()?;
    (id > 0 && s == format!("{prefix}{id}")).then_some(id)
}
fn spoiler(v: &Value) -> i64 {
    if v.is_null() {
        0
    } else {
        v.as_i64().filter(|n| (0..=2).contains(n)).unwrap_or(2)
    }
}
fn int(v: &Value) -> Option<i32> {
    v.as_i64().and_then(|n| i32::try_from(n).ok())
}
fn birthday(v: &Value) -> Option<[i32; 2]> {
    let (m, d) = (int(&v[0])?, int(&v[1])?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some([m, d])
}

fn parse(vn: &str, row: &Value) -> Result<Option<Value>> {
    let id = text(row, "id")
        .filter(|s| number('c', s).is_some())
        .ok_or(Error::Invalid(BAD))?;
    let name = text(row, "name").ok_or(Error::Invalid(BAD))?;
    let association = array(row, "vns")
        .filter(|v| v["id"] == vn)
        .map(|v| (text(v, "role").unwrap_or("appears"), spoiler(&v["spoiler"])))
        .min_by_key(|(r, s)| (role(r), *s));
    let Some((part, hidden)) = association else {
        return Ok(None);
    };
    let traits: Vec<_> = array(row, "traits")
        .filter_map(|t| {
            Some(json!({
                "Id":text(t,"id").unwrap_or(""),"Name":text(t,"name")?,
                "Group":text(t,"group_name"),"Spoiler":spoiler(&t["spoiler"])
            }))
        })
        .collect();
    let image = &row["image"];
    Ok(Some(json!({
        "Id":id,"Name":name,"Original":text(row,"original"),"Role":part,"Spoiler":hidden,
        "Aliases":strings(row,"aliases").collect::<Vec<_>>(),"Description":text(row,"description"),
        "ImageUrl":text(image,"url"),"ImageSexual":image["sexual"].as_f64().unwrap_or_default(),
        "ImageViolence":image["violence"].as_f64().unwrap_or_default(),
        "Sex":row["sex"][0].as_str(),"SexSpoiler":row["sex"][1].as_str(),
        "Age":int(&row["age"]),"Height":int(&row["height"]),"Weight":int(&row["weight"]),
        "Birthday":birthday(&row["birthday"]),"BloodType":text(row,"blood_type"),
        "Bust":int(&row["bust"]),"Waist":int(&row["waist"]),"Hips":int(&row["hips"]),
        "Cup":text(row,"cup"),"Traits":traits,"VoiceActors":[]
    })))
}

fn add_actors(entries: &mut [Value], doc: &Value) {
    let by_id: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, ch)| Some((text(ch, "Id")?.to_owned(), i)))
        .collect();
    let mut seen = HashSet::new();
    for va in array(&doc["results"][0], "va") {
        let staff = &va["staff"];
        let (Some(cid), Some(sid), Some(name)) = (
            text(&va["character"], "id"),
            text(staff, "id"),
            text(staff, "name"),
        ) else {
            continue;
        };
        let note = text(va, "note");
        if let Some(&i) = by_id.get(cid)
            && seen.insert((cid, sid, note))
            && let Some(list) = entries[i]["VoiceActors"].as_array_mut()
        {
            list.push(
                json!({"StaffId":sid,"Name":name,"Original":text(staff,"original"),"Note":note}),
            );
        }
    }
}

pub fn fetch(
    vn: &str,
    mut post: impl FnMut(&'static str, &Value) -> Result<Value>,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Value>> {
    check_id(vn)?;
    let check = || {
        if cancelled() {
            Err(Error::Invalid(CANCELLED))
        } else {
            Ok(())
        }
    };
    let mut seen = HashSet::new();
    let mut entries = vec![];
    for page in 1..=5 {
        check()?;
        let body =
            json!({"filters":["vn","=",["id","=",vn]],"fields":FIELDS,"page":page,"results":100});
        let doc = post("character", &body)?;
        check()?;
        let rows = results(&doc)?;
        let more = doc["more"].as_bool().ok_or(Error::Invalid(BAD))?;
        if rows.len() > 100 || (more && (rows.is_empty() || page == 5)) {
            return Err(Error::Invalid(BAD));
        }
        for row in rows {
            if let Some(item) = parse(vn, row)?
                && seen.insert(item["Id"].clone())
            {
                entries.push(item);
            }
        }
        if !more {
            break;
        }
    }
    if !entries.is_empty() {
        check()?;
        let body = json!({"filters":["id","=",vn],"fields":ACTORS,"results":1});
        let voices = post("vn", &body);
        check()?;
        if let Ok(doc) = voices {
            add_actors(&mut entries, &doc)
        }
    }
    entries.sort_by_key(|c| {
        (
            role(text(c, "Role").unwrap_or("")),
            spoiler(&c["Spoiler"]),
            number('c', text(c, "Id").unwrap_or("")),
        )
    });
    Ok(entries)
}

fn description(c: &Value, spoilers: bool) -> Option<String> {
    text(c, "Description")
        .map(|s| markup(s, spoilers))
        .filter(|s| !s.is_empty())
}
fn visible(row: &Value, spoilers: bool) -> bool {
    spoilers || spoiler(&row["Spoiler"]) == 0
}

pub fn view(doc: &Value, spoilers: bool, explicit: bool) -> Value {
    let entries = array(doc, "Characters").take(LIMIT);
    let hidden = array(doc, "Characters")
        .take(LIMIT)
        .filter(|c| spoiler(&c["Spoiler"]) > 0)
        .count();
    let mut seen = HashSet::new();
    let people: Vec<_> = entries.filter(|c|visible(c,spoilers)).filter_map(|c|{
        let id=text(c,"Id")?;
        if !seen.insert(number('c', id)?){return None}
        let sex=if spoilers{text(c,"SexSpoiler").or_else(||text(c,"Sex"))}else{text(c,"Sex")};
        let traits: Vec<_> = array(c,"Traits").filter(|v|visible(v,spoilers)).filter_map(|v|{
            let group=text(v,"Group").unwrap_or("Прочее");
            if !explicit&&group.to_ascii_lowercase().contains("sexual"){return None}
            Some(json!({"name":text(v,"Name")?,"group":group,"spoiler":spoiler(&v["Spoiler"])}))
        }).collect();
        let voices: Vec<_> = array(c,"VoiceActors").filter_map(|v|Some(json!({
            "name":text(v,"Name")?,"original":text(v,"Original"),"note":text(v,"Note").map(|s|markup(s,spoilers))
        }))).collect();
        Some(json!({
            "id":id,"name":text(c,"Name")?,"original":text(c,"Original"),"role":text(c,"Role").unwrap_or("appears"),
            "aliases":strings(c,"Aliases").collect::<Vec<_>>(),"description":description(c,spoilers),
            "spoiler":spoiler(&c["Spoiler"]),"age":int(&c["Age"]),"birthday":birthday(&c["Birthday"]),
            "height":int(&c["Height"]),"weight":int(&c["Weight"]),"blood":text(c,"BloodType"),"sex":sex,"traits":traits,"voices":voices
        }))
    }).collect();
    let mut hidden_tags = 0;
    let tags: Vec<_> = array(doc,"Tags").filter_map(|v|{
        let rating=v["Rating"].as_f64().filter(|n|*n>0.)?;
        let category=text(v,"Category").unwrap_or("cont");
        if !matches!(category,"cont"|"tech")&&!(explicit&&category=="ero"){return None}
        if spoiler(&v["Spoiler"])>0{hidden_tags+=1}
        if !visible(v,spoilers){return None}
        let id = text(v, "Id").filter(|s| number('g', s).is_some());
        Some(json!({"id":id,"name":text(v,"Name")?,"category":category,"rating":rating,"spoiler":spoiler(&v["Spoiler"])}))
    }).collect();
    json!({"people":people,"hidden":hidden,"tags":tags,"hiddenTags":hidden_tags,
       "cached":doc["Characters"].is_array(),"current":doc["CharactersVersion"].as_i64().is_some_and(|v|v>=2)})
}

fn bound(c: &Connection, game: i64, vn: &str) -> Result<Value> {
    check_id(vn)?;
    let linked: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM games WHERE id=?1 AND vndb_id=?2)",
        params![game, vn],
        |r| r.get(0),
    )?;
    if !linked {
        return Err(Error::Invalid(STALE));
    }
    cached(c, vn)?.ok_or(Error::Invalid("Сначала обновите данные VNDB"))
}

impl Library {
    pub fn character_view(
        &self,
        game: i64,
        vn: &str,
        spoilers: bool,
        explicit: bool,
    ) -> Result<Value> {
        Ok(view(&bound(&self.0, game, vn)?, spoilers, explicit))
    }
    pub fn cast_link(
        &self,
        game: i64,
        vn: &str,
        id: &str,
        spoilers: bool,
        explicit: bool,
    ) -> Result<String> {
        const MISSING: &str = "Запись VNDB недоступна. Обновите список.";
        let group = match id.as_bytes().first() {
            Some(b'c') if number('c', id).is_some() => "people",
            Some(b'g') if number('g', id).is_some() => "tags",
            _ => return Err(Error::Invalid(MISSING)),
        };
        // Check the same filtered projection the user can see, including the current binding.
        let data = self.character_view(game, vn, spoilers, explicit)?;
        if !array(&data, group).any(|entry| entry["id"] == id) {
            return Err(Error::Invalid(MISSING));
        }
        Ok(format!("https://vndb.org/{id}"))
    }

    pub fn character_description(
        &self,
        game: i64,
        vn: &str,
        id: &str,
        spoilers: bool,
    ) -> Result<String> {
        let doc = bound(&self.0, game, vn)?;
        array(&doc, "Characters")
            .take(LIMIT)
            .find(|v| v["Id"] == id && visible(v, spoilers))
            .and_then(|c| description(c, spoilers))
            .filter(|s| s.len() <= 65536)
            .ok_or(Error::Invalid("Описание персонажа недоступно"))
    }
    pub fn save_characters(&mut self, game: i64, vn: &str, entries: &[Value]) -> Result<()> {
        if entries.len() > LIMIT {
            return Err(Error::Invalid(BAD));
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut doc = bound(&tx, game, vn)?;
        doc["Characters"] = json!(entries);
        doc["CharactersVersion"] = json!(2);
        tx.execute(
            "UPDATE vn_meta SET json=?1 WHERE vndb_id=?2",
            params![doc.to_string(), vn],
        )?;
        tx.commit()?;
        Ok(())
    }
}
