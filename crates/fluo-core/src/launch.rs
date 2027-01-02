//! Per-game direct launch settings. The command line never goes through a shell.
use crate::{Error, Library, Result, backup, scanner};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LaunchOptions {
    pub folder: String,
    pub exe: String,
    pub working_dir: String,
    pub args: String,
    pub extra: String,
    pub wrapper: String,
    pub wrapper_args: String,
    pub admin: bool,
    pub locale_method: i64,
    pub locale: String,
    pub steam_id: Option<i64>,
    pub via_steam: bool,
}

/// Prepared from the same validated options for both Windows launch routes.
pub struct SteamRequest {
    app_id: i32,
    client_args: String,
}

impl SteamRequest {
    pub fn client_args(&self) -> &str {
        &self.client_args
    }

    pub fn protocol_url(&self) -> String {
        // Steam's rungameid route only gets the numeric id, never game arguments.
        format!("steam://rungameid/{}", self.app_id)
    }
}

pub struct CommandLine {
    pub tool: PathBuf,
    pub game: PathBuf,
    pub working_dir: PathBuf,
    pub args: String,
}

/// Validate a local directory and its parents before reading launch files.
pub fn local_directory(path: &Path) -> Result<()> {
    if !scanner::local(path)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(Error::Invalid(
            "Укажите локальную папку без перехода к родительской папке",
        ));
    }
    for parent in path.ancestors() {
        if parent.parent().is_some() && backup::linked(parent)? {
            return Err(Error::Invalid("Ссылка вместо папки запуска"));
        }
    }
    if !path.is_dir() {
        return Err(Error::Invalid("Папка запуска недоступна"));
    }
    Ok(())
}

pub fn tool_path(path: &Path) -> Result<PathBuf> {
    let err = Error::Invalid("Укажите полный путь к локальному файлу .exe");
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(|s| s.to_str()))
    else {
        return Err(err);
    };
    local_directory(folder)?;
    scanner::executable_path(folder, name)
}

pub(crate) fn check_args(args: &str) -> Result<()> {
    if args.contains('\0') || args.encode_utf16().count() > 32766 {
        return Err(Error::Invalid(
            "Недопустимые или слишком длинные аргументы запуска",
        ));
    }
    Ok(())
}

impl LaunchOptions {
    pub fn steam_request(&self) -> Option<SteamRequest> {
        if self.admin
            || !self.via_steam
            || self.locale_method != 0
            || !self.wrapper.trim().is_empty()
        {
            return None;
        }
        let app_id = i32::try_from(self.steam_id?).ok().filter(|v| *v > 0)?;
        let args = format!("-silent -applaunch {app_id} {}", self.args.trim());
        check_args(&args).ok()?;
        Some(SteamRequest {
            app_id,
            client_args: args.trim_end().to_owned(),
        })
    }

    pub fn extra_names(&self) -> Vec<String> {
        self.extra
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let lower = s.to_lowercase();
                if lower.ends_with(".exe") {
                    lower
                } else {
                    format!("{lower}.exe")
                }
            })
            .collect()
    }

    pub fn relative_exe(&self, choice: &Path) -> Result<String> {
        let folder = Path::new(&self.folder);
        local_directory(folder)?;
        let file = if choice.is_absolute() {
            choice
                .strip_prefix(folder)
                .map_err(|_| Error::Invalid("Выберите .exe внутри папки игры"))?
        } else {
            choice
        };
        let exe = file
            .to_str()
            .ok_or(Error::Invalid("Недопустимый путь к игре"))?
            .replace('/', "\\");
        scanner::executable_path(folder, &exe)?;
        Ok(exe)
    }

    pub fn resolve(&self) -> Result<CommandLine> {
        let folder = Path::new(&self.folder);
        let relative = self.relative_exe(Path::new(self.exe.trim()))?;
        let game = scanner::executable_path(folder, &relative)?;
        let base = game
            .parent()
            .ok_or(Error::Invalid("Нет папки исполняемого файла"))?;
        let work = self.working_dir.trim();
        let working_dir = if work.is_empty() {
            base.to_owned()
        } else {
            let path = folder.join(work);
            if !scanner::local(&path)
                || path.components().any(|p| matches!(p, Component::ParentDir))
            {
                return Err(Error::Invalid("Недопустимый путь к рабочей папке"));
            }
            if path.try_exists()? {
                local_directory(&path)?;
                path
            } else {
                base.to_owned()
            }
        };
        check_args(&self.args)?;
        let (tool, args) = if self.wrapper.trim().is_empty() || self.locale_method != 0 {
            (game.clone(), self.args.clone())
        } else {
            let tool = tool_path(Path::new(self.wrapper.trim()))?;
            let template = if self.wrapper_args.trim().is_empty() {
                r#""{exe}""#
            } else {
                self.wrapper_args.as_str()
            };
            check_args(template)?;
            let mut args = String::new();
            let exe = game.to_string_lossy();
            let mut rest = template;
            while !rest.is_empty() {
                if let Some(tail) = rest.strip_prefix("{exe}") {
                    args.push_str(&exe);
                    rest = tail;
                } else if let Some(tail) = rest.strip_prefix("{args}") {
                    args.push_str(&self.args);
                    rest = tail;
                } else {
                    let len = rest.chars().next().unwrap().len_utf8();
                    args.push_str(&rest[..len]);
                    rest = &rest[len..];
                }
                if args.len() > 32766 * 3 {
                    return Err(Error::Invalid("Слишком длинные аргументы обёртки"));
                }
            }
            check_args(&args)?;
            let args = args.trim().to_owned();
            (tool, args)
        };
        Ok(CommandLine {
            tool,
            game,
            working_dir,
            args,
        })
    }
}

