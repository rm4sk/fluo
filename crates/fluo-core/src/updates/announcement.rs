//! A read-only release notice. It never grants permission to use an asset.
use super::{MAX_METADATA_BYTES, numeric_version};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub struct Announcement {
    pub version: String,
    pub newer: bool,
    pub title: String,
    pub notes: String,
}

#[derive(Deserialize)]
struct Listing {
    draft: bool,
    prerelease: bool,
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
}

fn display(raw: Option<String>, limit: usize, multiline: bool) -> String {
    let Some(raw) = raw else { return String::new() };
    let mut result = String::new();
    for (i, ch) in raw.trim().chars().filter(|ch| {
        (multiline && *ch == '\n')
            || (!ch.is_control()
                && !matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    }).enumerate() {
        if i == limit {
            result.push('…');
            break;
        }
        result.push(ch);
    }
    result
}

/// The 1.7.1 client also displayed versions such as "1.7" and "Fluo-1.7.1".
/// Keep this separate from the strict package rules in `transition`.
pub fn announcement(bytes: &[u8], current: &str) -> Result<Announcement> {
    if bytes.len() > MAX_METADATA_BYTES {
        return Err(Error::Invalid("Release metadata exceeds 2 MiB"));
    }
    let listing: Listing = serde_json::from_slice(bytes)?;
    if listing.draft || listing.prerelease {
        return Err(Error::Invalid("Expected a published stable release"));
    }
    let current = numeric_version(current).ok_or(Error::Invalid("Invalid local version"))?;
    let tag = listing.tag_name.trim();
    let number = tag
        .strip_prefix("Fluo-")
        .or_else(|| tag.strip_prefix('v'))
        .unwrap_or(tag);
    let version = if number.matches('.').count() == 1 {
        format!("{number}.0")
    } else {
        number.to_owned()
    };
    let published = numeric_version(&version).ok_or(Error::Invalid("Invalid release version"))?;
    Ok(Announcement {
        version,
        newer: published > current,
        title: display(listing.name, 160, false),
        notes: display(listing.body, 8000, true),
    })
}
