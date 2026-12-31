//! Стан усієї програми: пристрої, налаштування, сповіщення. Про вікна тут нічого немає.

use crate::system;
use hub_core::battery::{LowBattery, LowBatteryWatch};
use hub_core::conflicts::{self, Conflict};
use hub_core::journal::Journal;
use hub_core::settings::{Settings, Store};
use hub_core::sim::{Mode, Scenario};
use hub_core::worker::{Device, Pace, Worker};
use hub_core::{Details, DeviceKind, DeviceState};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

const MAX_THRESHOLDS: usize = 3;

/// Що змінилося. Слухач лише перемальовує, стан бере зі `snapshot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Changed,
    Low(LowBattery),
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub devices: Vec<DeviceState>,
    pub settings: Settings,
    pub autostart: bool,
    pub conflicts: Vec<Conflict>,
    /// Сценарії імітації. `None` - пристрої справжні.
    pub sim: Option<BTreeMap<DeviceKind, Scenario>>,
}

struct Inner {
    devices: BTreeMap<DeviceKind, DeviceState>,
    settings: Settings,
    conflicts: Vec<Conflict>,
    low: LowBatteryWatch,
    /// Автозапуск в імітації: справжній реєстр не чіпаємо.
    sim_autostart: bool,
}

type Listener = Box<dyn Fn(Event) + Send + Sync>;

pub struct Hub {
    pub mode: Mode,
    store: Store,
    inner: Mutex<Inner>,
    workers: OnceLock<BTreeMap<DeviceKind, Worker>>,
    listener: OnceLock<Listener>,
}

/// Папка даних. `HUB_DATA_DIR` - для перевірок, імітація має власну, щоб не зачепити справжні налаштування.
pub fn data_dir(mode: &Mode) -> PathBuf {
    if let Some(dir) = std::env::var_os("HUB_DATA_DIR") {
        return dir.into();
    }
    let base = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DeviceHub");
    if mode.is_sim() {
        base.join("sim")
    } else {
        base
    }
}

