//! Release metadata and offline portable transition from Fluo 1.7.1.
//! No downloads or execution of package contents.
use crate::{Error, Result};
use serde::Deserialize;

mod announcement;
pub mod portable;
mod preferences;
pub use announcement::{Announcement, announcement};
pub use preferences::ReleasePreferences;

pub const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum PackageKind {
    Portable,
    Installed,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
    browser_download_url: String,
}

pub struct Package {
    pub name: String,
    pub size: u64,
}

pub struct Transition {
    version: String,
    portable: Package,
    installed: Package,
}

impl Transition {
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn package(&self, kind: PackageKind) -> &Package {
        match kind {
            PackageKind::Portable => &self.portable,
            PackageKind::Installed => &self.installed,
        }
    }
}

fn numeric_version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let mut result = [0; 3];
    for component in &mut result {
        let part = parts.next()?;
        let n = part.parse::<u32>().ok()?;
        if n > i32::MAX as u32 || part != n.to_string() {
            return None;
        }
        *component = n;
    }
    parts.next().is_none().then_some(result)
}

/// Accept only a stable pair which both clients will select in any listing order.
/// The legacy client will fall back to the first EXE or ZIP if a name does not match.
pub fn transition(bytes: &[u8], current: &str) -> Result<Transition> {
    if bytes.len() > MAX_METADATA_BYTES {
        return Err(Error::Invalid("Release metadata exceeds 2 MiB"));
    }
    let release: Release = serde_json::from_slice(bytes)?;
    if release.draft || release.prerelease {
        return Err(Error::Invalid("Expected a published stable release"));
    }
    let version = release
        .tag_name
        .strip_prefix('v')
        .ok_or(Error::Invalid("Expected a version tag starting with v"))?;
    let next = numeric_version(version).ok_or(Error::Invalid("Invalid stable version"))?;
    let base = numeric_version(current).ok_or(Error::Invalid("Invalid installed version"))?;
    if next <= base {
        return Err(Error::Invalid(
            "Release must be newer than the installed version",
        ));
    }
    let zip = format!("Fluo-{version}-portable.zip");
    let exe = format!("Fluo-{version}-Setup.exe");
    let mut portable = None;
    let mut installed = None;
    for asset in release.assets {
        let slot = if asset.name == zip {
            &mut portable
        } else if asset.name == exe {
            &mut installed
        } else {
            let lower = asset.name.to_ascii_lowercase();
            if lower.ends_with(".zip") || lower.ends_with(".exe") {
                return Err(Error::Invalid(
                    "Unexpected EXE or ZIP in the transition release",
                ));
            }
            continue;
        };
        if slot.is_some() {
            return Err(Error::Invalid("Duplicate release package"));
        }
        if asset.state != "uploaded" || asset.size == 0 {
            return Err(Error::Invalid("Release package unavailable or empty"));
        }
        let expected = format!(
            "https://github.com/rm4sk/fluo/releases/download/v{version}/{}",
            asset.name
        );
        if asset.browser_download_url != expected {
            return Err(Error::Invalid(
                "Download address does not match the repository, tag and file",
            ));
        }
        *slot = Some(Package {
            name: asset.name,
            size: asset.size,
        });
    }
    Ok(Transition {
        version: version.into(),
        portable: portable.ok_or(Error::Invalid("Missing full portable ZIP"))?,
        installed: installed.ok_or(Error::Invalid("Missing full Setup EXE"))?,
    })
}
