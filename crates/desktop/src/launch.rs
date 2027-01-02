mod recovery;
use crate::{
    describe,
    family::Family,
    reading::{Hub, Status, Subscription},
    windows,
};
use fluo_core::{
    Library, Settings,
    tracking::{Clock, Mode, Tracking},
};
pub(crate) use recovery::{Resume, recover, resume};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub enum Event {
    Processes(Vec<u32>),
    Started {
        direct: Option<windows::DirectGame>,
        changed: bool,
        minimize: bool,
        restore: bool,
    },
    Tick {
        seconds: i64,
        mode: Mode,
        chars: i64,
        lines: i64,
        reader: Status,
    },
}

pub fn run(
    root: &Path,
    game: i64,
    hub: &Hub,
    primary_minimized: impl Fn() -> bool,
    mut notify: impl FnMut(Event),
) -> Result<bool, String> {
    let mut db = Library::open(root).map_err(describe)?;
    let settings = Settings::load(root).map_err(describe)?;
    let policy = settings.tracking();
    let options = db.launch_options(game).map_err(describe)?;
    let tools = windows::locale::for_game(settings.locale_tools(), &options);
    let command = options.resolve_with_locale(&tools).map_err(describe)?;
    let id = db
        .start_session(game, &command.game.to_string_lossy())
        .map_err(describe)?;
    let steam = options.steam_request().is_some_and(windows::start_steam);
    let started = if steam {
        notify(Event::Tick {
            seconds: 0,
            mode: Mode::Waiting,
            chars: 0,
            lines: 0,
            reader: Status::default(),
        });
        wait_for_game(&command.game, Duration::from_secs(120)).map(|pid| (None, pid))
    } else {
        windows::spawn(&command, options.admin).map(|child| {
            let pid = child.id();
            (Some(child), pid)
        })
    };
    let (child, pid) = match started {
        Ok(started) => started,
        Err(error) => {
            db.cancel_start(id).map_err(describe)?;
            return Err(error);
        }
    };
    let changed = policy.set_playing && db.mark_playing(id).unwrap_or(false);
    notify(Event::Started {
        direct: match &child {
            Some(windows::Running::Direct(process)) if command.tool == command.game => {
                Some(process.clone())
            }
            _ => None,
        },
        changed,
        minimize: policy.minimize,
        restore: policy.restore,
    });
    notify(Event::Processes(vec![pid]));
    let family = Family::tracked(
        pid,
        options.extra_names(),
        child.as_ref().and_then(windows::Running::started),
        windows::process_started,
    );
    let expected = (steam || command.tool != command.game).then_some(command.game.as_path());
    let watch = Watch {
        child,
        family,
        expected,
        reader: hub.join(root, id, &options.folder, &command.game),
        primary_minimized: &primary_minimized,
        counters: (0, 0, 0),
    };
    with_session(&mut db, id, |db| track(db, id, watch, policy, &mut notify))
}

fn with_session(
    db: &mut Library,
    id: i64,
    monitor: impl FnOnce(&mut Library) -> Result<bool, String>,
) -> Result<bool, String> {
    let result = monitor(db);
    if result.is_err() {
        // A setup or sampling failure must not block further launches until restart.
        // Recover only the last durable heartbeat, never an estimated exit time.
        if let Ok(rows) = db.interrupted_sessions()
            && let Some(s) = rows.iter().find(|s| s.id == id)
        {
            let _ = db.finish_session(id, s.seconds, s.chars, s.lines, true);
        }
    }
    result
}

fn game_process(rows: &[crate::family::Process], game: &Path) -> Option<u32> {
    let name = game.file_name()?.to_str()?.to_lowercase();
    rows.iter()
        .find(|row| row.name.to_lowercase() == name && windows::same_image(row.pid, game))
        .map(|row| row.pid)
}

