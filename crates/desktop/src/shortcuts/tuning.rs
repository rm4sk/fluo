//! In-game edits are session-local until the user explicitly saves an individual profile.
use super::{
    Hub, Session,
    overlay::scene::{Edit, Menu},
};
use crate::{Preview, describe};
use fluo_core::{
    Library, Settings,
    controls::Action,
    scaling::{Item, Options, Profiles},
};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const ALGORITHMS: [&str; 8] = [
    "fsr",
    "anime4k_s",
    "anime4k_m",
    "anime4k_l",
    "lanczos",
    "bicubic",
    "bilinear",
    "nearest",
];
const MODES: [&str; 4] = ["fit", "integer", "stretch", "fill"];
const BAD: &str = "Неизвестный параметр масштабирования";

#[derive(Clone)]
pub(super) struct Live {
    profiles: Arc<Profiles>,
    index: usize,
    pub options: Options,
    saved: Option<Instant>,
    saving: bool,
}
impl Live {
    pub fn reload(profiles: Profiles, previous: Option<&Self>) -> Result<Self, String> {
        let mut next = Self::new(profiles)?;
        if let Some(old) = previous
            && !old.saving
            && next.profiles.active == old.profiles.active
            && let Some(index) = next
                .profiles
                .items
                .iter()
                .position(|p| p.id == old.current().id && p.options == old.current().options)
        {
            next.index = index;
            next.options = old.options.clone();
        }
        Ok(next)
    }
    pub fn new(profiles: Profiles) -> Result<Self, String> {
        let index = profiles
            .items
            .iter()
            .position(|p| p.id == profiles.active)
            .ok_or("Профиль не найден")?;
        let options = profiles.items[index].options.clone();
        options.validate().map_err(describe)?;
        Ok(Self {
            profiles: Arc::new(profiles),
            index,
            options,
            saved: None,
            saving: false,
        })
    }
    pub fn check_enabled(&self) -> Result<(), String> {
        if self.profiles.enabled {
            Ok(())
        } else {
            Err("Масштабирование отключено в общих настройках.".into())
        }
    }

    pub fn auto_start(&self) -> bool {
        self.profiles.enabled && self.options.auto_start
    }

    pub fn current(&self) -> &Item {
        &self.profiles.items[self.index]
    }
    pub fn menu(&self) -> Menu {
        let changed = self.current().options != self.options;
        let name = if changed {
            format!("{} *", self.current().name)
        } else {
            self.current().name.clone()
        };
        Menu {
            name,
            algorithm: ALGORITHMS
                .iter()
                .position(|v| *v == self.options.algorithm)
                .unwrap_or_default(),
            mode: MODES
                .iter()
                .position(|v| *v == self.options.scale_mode)
                .unwrap_or_default(),
            sharpness: (self.options.sharpness * 100.).round() as u8,
            saved: self
                .saved
                .is_some_and(|at| at.elapsed() < Duration::from_secs(2)),
            saving: self.saving,
        }
    }

    fn adjust(&mut self, edit: Edit) -> Result<(), String> {
        if self.saving {
            return Ok(());
        }
        match edit {
            Edit::Previous | Edit::Next | Edit::Reset => {
                let n = self.profiles.items.len();
                let index = match edit {
                    Edit::Previous => (self.index + n - 1) % n,
                    Edit::Next => (self.index + 1) % n,
                    _ => self
                        .profiles
                        .items
                        .iter()
                        .position(|p| p.id == self.profiles.active)
                        .ok_or(BAD)?,
                };
                let params = &self.profiles.items[index].options;
                params.validate().map_err(describe)?;
                self.index = index;
                self.options = params.clone();
            }
            Edit::Mode(i) => self.options.scale_mode = MODES.get(i).ok_or(BAD)?.to_string(),
            Edit::Algorithm(i) => {
                self.options.algorithm = ALGORITHMS.get(i).ok_or(BAD)?.to_string()
            }
            Edit::Sharper | Edit::Softer if self.options.algorithm == "fsr" => {
                let change = if edit == Edit::Sharper { 5. } else { -5. };
                self.options.sharpness =
                    ((self.options.sharpness * 100.).round() + change).clamp(0., 100.) / 100.;
            }
            _ => return Err(BAD.into()),
        }
        self.saved = None;
        Ok(())
    }

