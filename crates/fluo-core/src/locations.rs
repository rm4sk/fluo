//! The WebView picks a purpose. The actual path is resolved again for each action.
use crate::{Error, Result, Settings, backup::schedule, launch::local_directory};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Set once by native startup. This choice never comes from settings or the WebView.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    Preview,
    Portable,
    Installed { app: PathBuf },
}

impl Layout {
    /// One-way display value. The WebView must never supply a mode or a root.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Portable => "portable",
            Self::Installed { .. } => "installed",
        }
    }

    fn application(executable: &Path) -> Result<&Path> {
        let app = executable
            .parent()
            .ok_or(Error::Invalid("Папка недоступна"))?;
        local_directory(app)?;
        Ok(app)
    }

    pub fn preview(executable: &Path) -> Result<(Self, PathBuf)> {
        Ok((
            Self::Preview,
            Self::application(executable)?.join("PreviewData"),
        ))
    }

    /// The stable 1.7.1 layout. Resolve the Windows known folder only for an installed build.
    pub fn stable(
        executable: &Path,
        local_data: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<(Self, PathBuf)> {
        let app = Self::application(executable)?;
        match fs::symlink_metadata(app.join("portable.txt")) {
            Ok(meta) if meta.is_file() && !crate::backup::is_link(&meta) => {
                return Ok((Self::Portable, app.join("Data")));
            }
            Ok(_) => return Err(Error::Invalid("Папка недоступна")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let local = local_data().ok_or(Error::Invalid("Папка недоступна"))?;
        local_directory(&local)?;
        Ok((
            Self::Installed {
                app: app.to_owned(),
            },
            local.join("Fluo"),
        ))
    }

    pub fn backups(&self, root: &Path) -> PathBuf {
        match self {
            Self::Preview => root.with_file_name("PreviewBackups"),
            _ => root.join("Backups"),
        }
    }

    pub fn lock(&self, root: &Path) -> PathBuf {
        root.with_file_name(match self {
            Self::Preview => "Fluo.preview.lock",
            Self::Portable => "Fluo.portable.lock",
            Self::Installed { .. } => "Fluo.lock",
        })
    }

    pub fn previous(&self, root: &Path) -> PathBuf {
        root.with_file_name(match self {
            Self::Preview => "PreviewData.previous",
            Self::Portable => "Data.previous",
            Self::Installed { .. } => "Fluo.previous",
        })
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, Eq, PartialEq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Location {
    Data,
    App,
    Backup,
    Automatic,
    Covers,
    Banners,
    Screenshots,
}

impl Location {
    pub fn display_path(self, root: &Path) -> Result<PathBuf> {
        self.display_path_in(root, &Layout::Preview)
    }

    pub fn display_path_in(self, root: &Path, layout: &Layout) -> Result<PathBuf> {
        local_directory(root)?;
        let app = root.parent().ok_or(Error::Invalid("Папка недоступна"))?;
        let path = match self {
            Self::Data => root.to_owned(),
            Self::App => match layout {
                Layout::Installed { app } => app.clone(),
                _ => app.to_owned(),
            },
            Self::Backup => layout.backups(root),
            Self::Automatic => {
                let state = schedule::state_in(root, layout)?;
                if state.custom {
                    schedule::check_folder(root, &state.folder)?;
                }
                state.folder
            }
            Self::Screenshots => Settings::load(root)?
                .capture_directory(root)?
                .unwrap_or_else(|| root.join("Screenshots")),
            Self::Covers => root.join("Covers"),
            Self::Banners => root.join("Banners"),
        };
        if path.try_exists()? {
            local_directory(&path)?;
        }
        Ok(path)
    }

    pub fn prepare(self, root: &Path) -> Result<PathBuf> {
        self.prepare_in(root, &Layout::Preview)
    }

    pub fn prepare_in(self, root: &Path, layout: &Layout) -> Result<PathBuf> {
        let path = self.display_path_in(root, layout)?;
        // Only create a missing, fixed child. Never recreate a disconnected external path.
        if !path.try_exists()?
            && (matches!(self, Self::Covers | Self::Banners | Self::Screenshots)
                && path.parent() == Some(root)
                || matches!(self, Self::Automatic | Self::Backup) && path == layout.backups(root))
        {
            fs::create_dir(&path)?;
        }
        local_directory(&path)?;
        Ok(path)
    }
}
