//! Direct process time tracking. Time and input markers are supplied by the platform.
use crate::Settings;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Tracking {
    pub minimize: bool,
    pub restore: bool,
    pub confirm_force_kill: bool,
    pub set_playing: bool,
    pub foreground: bool,
    pub idle_minutes: u64,
    pub min_seconds: i64,
    pub grace: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackingChange {
    Minimize(bool),
    Restore(bool),
    ConfirmForceKill(bool),
    SetPlaying(bool),
    Foreground(bool),
    IdleMinutes(i64),
    MinSeconds(i64),
    Grace(i64),
}

impl Settings {
    pub fn tracking(&self) -> Tracking {
        let toggle = |key: &str| self.0[key].as_bool().unwrap_or(true);
        Tracking {
            minimize: toggle("MinimizeLauncherOnPlay"),
            restore: toggle("RestoreLauncherOnExit"),
            confirm_force_kill: toggle("ConfirmForceKill"),
            set_playing: toggle("SetPlayingStatusOnFirstLaunch"),
            foreground: toggle("CountOnlyWhenForeground"),
            idle_minutes: self.0["IdleTimeoutMinutes"]
                .as_i64()
                .unwrap_or(3)
                .clamp(0, 60) as u64,
            min_seconds: self.0["MinSessionSeconds"]
                .as_i64()
                .unwrap_or(10)
                .clamp(0, 600),
            grace: self.0["ProcessGraceSeconds"]
                .as_i64()
                .unwrap_or(6)
                .clamp(2, 120) as u64,
        }
    }

    pub fn change_tracking(&mut self, change: TrackingChange) {
        use TrackingChange::*;
        match change {
            Minimize(b) => self.0["MinimizeLauncherOnPlay"] = json!(b),
            Restore(b) => self.0["RestoreLauncherOnExit"] = json!(b),
            ConfirmForceKill(b) => self.0["ConfirmForceKill"] = json!(b),
            SetPlaying(b) => self.0["SetPlayingStatusOnFirstLaunch"] = json!(b),
            Foreground(b) => self.0["CountOnlyWhenForeground"] = json!(b),
            IdleMinutes(n) => self.0["IdleTimeoutMinutes"] = json!(n.clamp(0, 60)),
            MinSeconds(n) => self.0["MinSessionSeconds"] = json!(n.clamp(0, 600)),
            Grace(n) => self.0["ProcessGraceSeconds"] = json!(n.clamp(2, 120)),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Playing,
    Background,
    Idle,
    Waiting,
    Finished,
    Text,
    Paused,
}

struct ReadingTimer {
    afk: Duration,
    last: Option<Duration>,
    explicit: bool,
}

pub struct Clock {
    chars: i64,
    lines: i64,
    reading: Option<ReadingTimer>,
    options: Tracking,
    previous: Duration,
    alive: Duration,
    duration: Duration,
    tentative: Duration,
    last_activity: Duration,
    input: Option<u32>,
}

impl Clock {
    pub fn new(options: Tracking, input: Option<u32>) -> Self {
        Self {
            chars: 0,
            lines: 0,
            reading: None,
            options,
            previous: Duration::ZERO,
            alive: Duration::ZERO,
            duration: Duration::ZERO,
            tentative: Duration::ZERO,
            last_activity: Duration::ZERO,
            input,
        }
    }
    /// Seed a fresh clock without making already saved time eligible for an
    /// idle deduction. Input and reading activity start over after a restart.
    pub fn restore(&mut self, seconds: i64, chars: i64, lines: i64) {
        self.duration = Duration::from_secs(seconds.max(0) as u64);
        self.chars = chars.max(0);
        self.lines = lines.max(0);
    }

    pub fn seconds(&self) -> i64 {
        self.duration.as_secs().min(i64::MAX as u64) as i64
    }

    pub fn enable_reading(&mut self, afk: u64) {
        self.reading = Some(ReadingTimer {
            afk: Duration::from_secs(afk.clamp(10, 600)),
            last: None,
            explicit: false,
        });
    }
    pub fn disable_reading(&mut self, now: Duration) {
        if self.reading.take().is_some() {
            self.last_activity = now;
            self.previous = now;
            self.tentative = Duration::ZERO;
        }
    }
    pub fn totals(&self) -> (i64, i64) {
        (self.chars, self.lines)
    }
    pub fn record(&mut self, now: Duration, event: &crate::reading::Update) {
        self.chars = if event.total {
            self.chars.max(event.chars)
        } else {
            self.chars.saturating_add(event.chars.max(0))
        };
        self.lines = self.lines.saturating_add(event.lines.max(0));
        if let Some(timer) = &mut self.reading {
            if timer
                .last
                .is_none_or(|last| now.saturating_sub(last) >= timer.afk)
            {
                self.duration = self.duration.saturating_sub(self.tentative);
                self.previous = self.previous.max(now);
            }
            self.tentative = Duration::ZERO;
            timer.last = Some(now);
            if let Some(sec) = event.seconds.filter(|v| *v > 0.0 && *v <= 3600.0) {
                timer.explicit = true;
                self.duration = self.duration.saturating_add(Duration::from_secs_f64(sec));
            }
        }
    }

    fn reading_tick(&mut self, now: Duration, elapsed: Duration) -> Mode {
        let timer = self.reading.as_ref().expect("reading mode");
        let Some(last) = timer.last else {
            return Mode::Text;
        };
        if now.saturating_sub(last) >= timer.afk {
            self.duration = self.duration.saturating_sub(self.tentative);
            self.tentative = Duration::ZERO;
            return Mode::Paused;
        }
        if !timer.explicit && elapsed <= Duration::from_secs(5) {
            self.duration += elapsed;
            self.tentative += elapsed;
        }
        Mode::Playing
    }

    /// As in GameSession, suspend gaps over five seconds do not count.
    /// Input is only a change marker. No keystrokes or text are needed.
    pub fn tick(
        &mut self,
        now: Duration,
        alive: bool,
        foreground: bool,
        input: Option<u32>,
    ) -> Mode {
        let elapsed = now.saturating_sub(self.previous);
        self.previous = now;
        if !alive {
            return if now.saturating_sub(self.alive) > Duration::from_secs(self.options.grace) {
                Mode::Finished
            } else {
                Mode::Waiting
            };
        }
        self.alive = now;
        if self.reading.is_some() {
            return self.reading_tick(now, elapsed);
        }
        let background = self.options.foreground && !foreground;
        let idle_enabled = self.options.idle_minutes > 0;
        if input != self.input {
            self.last_activity = now;
            self.input = input;
            self.tentative = Duration::ZERO;
        }
        let idle = idle_enabled
            && input.is_some()
            && now.saturating_sub(self.last_activity)
                >= Duration::from_secs(self.options.idle_minutes * 60);
        if idle {
            self.duration = self.duration.saturating_sub(self.tentative);
            self.tentative = Duration::ZERO;
        }
        if background {
            return Mode::Background;
        }
        if idle {
            return Mode::Idle;
        }
        if elapsed <= Duration::from_secs(5) {
            self.duration += elapsed;
            if idle_enabled && input.is_some() {
                self.tentative += elapsed;
            }
        }
        Mode::Playing
    }
}