    fn persist(&self, app: &Preview, s: &Session) -> Result<Self, String> {
        let _guard = app.read()?;
        if !app
            .shortcuts
            .sessions
            .lock()
            .map_err(describe)?
            .iter()
            .any(|entry| Arc::ptr_eq(&s.bar, &entry.bar))
        {
            return Err("Игра уже закрыта".into());
        }
        let mut db = Library::open(&app.root).map_err(describe)?;
        let layout = s.bar.lock().map_err(describe)?.layout;
        db.save_live_scaling(self.current().id, s.game, &self.options, layout)
            .map_err(describe)?;
        let settings = Settings::load(&app.root).map_err(describe)?;
        let mut next = Self::new(db.scaling(&settings, Some(s.game)).map_err(describe)?)?;
        next.saved = Some(Instant::now());
        Ok(next)
    }
}
impl Session {
    pub(super) fn synchronize(&mut self, hub: &Hub, layout: bool) -> Result<(), String> {
        let live = self.live.as_ref().map_err(Clone::clone)?;
        if layout {
            let item = live.current();
            self.controls = item.controls.clone();
            if self.controls.validate().is_err() {
                self.controls.enabled = false;
            }
            let mut bar = self.bar.lock().map_err(describe)?;
            bar.layout = item.layout;
            if !bar.prefs.enabled
                && let Some(key) = self.controls.keys.get_mut(&Action::ToggleOverlay)
            {
                key.enabled = false;
            }
        }
        if live.profiles.enabled {
            hub.scaler.configure(self.game, &live.options);
        } else {
            self.auto_pending = false;
            hub.scaler.stop(self.game);
        }
        Ok(())
    }
}
pub(super) fn apply(app: &Arc<Preview>, s: &Session, edit: Edit) -> Result<(), String> {
    let hub = &app.shortcuts;
    let mut list = hub.sessions.lock().map_err(describe)?;
    let row = list
        .iter_mut()
        .find(|row| Arc::ptr_eq(&row.bar, &s.bar))
        .ok_or("Игра уже закрыта")?;
    let live = row.live.as_mut().map_err(|e| e.clone())?;
    if live.saving {
        return Ok(());
    }
    if edit != Edit::Save {
        live.adjust(edit)?;
        row.synchronize(
            hub,
            matches!(edit, Edit::Previous | Edit::Next | Edit::Reset),
        )?;
    } else {
        let owner = app.clone();
        let snapshot = live.clone();
        let session = s.clone();
        live.saving = true;
        if let Err(e) = thread::Builder::new()
            .name("fluo-scale-save".into())
            .spawn(move || {
                let result = snapshot.persist(&owner, &session);
                let hub = &owner.shortcuts;
                if let Ok(mut list) = hub.sessions.lock()
                    && let Some(row) = list.iter_mut().find(|r| Arc::ptr_eq(&r.bar, &session.bar))
                    && let Ok(current) = &mut row.live
                    && current.saving
                    && Arc::ptr_eq(&current.profiles, &snapshot.profiles)
                {
                    current.saving = false;
                    match result {
                        Ok(saved) => {
                            row.live = Ok(saved);
                            let _ = row.synchronize(hub, true);
                        }
                        Err(err) => hub.report(session.game, err, false),
                    }
                }
                hub.wake();
            })
        {
            live.saving = false;
            return Err(describe(e));
        }
    }
    drop(list);
    hub.wake();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluo_core::{Library, Settings};
    #[test]
    fn changes_stay_local_until_saved_and_switching_profiles_restores_their_own_values() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut db = Library::open(root).unwrap();
        let settings = Settings::load(root).unwrap();
        let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let mut live = Live::new(db.scaling(&settings, Some(game)).unwrap()).unwrap();
        assert_eq!(live.current().id, 1);
        assert!(live.current().controls.enabled);
        assert_eq!(live.current().layout.opacity, 0.85);
        for _ in 0..30 {
            live.adjust(Edit::Sharper).unwrap();
        }
        assert_eq!(live.options.sharpness, 1.);
        live.adjust(Edit::Algorithm(7)).unwrap();
        live.adjust(Edit::Mode(1)).unwrap();
        assert_eq!(live.options.algorithm, "nearest");
        assert_eq!(live.options.scale_mode, "integer");
        assert_eq!(db.game_scaling(&settings, game).unwrap().algorithm, "fsr");
        assert!(live.adjust(Edit::Algorithm(9)).is_err());
        assert_eq!(live.options.algorithm, "nearest");
        live.adjust(Edit::Next).unwrap();
        let id = live.current().id;
        assert_ne!(id, 1);
        live.adjust(Edit::Previous).unwrap();
        assert_eq!(live.options.algorithm, "fsr");
        assert_eq!(live.options.sharpness, 0.3);
        live.adjust(Edit::Previous).unwrap();
        assert_ne!(live.current().id, 1);
        live.adjust(Edit::Reset).unwrap();
        assert_eq!(live.current().id, 1);
    }

    #[test]
    fn disabled_scaling_prevents_every_launch_while_preserving_live_edits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut db = Library::open(root).unwrap();
        let mut settings = Settings::load(root).unwrap();
        let game = db.add_game("Demo", r"Z:\Fake", "test.exe").unwrap();
        let mut live = Live::new(db.scaling(&settings, Some(game)).unwrap()).unwrap();
        live.options.auto_start = true;
        live.adjust(Edit::Algorithm(7)).unwrap();
        assert!(live.auto_start());
        settings.save_upscaler_enabled(root, false).unwrap();
        let off = Live::reload(db.scaling(&settings, Some(game)).unwrap(), Some(&live)).unwrap();
        assert!(!off.auto_start());
        assert!(off.check_enabled().is_err());
        assert_eq!(off.options, live.options);
        settings.save_upscaler_enabled(root, true).unwrap();
        let on = Live::reload(db.scaling(&settings, Some(game)).unwrap(), Some(&off)).unwrap();
        assert!(on.check_enabled().is_ok());
        assert!(on.auto_start());
        assert_eq!(on.options, live.options);
    }
}
