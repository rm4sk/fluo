//! Storage shared by the Windows launcher and the compatibility tests.
#![forbid(unsafe_code)]
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("Недостаточно места на диске. Освободите ещё хотя бы {short_mib} МиБ.")]
    Space { short_mib: u64 },
    #[error(
        "Недостаточно места для резервной копии. Освободите место на диске и повторите попытку."
    )]
    StorageFull,
    #[error("{0}")]
    Invalid(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;
pub struct Library(Connection);
pub struct Settings(Value, settings::Origin);

#[derive(Serialize)]
pub struct Appearance {
    pub font: &'static str,
    pub theme: String,
    pub animations: Option<bool>,
    pub language: String,
}
#[derive(Serialize)]
pub struct Game {
    pub id: i64,
    pub title: String,
    pub folder: String,
    pub exe: Option<String>,
    pub status: i64,
    pub favorite: bool,
    pub hidden: bool,
    pub notes: Option<String>,
    pub cover: Option<String>,
    pub banner: Option<String>,
    pub custom_cover: bool,
    pub custom_banner: bool,
    pub total_seconds: i64,
    pub chars_read: i64,
    pub rating: Option<f64>,
    pub vndb_id: Option<String>,
    pub last_played: Option<String>,
    pub last_session_seconds: i64,
    pub added: String,
    pub review: Option<String>,
    pub missing: bool,
    pub identify_state: i64,
    pub steam_id: Option<i64>,
    #[serde(skip_serializing_if = "Metadata::is_empty")]
    pub metadata: Metadata,
}
#[derive(Serialize, serde::Deserialize)]
pub struct Session {
    pub id: i64,
    pub game_id: i64,
    pub start: String,
    pub end: Option<String>,
    pub seconds: i64,
    pub chars_read: i64,
    pub lines_read: i64,
    pub state: i64,
}
#[derive(Serialize)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub algorithm: String,
}
#[derive(Serialize)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub games: Vec<i64>,
}
#[derive(Serialize)]
pub struct Snapshot {
    pub games: Vec<Game>,
    pub sessions: Vec<Session>,
    pub profiles: Vec<Profile>,
    pub collections: Vec<Collection>,
}

mod artwork;
pub use artwork::{ArtKind, ArtReset, ArtResetPlan, ArtState, EditionImage, VnArt, art_thumbnail};
pub mod backup;
pub mod capture;
mod catalog;
pub mod controls;
pub mod steamgrid;
pub use catalog::{GameEdit, GamePatch, LibraryOptions, Metadata, QuickChange, SortKey};
mod database;
pub use database::SessionScope;
pub mod discord;
mod disk;
pub mod editions;
pub use disk::DiskUsage;
mod gallery;
pub mod launch;
pub mod locale;
pub mod locations;
pub mod overlay;
pub use gallery::Screenshot;
pub mod reading;
mod remove_media;
pub use remove_media::{OlderArt, RemovedMedia};
pub mod scaling;
pub mod scanner;
mod session;
pub use session::InterruptedSession;
mod settings;
mod statistics;
pub use statistics::{Statistics, StatsChange, StatsOptions};
pub mod titles;
pub mod tracking;
pub mod translation;
pub mod updates;
pub mod vndb;
pub use settings::storage_path;
pub use vndb::maintenance::VndbPrefs;