impl Hub {
    pub fn new(mode: Mode, folder: PathBuf) -> Self {
        let store = Store::new(folder);
        let inner = Inner {
            devices: DeviceKind::ALL
                .into_iter()
                .map(|k| (k, DeviceState::new(k)))
                .collect(),
            settings: store.load(),
            conflicts: Vec::new(),
            low: LowBatteryWatch::default(),
            sim_autostart: false,
        };
        Self {
            mode,
            store,
            inner: Mutex::new(inner),
            workers: OnceLock::new(),
            listener: OnceLock::new(),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, event: Event) {
        if let Some(listener) = self.listener.get() {
            listener(event);
        }
    }

    /// Запускає потоки пристроїв. Викликати один раз.
    pub fn start(self: &Arc<Self>, listener: Listener) {
        let _ = self.listener.set(listener);
        self.check_conflicts();
        let journal = Journal::default();
        let seen = self.settings().keyboard_seen;
        let workers = DeviceKind::ALL.into_iter().map(|kind| {
            let (journal, sim) = (journal.clone(), self.mode.sim(kind));
            let device: Box<dyn Device> = match kind {
                DeviceKind::Mouse => Box::new(dev_razer::mouse(journal, sim)),
                DeviceKind::Buds => Box::new(dev_oppo::buds(journal, sim)),
                DeviceKind::Keyboard => Box::new(dev_aula::keyboard(seen, sim)),
            };
            let hub = Arc::downgrade(self);
            let report = move |state| {
                if let Some(hub) = hub.upgrade() {
                    hub.received(state);
                }
            };
            (kind, Worker::spawn(device, Pace::default(), report))
        });
        let _ = self.workers.set(workers.collect());
    }

    fn received(&self, state: DeviceState) {
        let recognised = matches!(&state.details, Some(Details::Keyboard(k)) if k.confirmed);
        let low = {
            let mut inner = self.inner();
            let Inner {
                settings,
                low,
                devices,
                ..
            } = &mut *inner;
            let alert = low
                .update(&state, &settings.low_thresholds)
                .filter(|_| settings.low_battery);
            devices.insert(state.kind, state);
            alert
        };
        if recognised && !self.settings().keyboard_seen {
            let _ = self.change(|s| s.keyboard_seen = true);
        }
        self.emit(Event::Changed);
        self.check_conflicts();
        if let Some(low) = low {
            self.emit(Event::Low(low));
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let autostart = self.autostart();
        let sim = self.mode.is_sim().then(|| {
            DeviceKind::ALL
                .into_iter()
                .filter_map(|k| Some((k, self.mode.sim(k)?.get())))
                .collect()
        });
        let inner = self.inner();
        Snapshot {
            devices: inner.devices.values().cloned().collect(),
            settings: inner.settings.clone(),
            autostart,
            conflicts: inner.conflicts.clone(),
            sim,
        }
    }

    pub fn settings(&self) -> Settings {
        self.inner().settings.clone()
    }

    /// Перечитати всі пристрої: подія Windows, прохання власника, вихід зі сну.
    pub fn refresh(&self) {
        self.check_conflicts();
        for worker in self.workers.get().into_iter().flat_map(BTreeMap::values) {
            worker.refresh();
        }
    }

    /// Чи не запущено програми, що звертаються до тих самих пристроїв. Вони можуть з'явитися будь-коли.
    pub fn check_conflicts(&self) {
        if self.mode.is_sim() {
            return;
        }
        let found = conflicts::running();
        let mut inner = self.inner();
        let changed = inner.conflicts != found;
        inner.conflicts = found;
        drop(inner);
        if changed {
            self.emit(Event::Changed);
        }
    }

    fn change(&self, edit: impl FnOnce(&mut Settings)) -> Result<(), &'static str> {
        {
            let mut inner = self.inner();
            let mut next = inner.settings.clone();
            edit(&mut next);
            tidy(&mut next.low_thresholds);
            if next == inner.settings {
                return Ok(());
            }
            // Під замком, щоб два записи не переплуталися. Не збереглося - не застосовуємо.
            self.store.save(&next).map_err(|_| "settings")?;
            inner.settings = next;
        }
        self.emit(Event::Changed);
        Ok(())
    }

    /// Змінює лише передані поля, решту лишає як є.
    pub fn patch(
        &self,
        patch: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), &'static str> {
        let mut value = serde_json::to_value(self.settings()).map_err(|_| "settings")?;
        for (key, new) in patch {
            // Службові поля інтерфейс не змінює, незнайомі - помилка.
            match value.get_mut(&key) {
                Some(old) if !["schema", "keyboardSeen"].contains(&key.as_str()) => *old = new,
                _ => return Err("settings"),
            }
        }
        let next: Settings = serde_json::from_value(value).map_err(|_| "settings")?;
        self.change(|s| {
            *s = Settings {
                keyboard_seen: s.keyboard_seen,
                ..next
            }
        })
    }

    pub fn set_block_offset(&self, offset: i32) {
        let _ = self.change(|s| s.block_offset = Some(offset));
    }

    fn autostart(&self) -> bool {
        if self.mode.is_sim() {
            self.inner().sim_autostart
        } else {
            system::autostart()
        }
    }

    pub fn set_autostart(&self, on: bool) -> Result<(), &'static str> {
        if self.mode.is_sim() {
            self.inner().sim_autostart = on;
        } else {
            system::set_autostart(on).map_err(|_| "autostart")?;
        }
        self.emit(Event::Changed);
        Ok(())
    }

    /// Змінює сценарій імітації. Для справжніх пристроїв нічого не робить.
    pub fn set_scenario(&self, kind: DeviceKind, scenario: Scenario) {
        let Some(handle) = self.mode.sim(kind) else {
            return;
        };
        handle.set(scenario);
        if let Some(worker) = self.workers.get().and_then(|w| w.get(&kind)) {
            worker.refresh();
        }
        self.emit(Event::Changed);
    }
}