fn wait_for_game(game: &Path, timeout: Duration) -> Result<u32, String> {
    let started = Instant::now();
    loop {
        if let Ok(rows) = windows::processes()
            && let Some(pid) = game_process(&rows, game)
        {
            return Ok(pid);
        }
        if started.elapsed() >= timeout {
            return Err("Не удалось дождаться запуска игры через Steam. Проверьте исполняемый файл или выберите прямой запуск.".into());
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn input(policy: Tracking) -> Option<u32> {
    if policy.idle_minutes == 0 {
        None
    } else {
        windows::last_input()
    }
}

struct Watch<'a> {
    child: Option<windows::Running>,
    family: Family,
    expected: Option<&'a Path>,
    reader: Option<Subscription<'a>>,
    primary_minimized: &'a dyn Fn() -> bool,
    counters: (i64, i64, i64),
}

fn track(
    db: &mut Library,
    id: i64,
    watch: Watch<'_>,
    policy: Tracking,
    notify: &mut impl FnMut(Event),
) -> Result<bool, String> {
    let Watch {
        mut child,
        mut family,
        expected,
        reader,
        primary_minimized,
        counters: (seconds, chars, lines),
    } = watch;
    let start = Instant::now();
    let mut clock = Clock::new(policy, input(policy));
    clock.restore(seconds, chars, lines);
    if let Some(sub) = &reader {
        sub.configure(&mut clock);
    }
    let mut saved = seconds;
    let mut last_beat = Duration::ZERO;
    let mut last = None;
    loop {
        thread::sleep(Duration::from_millis(500));
        let elapsed = start.elapsed();
        let direct = match child.as_mut() {
            Some(p) => p.alive().map_err(describe)?,
            None => false,
        };
        let owner = if policy.foreground || reader.is_some() {
            windows::foreground()
        } else {
            None
        };
        let (alive, active) = match windows::processes() {
            Ok(rows) => {
                if let Some(game) = expected
                    && let Some(pid) = game_process(&rows, game)
                {
                    family.attach(pid, elapsed.as_secs());
                }
                let ids = family.follow(&rows, elapsed.as_secs());
                notify(Event::Processes(ids.iter().copied().collect()));
                (
                    direct || !ids.is_empty(),
                    owner.is_some_and(|id| ids.contains(&id)),
                )
            }
            Err(_) => {
                notify(Event::Processes(Vec::new()));
                (
                    direct,
                    child.as_ref().is_some_and(|p| owner == Some(p.id())),
                )
            }
        };
        let source = reader
            .as_ref()
            .map(|sub| sub.sample(elapsed, alive, active, &mut clock))
            .unwrap_or_default();
        let (chars, lines) = clock.totals();
        // A dialog can keep the game's PID in the foreground after its
        // main window was minimized. Text events still route by process.
        let foreground = active && (!policy.foreground || !primary_minimized());
        let mode = clock.tick(elapsed, alive, foreground, input(policy));
        let seconds = clock.seconds();
        if seconds < saved {
            db.adjust_time(id, saved, seconds).map_err(describe)?;
            saved = seconds;
        }
        if mode == Mode::Finished {
            return db
                .complete_tracked(id, seconds, chars, lines, policy.min_seconds)
                .map_err(describe);
        }
        if last != Some((seconds, mode, chars, lines, source)) {
            notify(Event::Tick {
                seconds,
                mode,
                chars,
                lines,
                reader: source,
            });
            last = Some((seconds, mode, chars, lines, source));
        }
        if elapsed.saturating_sub(last_beat) >= Duration::from_secs(5) {
            db.heartbeat(id, seconds, chars, lines).map_err(describe)?;
            saved = seconds;
            last_beat = elapsed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn quick_session(root: &Path, minimum: i64) {
        std::fs::write(
            root.join("settings.json"),
            serde_json::json!({
                "MinSessionSeconds":minimum,"ProcessGraceSeconds":2,
                "IdleTimeoutMinutes":0,"CountOnlyWhenForeground":false
            })
            .to_string(),
        )
        .unwrap();
    }

    #[test]
    fn short_process_can_be_ignored_without_losing_first_launch_status() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Library::open(dir.path()).unwrap();
        let system =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let game = db
            .add_game("Clock", system.to_str().unwrap(), "hostname.exe")
            .unwrap();
        quick_session(dir.path(), 10);
        let mut started = false;
        assert!(
            !run(
                dir.path(),
                game,
                &Hub::default(),
                || false,
                |e| {
                    if let Event::Started { changed, .. } = e {
                        started = changed;
                    }
                }
            )
            .unwrap()
        );
        assert!(started);
        let snapshot = db.snapshot().unwrap();
        assert_eq!(snapshot.games[0].status, 1);
        assert!(snapshot.games[0].last_played.is_none());
        assert!(snapshot.sessions.is_empty());
    }

    #[test]
    fn runs_a_real_short_lived_program_and_closes_its_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Library::open(dir.path()).unwrap();
        let system =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let game = db
            .add_game("Clock", system.to_str().unwrap(), "hostname.exe")
            .unwrap();
        quick_session(dir.path(), 0);
        let started = Instant::now();
        assert!(
            run(
                dir.path(),
                game,
                &Hub::default(),
                || false,
                |_| {
                    assert!(
                        started.elapsed() < Duration::from_secs(30),
                        "short test process remained active"
                    );
                }
            )
            .unwrap()
        );
        let view = db.snapshot().unwrap();
        assert_eq!(view.sessions.len(), 1);
        assert_eq!(view.sessions[0].state, 1);
        assert!(view.sessions[0].end.is_some());
    }
    #[test]
    fn a_failed_start_never_counts_as_playtime() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Library::open(dir.path()).unwrap();
        let game = db
            .add_game("Missing", dir.path().to_str().unwrap(), "missing.exe")
            .unwrap();
        assert!(run(dir.path(), game, &Hub::default(), || false, |_| {}).is_err());
        std::fs::write(dir.path().join("missing.exe"), b"invalid binary").unwrap();
        assert!(run(dir.path(), game, &Hub::default(), || false, |_| {}).is_err());
        assert!(db.snapshot().unwrap().sessions.is_empty());
    }

    #[test]
    fn runs_the_executable_discovered_below_a_game_root() {
        let d = tempfile::tempdir().unwrap();
        let mut db = Library::open(d.path()).unwrap();
        let root = d.path().join("Library");
        let bin = root.join("Game").join("Bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("hostname.exe");
        std::fs::copy(exe, bin.join("game.exe")).unwrap();
        let options = fluo_core::scanner::ScanOptions {
            roots: vec![root],
            excluded: vec![],
            depth: 3,
        };
        let plan = db.preview_scan(&options, || false).unwrap();
        db.apply_scan(
            &plan,
            &[fluo_core::scanner::Selection {
                row: 0,
                exe: Some(0),
            }],
        )
        .unwrap();
        let id = db.snapshot().unwrap().games[0].id;
        quick_session(d.path(), 0);
        assert!(run(d.path(), id, &Hub::default(), || false, |_| {}).unwrap());
        assert_eq!(db.snapshot().unwrap().sessions[0].state, 1);
    }

    #[test]
    fn only_a_matching_executable_can_end_the_steam_wait() {
        let d = tempfile::tempdir().unwrap();
        let other = d
            .path()
            .join(std::env::current_exe().unwrap().file_name().unwrap());
        std::fs::write(&other, []).unwrap();
        assert!(wait_for_game(&other, Duration::ZERO).is_err());
        let this = std::env::current_exe().unwrap();
        assert_eq!(
            wait_for_game(&this, Duration::from_secs(2)).unwrap(),
            std::process::id()
        );
    }
    #[test]
    fn never_launch_a_renamed_program_from_the_steam_registry_value() {
        let d = tempfile::tempdir().unwrap();
        let other = d.path().join("other.exe");
        std::fs::write(&other, []).unwrap();
        assert!(windows::steam_target(&other, false).is_none());
        let steam = d.path().join("Steam.exe");
        std::fs::write(&steam, []).unwrap();
        assert_eq!(windows::steam_target(&steam, false), Some(steam));
        assert!(windows::steam_target(d.path(), true).is_some());
        assert!(windows::steam_target(Path::new("steam.exe"), false).is_none());
    }
}
