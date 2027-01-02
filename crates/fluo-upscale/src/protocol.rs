use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Read, Write};

/// Keep even a damaged or unresponsive peer from filling memory on a missing LF.
const MAX_LINE: usize = 64 * 1024;

pub fn read_message<T: DeserializeOwned>(input: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    if input
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut line)?
        == 0
    {
        return Ok(None);
    }
    if line.len() > MAX_LINE || line.last() != Some(&b'\n') {
        if line.len() > MAX_LINE && line.last() != Some(&b'\n') {
            input.skip_until(b'\n')?;
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid upscaler frame length",
        ));
    }
    Ok(Some(serde_json::from_slice(&line)?))
}

pub fn write_message(output: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    if line.len() > MAX_LINE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Upscaler frame too large",
        ));
    }
    output.write_all(&line)?;
    output.flush()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum Command {
    Ping,
    Start(Start),
    Update(Update),
    SetExclusionRects { rects: Vec<Rect> },
    Screenshot { path: String },
    Stop,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

fn handle<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Handle {
        Number(i64),
        Text(String),
    }
    match Handle::deserialize(d)? {
        Handle::Number(n) => Ok(n),
        Handle::Text(s) => {
            let s = s.trim();
            if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16).map(|h| h as i64)
            } else {
                s.parse()
            }
            .map_err(serde::de::Error::custom)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    #[serde(deserialize_with = "handle")]
    pub hwnd: i64,
    #[serde(flatten)]
    pub settings: Settings,
}

// fluo-core enables serde_json/arbitrary_precision across the workspace. Its decimal
// representation survives a tagged enum's intermediate buffer as a map, not an f64.
fn decimal<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|v| v.is_finite())
        .ok_or_else(|| serde::de::Error::custom("Expected a finite decimal"))
}

fn optional_decimal<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    decimal(d).map(Some)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub algorithm: String,
    #[serde(deserialize_with = "decimal")]
    pub sharpness: f64,
    pub scale_mode: String,
    pub capture_method: String,
    pub draw_cursor: bool,
    pub cursor_capture: bool,
    pub adjust_cursor_speed: bool,
    pub vsync: bool,
    pub friendly_pids: Vec<u32>,
    pub target_width: u32,
    pub target_height: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            algorithm: "fsr".into(),
            sharpness: 0.3,
            scale_mode: "fit".into(),
            capture_method: "auto".into(),
            draw_cursor: true,
            cursor_capture: true,
            adjust_cursor_speed: true,
            vsync: true,
            friendly_pids: vec![],
            target_width: 0,
            target_height: 0,
        }
    }
}

/// Omitted fields keep their current values. Sending zero explicitly resets a target size.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_decimal",
        skip_serializing_if = "Option::is_none"
    )]
    pub sharpness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_height: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Algorithm {
    pub id: String,
    pub name: String,
    pub description: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub src_width: u32,
    pub src_height: u32,
    pub dst_x: i32,
    pub dst_y: i32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub capture_method: String,
    pub algorithm: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "event",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Ready {
        version: String,
        algorithms: Vec<Algorithm>,
    },
    Pong,
    Started(SessionInfo),
    Stats {
        #[serde(deserialize_with = "decimal")]
        capture_fps: f64,
        #[serde(deserialize_with = "decimal")]
        present_fps: f64,
        #[serde(deserialize_with = "decimal")]
        monitor_hz: f64,
        #[serde(deserialize_with = "decimal")]
        frame_time_ms: f64,
    },
    Paused {
        reason: String,
    },
    Resumed,
    Stopped {
        reason: String,
    },
    Screenshot {
        path: String,
        ok: bool,
        error: Option<String>,
    },
    Error {
        message: String,
        fatal: bool,
    },
    Log {
        level: String,
        message: String,
    },
}