/// Пороги: від більшого до меншого, без повторів і крайніх значень.
fn tidy(thresholds: &mut Vec<u8>) {
    thresholds.retain(|t| (1..=90).contains(t));
    thresholds.sort_unstable_by(|a, b| b.cmp(a));
    thresholds.dedup();
    thresholds.truncate(MAX_THRESHOLDS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::Link;
    use hub_core::settings::Theme;
    use serde_json::json;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    fn hub(name: &str, sim: &str) -> (Arc<Hub>, Receiver<Event>) {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-hub")
            .join(name);
        let _ = std::fs::remove_dir_all(&folder);
        let hub = Arc::new(Hub::new(Mode::parse(sim).unwrap(), folder));
        let (tx, rx) = channel();
        hub.start(Box::new(move |e| {
            let _ = tx.send(e);
        }));
        (hub, rx)
    }

    fn wait(hub: &Hub, what: &str, ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let start = Instant::now();
        loop {
            let s = hub.snapshot();
            if ready(&s) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn link(s: &Snapshot, kind: DeviceKind) -> Link {
        s.devices.iter().find(|d| d.kind == kind).unwrap().link
    }

    #[test]
    fn one_device_disappears_and_returns_without_touching_the_others() {
        let (hub, _rx) = hub("return", "mouse,buds,keyboard");
        let all = |l| move |s: &Snapshot| s.devices.iter().all(|d| d.link == l);
        wait(&hub, "all ready", all(Link::Ready));
        hub.set_scenario(DeviceKind::Buds, Scenario::Absent);
        let s = wait(&hub, "buds gone", |s| {
            link(s, DeviceKind::Buds) == Link::Absent
        });
        assert_eq!(
            (link(&s, DeviceKind::Mouse), link(&s, DeviceKind::Keyboard)),
            (Link::Ready, Link::Ready)
        );
        hub.set_scenario(DeviceKind::Buds, Scenario::Ready);
        wait(&hub, "all back", all(Link::Ready));
        assert!(hub.settings().keyboard_seen);
    }

    #[test]
    fn low_battery_is_reported_once_and_can_be_switched_off() {
        let (hub, rx) = hub("low", "mouse:low");
        wait(&hub, "mouse", |s| link(s, DeviceKind::Mouse) == Link::Ready);
        for _ in 0..3 {
            hub.refresh();
            std::thread::sleep(Duration::from_millis(30));
        }
        let lows = rx.try_iter().filter(|e| matches!(e, Event::Low(_))).count();
        assert_eq!(lows, 1);

        let (hub, rx) = self::hub("low-off", "none");
        hub.patch(json!({"lowBattery": false}).as_object().unwrap().clone())
            .unwrap();
        hub.set_scenario(DeviceKind::Mouse, Scenario::Low);
        wait(&hub, "mouse", |s| link(s, DeviceKind::Mouse) == Link::Ready);
        assert_eq!(
            rx.try_iter().filter(|e| matches!(e, Event::Low(_))).count(),
            0
        );
    }

    #[test]
    fn patch_changes_only_known_fields_and_survives_restart() {
        let (hub, _rx) = hub("patch", "none");
        let patch = |v: serde_json::Value| hub.patch(v.as_object().unwrap().clone());
        patch(json!({"theme": "dark", "lowThresholds": [5, 30, 30, 0, 200]})).unwrap();
        assert_eq!(hub.settings().low_thresholds, [30, 5]);
        assert!(patch(json!({"theme": "neon"})).is_err());
        assert!(patch(json!({"keyboardSeen": true})).is_err());
        assert!(patch(json!({"nope": 1})).is_err());
        let again = Hub::new(
            Mode::parse("none").unwrap(),
            hub.store.folder().to_path_buf(),
        );
        assert_eq!(again.settings().theme, Theme::Dark);
    }

    #[test]
    fn simulated_autostart_stays_in_memory() {
        let (hub, _rx) = hub("autostart", "none");
        hub.set_autostart(true).unwrap();
        assert!(hub.snapshot().autostart);
    }
}
