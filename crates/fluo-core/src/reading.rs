//! Text statistics shared by the clipboard and local WebSocket sources.
//! Source lines never enter the database, event stream or diagnostic output.
use crate::{Error, Result, Settings, settings::replace};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    hash::{BuildHasher, RandomState},
    path::Path,
    sync::LazyLock,
    time::Duration,
};

const APPROVAL: &str = "reading-local.json";
pub const MAX_MESSAGE: usize = 256 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub mode: bool,
    pub classic: bool,
    pub afk: u64,
    pub clipboard: bool,
    pub server: bool,
    pub port: u16,
    pub client: bool,
    pub url: String,
    pub ignore: bool,
}
impl Reading {
    pub fn active(&self) -> bool {
        (self.mode || self.classic) && (self.clipboard || self.server || self.client)
    }
}
impl Settings {
    pub fn reading(&self) -> Reading {
        let on = |key: &str| self.0[key].as_bool().unwrap_or(true);
        Reading {
            mode: self.0["PlaytimeTrackingMode"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("reading")),
            classic: on("ReadingTrackInClassicMode"),
            afk: self.0["ReadingAfkSeconds"]
                .as_i64()
                .unwrap_or(60)
                .clamp(10, 600) as u64,
            clipboard: on("ReadingTrackClipboard"),
            server: on("ReadingTrackWebSocketServer"),
            port: self.0["ReadingWebSocketPort"]
                .as_i64()
                .unwrap_or(6969)
                .clamp(1024, 65535) as u16,
            client: self.0["ReadingTrackWebSocketClient"]
                .as_bool()
                .unwrap_or(false),
            url: self.0["ReadingWebSocketUrl"]
                .as_str()
                .unwrap_or("ws://127.0.0.1:6677")
                .trim()
                .to_owned(),
            ignore: on("ReadingIgnorePunctuation"),
        }
    }

    /// The local grant is separate from the settings exchanged with v1.7.1.
    /// No new, restored or externally changed profile starts any listener.
    pub fn local_reading(&self, root: &Path) -> Option<Reading> {
        let prefs = self.reading();
        if !prefs.active() {
            return None;
        }
        let file = root.join(APPROVAL);
        if crate::backup::linked(&file).ok()? || file.metadata().ok()?.len() > 32768 {
            return None;
        }
        let approved: Reading = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        (prefs == approved).then_some(prefs)
    }

    pub fn save_reading(&mut self, root: &Path, p: &Reading) -> Result<()> {
        if !(10..=600).contains(&p.afk)
            || p.port < 1024
            || p.url.len() > 2048
            || p.url.contains(['\r', '\n', '\0'])
        {
            return Err(Error::Invalid("Проверьте адрес, порт и время паузы чтения"));
        }
        let doc = &mut self.0;
        doc["PlaytimeTrackingMode"] = json!(if p.mode { "Reading" } else { "Classic" });
        doc["ReadingTrackInClassicMode"] = json!(p.classic);
        doc["ReadingAfkSeconds"] = json!(p.afk);
        doc["ReadingTrackClipboard"] = json!(p.clipboard);
        doc["ReadingTrackWebSocketServer"] = json!(p.server);
        doc["ReadingWebSocketPort"] = json!(p.port);
        doc["ReadingTrackWebSocketClient"] = json!(p.client);
        doc["ReadingWebSocketUrl"] = json!(p.url.trim());
        doc["ReadingIgnorePunctuation"] = json!(p.ignore);
        replace(root, APPROVAL, b"null")?;
        self.save(root)?;
        if p.active() {
            replace(root, APPROVAL, &serde_json::to_vec(&self.reading())?)?;
        }
        Ok(())
    }
}

pub fn count_chars(text: &str, ignore: bool) -> i64 {
    static SKIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Cf}\p{Co}\p{Cc}\s]").unwrap());
    static PUNCT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{P}\p{S}\u3000-\u3004\u3007-\u303f]").unwrap());
    text.chars()
        .filter(|ch| {
            let mut buf = [0; 4];
            let s = ch.encode_utf8(&mut buf);
            !SKIP.is_match(s) && (!ignore || !PUNCT.is_match(s))
        })
        .count() as i64
}

pub fn likely_line(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s.encode_utf16().take(2001).count() > 2000
        || s.bytes().filter(|b| *b == b'\n').take(13).count() > 12
    {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if ["http://", "https://", "file://", "www.", r"\\"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return false;
    }
    let mut chars = s.chars();
    !(chars.next().is_some_and(char::is_alphabetic)
        && chars.next() == Some(':')
        && matches!(chars.next(), Some('/' | '\\')))
}

/// Only the optional process hint survives parsing, until the game is selected.
pub struct Update {
    pub chars: i64,
    pub lines: i64,
    pub seconds: Option<f64>,
    pub total: bool,
    pub process: Option<String>,
}
fn text_update(s: &str, ignore: bool, process: Option<String>) -> Option<Update> {
    let chars = count_chars(s, ignore);
    (chars > 0).then_some(Update {
        chars,
        lines: 1,
        seconds: None,
        total: false,
        process,
    })
}
fn parse(s: &str, ignore: bool) -> Option<Update> {
    if s.starts_with('{')
        && s.ends_with('}')
        && let Ok(Value::Object(obj)) = serde_json::from_str(s)
    {
        let process = obj
            .get("process_path")
            .and_then(Value::as_str)
            .filter(|s| s.len() <= 32768)
            .map(str::to_owned);
        let seconds = obj.get("time").and_then(Value::as_f64);
        let count = obj.get("chars_read").filter(|v| v.is_number());
        if seconds.is_some() || count.is_some() {
            let chars = match count {
                Some(v) => v.as_i64()?.max(0),
                None => 0,
            };
            if chars > i64::from(i32::MAX) {
                return None;
            }
            return Some(Update {
                chars,
                lines: i64::from(chars > 0),
                seconds,
                total: obj.get("is_total").and_then(Value::as_bool) == Some(true),
                process,
            });
        }
        let line = ["sentence", "text", "line", "content", "message", "data"]
            .into_iter()
            .find_map(|key| obj.get(key).and_then(Value::as_str))?;
        return text_update(line, ignore, process);
    }
    text_update(s, ignore, None)
}

#[derive(Default)]
pub struct Counter {
    key: RandomState,
    clipboard: Option<(u64, Duration)>,
    socket: Option<(u64, Duration)>,
}
impl Counter {
    pub fn clipboard(&mut self, raw: &str, ignore: bool, now: Duration) -> Option<Update> {
        if !likely_line(raw) {
            return None;
        }
        let s = raw.trim();
        let fingerprint = self.key.hash_one(s);
        if self.clipboard.is_some_and(|(prev, time)| {
            prev == fingerprint && now.saturating_sub(time) < Duration::from_secs(3)
        }) {
            return None;
        }
        self.clipboard = Some((fingerprint, now));
        text_update(s, ignore, None)
    }
    pub fn socket(&mut self, raw: &str, ignore: bool, now: Duration) -> Option<Update> {
        if raw.len() > MAX_MESSAGE {
            return None;
        }
        let s = raw.trim();
        if s.is_empty() {
            return None;
        }
        let fingerprint = self.key.hash_one(s);
        if !s.starts_with('{')
            && self.socket.is_some_and(|(prev, time)| {
                prev == fingerprint && now.saturating_sub(time) < Duration::from_secs(2)
            })
        {
            return None;
        }
        self.socket = Some((fingerprint, now));
        parse(s, ignore)
    }
}
