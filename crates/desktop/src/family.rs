use std::collections::{HashMap, HashSet};

pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

struct Identity {
    name: String,
    parent: u32,
    last: u64,
    started: Option<i128>,
}

/// A parent may finish before the next sample. Windows can reuse its PID
/// while older, unrelated processes still report it as their parent.
pub struct Family {
    known: HashMap<u32, Identity>,
    extra: HashSet<String>,
    started: fn(u32) -> Option<i128>,
}

impl Family {
    #[cfg(test)]
    fn new(root: u32, extra: Vec<String>) -> Self {
        Self::tracked(root, extra, None, |_| None)
    }

    pub fn tracked(
        root: u32,
        extra: Vec<String>,
        root_start: Option<i128>,
        started: fn(u32) -> Option<i128>,
    ) -> Self {
        let mut family = Self {
            known: HashMap::new(),
            extra: extra.into_iter().collect(),
            started,
        };
        family.remember(root, 0, root_start);
        family
    }

    pub fn attach(&mut self, pid: u32, now: u64) {
        self.remember(pid, now, None);
    }

    fn remember(&mut self, pid: u32, now: u64, started: Option<i128>) {
        if pid > 4 && pid != std::process::id() {
            self.known.entry(pid).or_insert_with(|| Identity {
                name: String::new(),
                parent: 0,
                last: now,
                started: started.or_else(|| (self.started)(pid)),
            });
        }
    }

    pub fn follow(&mut self, rows: &[Process], now: u64) -> HashSet<u32> {
        self.known
            .retain(|_, entry| now.saturating_sub(entry.last) <= 15);
        let mut live = HashSet::new();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        // Query timestamps only for tracked processes and possible descendants.
        // One observation per candidate per sample, including multi-level trees.
        let mut times = HashMap::new();
        let mut birth = |pid| *times.entry(pid).or_insert_with(|| (self.started)(pid));
        for row in rows {
            if row.pid == 0 || row.pid == 4 || row.pid == std::process::id() {
                continue;
            }
            if self.known.get(&row.pid).is_some_and(|entry| {
                (!entry.name.is_empty() && (entry.name != row.name || entry.parent != row.parent))
                    || entry
                        .started
                        .zip(birth(row.pid))
                        .is_some_and(|(past, current)| past != current)
            }) {
                self.known.remove(&row.pid);
            }
            if self.known.contains_key(&row.pid)
                || (!self.extra.is_empty() && self.extra.contains(&row.name.to_lowercase()))
            {
                live.insert(row.pid);
            }
            if ![
                "conhost.exe",
                "werfault.exe",
                "explorer.exe",
                "cmd.exe",
                "dllhost.exe",
                "fluo.upscaler.exe",
            ]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&row.name))
            {
                children.entry(row.parent).or_default().push(row.pid);
            }
        }
        let mut queue: Vec<_> = self.known.keys().chain(live.iter()).copied().collect();
        while let Some(pid) = queue.pop() {
            if let Some(descendants) = children.remove(&pid) {
                let parent_start = self
                    .known
                    .get(&pid)
                    .and_then(|entry| entry.started)
                    .or_else(|| birth(pid));
                for child in descendants {
                    if parent_start.is_some_and(|parent| birth(child).is_none_or(|t| t < parent)) {
                        continue;
                    }
                    if live.insert(child) {
                        queue.push(child);
                    }
                }
            }
        }
        for row in rows.iter().filter(|row| live.contains(&row.pid)) {
            let started =
                birth(row.pid).or_else(|| self.known.get(&row.pid).and_then(|entry| entry.started));
            self.known.insert(
                row.pid,
                Identity {
                    name: row.name.clone(),
                    parent: row.parent,
                    last: now,
                    started,
                },
            );
        }
        live
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(pid: u32, parent: u32, name: &str) -> Process {
        Process {
            pid,
            parent,
            name: name.to_owned(),
        }
    }
    #[test]
    fn track_children_after_parent_exit_and_filter_system_helpers() {
        let mut tree = Family::new(100, vec!["reader.exe".into()]);
        let first = vec![
            row(102, 101, "render.exe"),
            row(101, 100, "game.exe"),
            row(103, 100, "conhost.exe"),
            row(104, 1, "reader.exe"),
            row(105, 100, "Fluo.Upscaler.exe"),
            row(106, 0, "other.exe"),
        ];
        assert_eq!(tree.follow(&first, 1), HashSet::from([101, 102, 104]));
        assert_eq!(
            tree.follow(&[row(107, 101, "restart.exe")], 9),
            HashSet::from([107])
        );
        assert!(
            tree.follow(&[row(108, 101, "unrelated.exe")], 25)
                .is_empty()
        );
    }
    #[test]
    fn pid_reuse_does_not_count_an_unrelated_program() {
        let mut tree = Family::new(100, vec![]);
        assert!(tree.follow(&[row(101, 100, "game.exe")], 1).contains(&101));
        assert!(
            tree.follow(
                &[row(101, 1, "different.exe"), row(102, 101, "helper.exe")],
                3
            )
            .is_empty()
        );
    }
    #[test]
    fn old_orphan_does_not_extend_a_new_short_session_with_a_recycled_root_pid() {
        let mut tree = Family::tracked(100, vec![], Some(500), |pid| match pid {
            101 => Some(100),
            102 => Some(900),
            103 => Some(501),
            104 => Some(502),
            _ => None,
        });
        // The root was created at tick 500 and already exited. PID 101 was
        // spawned by a previous owner of 100. Only PID 103 is a real child.
        let rows = [
            row(101, 100, "other.exe"),
            row(102, 101, "renderer.exe"),
            row(103, 100, "game.exe"),
            row(104, 103, "helper.exe"),
        ];
        let ids = tree.follow(&rows, 1);
        assert_eq!(ids, HashSet::from([103, 104]));
        assert!(tree.follow(&rows[..2], 2).is_empty());
    }
    #[test]
    fn same_named_reused_root_and_older_grandchildren_are_not_counted() {
        let mut tree = Family::tracked(100, vec![], Some(500), |pid| match pid {
            100 => Some(500),
            101 => Some(700),
            102 => Some(600),
            103 => Some(701),
            _ => None,
        });
        let rows = [
            row(100, 1, "game.exe"),
            row(101, 100, "worker.exe"),
            row(102, 101, "stale.exe"),
            row(103, 101, "renderer.exe"),
        ];
        assert_eq!(tree.follow(&rows, 0), HashSet::from([100, 101, 103]));
        tree.started = |_| Some(800);
        assert!(tree.follow(&rows, 1).is_empty());
    }
    #[test]
    fn extras_cannot_match_the_launcher_itself() {
        let mut tree = Family::new(100, vec!["fluo.exe".into()]);
        let rows = [
            row(std::process::id(), 0, "fluo.exe"),
            row(0, 0, "fluo.exe"),
            row(4, 0, "fluo.exe"),
        ];
        assert!(tree.follow(&rows, 0).is_empty());
    }

    #[test]
    fn detached_game_does_not_consider_the_steam_client_or_system_children_active() {
        let mut tree = Family::new(0, vec![]);
        let rows = [
            row(100, 0, "steam.exe"),
            row(101, 100, "game.exe"),
            row(102, 100, "helper.exe"),
            row(103, 101, "render.exe"),
        ];
        assert!(tree.follow(&rows, 0).is_empty());
        tree.attach(101, 1);
        assert_eq!(tree.follow(&rows, 1), HashSet::from([101, 103]));
    }
}