impl Library {
    pub fn shortcut_title(&self, id: i64) -> Result<String> {
        self.0
            .query_row("SELECT title FROM games WHERE id=?1", [id], |row| {
                row.get::<_, String>(0)
            })
            .map_err(Into::into)
    }

    pub fn game_folder(&self, id: i64) -> Result<PathBuf> {
        let value: String =
            self.0
                .query_row("SELECT folder_path FROM games WHERE id=?1", [id], |row| {
                    row.get(0)
                })?;
        let folder = PathBuf::from(value);
        local_directory(&folder).map_err(|_| {
            Error::Invalid("Папка игры недоступна. Проверьте путь и подключение диска.")
        })?;
        Ok(folder)
    }

    pub fn game_vndb_link(&self, id: i64) -> Result<String> {
        let value: Option<String> =
            self.0
                .query_row("SELECT vndb_id FROM games WHERE id=?1", [id], |row| {
                    row.get(0)
                })?;
        let vn = value.ok_or(Error::Invalid("Привяжите игру к VNDB"))?;
        crate::vndb::check_id(&vn)?;
        Ok(format!("https://vndb.org/{vn}"))
    }

    pub fn launch_options(&self, id: i64) -> Result<LaunchOptions> {
        Ok(self.0.query_row(
            "SELECT folder_path,exe_path,working_dir,launch_args,extra_process_names,
            wrapper_path,wrapper_args,run_as_admin,locale_method,steam_app_id,launch_via_steam,locale
            FROM games WHERE id=?1",
            [id],
            |row| {
                let field = |i: usize| {
                    row.get::<_, Option<String>>(i)
                        .map(Option::unwrap_or_default)
                };
                Ok(LaunchOptions {
                    folder: row.get(0)?,
                    exe: field(1)?,
                    working_dir: field(2)?,
                    args: field(3)?,
                    extra: field(4)?,
                    wrapper: field(5)?,
                    wrapper_args: field(6)?,
                    admin: row.get(7)?,
                    locale_method: row.get(8)?,
                    steam_id: row.get(9)?,
                    via_steam: row.get(10)?,
                    locale: match field(11)?.to_ascii_lowercase().as_str() {
                        "ru-ru" => "ru-RU",
                        _ => "ja-JP",
                    }.into(),
                })
            },
        )?)
    }

    pub fn set_launch_options(&mut self, game: i64, options: &LaunchOptions) -> Result<()> {
        let stale =
            Error::Invalid("Игра запущена или её папка изменилась. Откройте настройки заново.");
        let current = self.launch_options(game)?;
        if options.folder != current.folder {
            return Err(stale);
        }
        let next = options;
        if !(0..=4).contains(&next.locale_method)
            || !matches!(next.locale.as_str(), "ru-RU" | "ja-JP")
        {
            return Err(Error::Invalid(
                "Проверьте выбранную локаль и метод эмуляции",
            ));
        }
        let command = next.resolve()?;
        let folder = Path::new(&next.folder);
        let relative = next.relative_exe(&command.game)?;
        let bytes = command.game.metadata()?.len();
        let fingerprint = scanner::fingerprint(folder, Some(&relative), bytes);
        // Keep the existing engine if the new scan is inconclusive. The
        // executable and its metadata are committed by the same statement.
        let engine = scanner::detect_engine(folder)
            .ok()
            .map(|found| found.name)
            .filter(|name| *name != "Неизвестно");
        if next.extra.contains(['\0', '\\', '/', ':']) || next.extra.len() > 4096 {
            return Err(Error::Invalid(
                "Укажите имена процессов без путей через запятую",
            ));
        }
        let changed = self.0.execute(
            "UPDATE games SET exe_path=?2,working_dir=NULLIF(?3,''),
            launch_args=NULLIF(?4,''),extra_process_names=NULLIF(?5,''),wrapper_path=NULLIF(?6,''),
            wrapper_args=NULLIF(?7,''),run_as_admin=?8,exe_size=?9,fingerprint=?10,is_missing=0,
            locale_method=?12,locale=CASE WHEN ?13='ja-JP' AND IFNULL(locale,'')=''
            THEN locale ELSE ?13 END,launch_via_steam=?14,engine=COALESCE(?15,engine)
            WHERE id=?1 AND folder_path=?11 AND NOT EXISTS
                (SELECT 1 FROM sessions WHERE game_id=?1 AND state=0)",
            params![
                game,
                relative,
                next.working_dir.trim(),
                next.args,
                next.extra.trim(),
                next.wrapper.trim(),
                next.wrapper_args,
                next.admin,
                i64::try_from(bytes).map_err(|_| Error::Invalid("Недоступен размер игры"))?,
                fingerprint,
                next.folder,
                next.locale_method,
                next.locale,
                next.via_steam,
                engine
            ],
        )?;
        if changed != 1 {
            return Err(stale);
        }
        Ok(())
    }
}
