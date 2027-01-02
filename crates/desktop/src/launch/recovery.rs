//! Only the live profile can reconnect a session. A staged restore never
//! subscribes to a process, even if its backup came from this machine.
use super::{Event, Watch, track, with_session};
use crate::{
    describe,
    family::{Family, Process},
    reading::Hub,
    windows::{self, Running},
};
use fluo_core::{InterruptedSession, Library, Settings, launch::LaunchOptions, tracking::Tracking};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) struct Resume {
    pub(crate) row: InterruptedSession,
    pub(crate) process: Running,
    path: PathBuf,
    folder: String,
    extra: Vec<String>,
    heartbeat: OffsetDateTime,
}

fn time_window(row: &InterruptedSession) -> Option<(OffsetDateTime, OffsetDateTime)> {
    let start = OffsetDateTime::parse(&row.start, &Rfc3339).ok()?;
    let beat = OffsetDateTime::parse(&row.heartbeat, &Rfc3339).ok()?;
    (beat >= start).then_some((start, beat))
}

fn candidate(
    db: &Library,
    row: &InterruptedSession,
    rows: &[Process],
    claimed: &HashSet<u32>,
) -> Option<(Running, PathBuf, LaunchOptions, OffsetDateTime)> {
    let (start, beat) = time_window(row)?;
    let options = db.launch_options(row.game).ok()?;
    let relative = options.relative_exe(Path::new(options.exe.trim())).ok()?;
    let path = Path::new(&options.folder).join(relative);
    let same = |s: &str| s.replace('/', "\\").to_lowercase();
    if same(row.exe.as_deref()?) != same(path.to_str()?) {
        return None;
    }
    let name = path.file_name()?.to_str()?.to_lowercase();
    for item in rows {
        if item.pid <= 4
            || item.pid == std::process::id()
            || claimed.contains(&item.pid)
            || item.name.to_lowercase() != name
        {
            continue;
        }
        if let Some((process, created)) = windows::existing_game(item.pid, &path)
            && created >= start.unix_timestamp_nanos() - 1_000_000
            && created <= beat.unix_timestamp_nanos() + 1_000_000
        {
            return Some((process, path, options, beat));
        }
    }
    None
}

pub(crate) fn recover(db: &mut Library, live: bool) -> fluo_core::Result<BTreeMap<i64, Resume>> {
    let mut pending = BTreeMap::new();
    let interrupted = db.interrupted_sessions()?;
    let rows = if live && !interrupted.is_empty() {
        windows::processes().unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut claimed = HashSet::new();
    for row in interrupted {
        if !rows.is_empty()
            && !pending.contains_key(&row.game)
            && let Some((process, path, options, heartbeat)) = candidate(db, &row, &rows, &claimed)
        {
            claimed.insert(process.id());
            pending.insert(
                row.game,
                Resume {
                    row,
                    process,
                    path,
                    extra: options.extra_names(),
                    folder: options.folder,
                    heartbeat,
                },
            );
        } else {
            db.finish_session(row.id, row.seconds, row.chars, row.lines, true)?;
        }
    }
    Ok(pending)
}

fn offline_seconds(policy: Tracking, reading: bool, elapsed: time::Duration) -> i64 {
    if policy.foreground || policy.idle_minutes > 0 || reading {
        return 0;
    }
    elapsed.whole_seconds().max(0)
}

pub(crate) fn resume(
    root: &Path,
    pending: Resume,
    hub: &Hub,
    primary_minimized: impl Fn() -> bool,
    mut notify: impl FnMut(Event),
) -> Result<bool, String> {
    let Resume {
        row,
        mut process,
        path,
        folder,
        extra,
        heartbeat,
    } = pending;
    let mut db = Library::open(root).map_err(describe)?;
    with_session(&mut db, row.id, |db| {
        if !process.alive().unwrap_or(false) {
            db.finish_session(row.id, row.seconds, row.chars, row.lines, true)
                .map_err(describe)?;
            return Ok(true);
        }
        let settings = Settings::load(root).map_err(describe)?;
        let policy = settings.tracking();
        let gap = offline_seconds(
            policy,
            settings.reading().mode,
            OffsetDateTime::now_utc() - heartbeat,
        );
        let seconds = row.seconds.saturating_add(gap);
        db.heartbeat(row.id, seconds, row.chars, row.lines)
            .map_err(describe)?;
        let pid = process.id();
        notify(Event::Started {
            direct: None,
            changed: false,
            minimize: false,
            restore: false,
        });
        notify(Event::Processes(vec![pid]));
        let watch = Watch {
            family: Family::tracked(pid, extra, process.started(), windows::process_started),
            child: Some(process),
            expected: None,
            reader: hub.join(root, row.id, &folder, &path),
            primary_minimized: &primary_minimized,
            counters: (seconds, row.chars, row.lines),
        };
        track(db, row.id, watch, policy, &mut notify)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_away_requires_continuous_unfiltered_tracking() {
        let dir = tempfile::tempdir().unwrap();
        let mut policy = Settings::load(dir.path()).unwrap().tracking();
        let gap = time::Duration::seconds(107);
        policy.foreground = false;
        policy.idle_minutes = 0;
        assert_eq!(offline_seconds(policy, false, gap), 107);
        assert_eq!(offline_seconds(policy, false, -gap), 0);
        assert_eq!(offline_seconds(policy, true, gap), 0);
        policy.foreground = true;
        assert_eq!(offline_seconds(policy, false, gap), 0);
        policy.foreground = false;
        policy.idle_minutes = 5;
        assert_eq!(offline_seconds(policy, false, gap), 0);
    }
}
