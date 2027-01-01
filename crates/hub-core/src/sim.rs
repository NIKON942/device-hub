//! Імітація: `HUB_SIM=mouse,keyboard,buds`, за потреби зі сценарієм: `HUB_SIM=mouse:asleep,buds:low`.
//! Назви пристроїв - поле `sim` у `models/models.json`.
//!
//! Коли `HUB_SIM` задано, справжні пристрої недосяжні: ті, яких немає в списку, вважаються
//! відсутніми, а помилка у списку зупиняє програму, а не вмикає справжні. `HUB_SIM=none` - усі
//! відсутні (порожнє значення не годиться: Windows із ним просто видаляє змінну).

use crate::{DeviceId, catalog};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scenario {
    #[default]
    Ready,
    /// Працює, але заряд нижчий за всі пороги.
    Low,
    /// Під'єднаний, не відповідає.
    Asleep,
    /// Від'єднаний.
    Absent,
    /// Канал тримає інша програма.
    Busy,
    /// Читається, але змінити нічого не дає: миша не підтримує запис, навушники не у вухах.
    Refusing,
    /// Клавіатура й миша під'єднані через Bluetooth: відомий лише заряд.
    Bluetooth,
}

impl Scenario {
    pub const ALL: [Scenario; 7] = [
        Scenario::Ready,
        Scenario::Low,
        Scenario::Asleep,
        Scenario::Absent,
        Scenario::Busy,
        Scenario::Refusing,
        Scenario::Bluetooth,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Scenario::Ready => "ready",
            Scenario::Low => "low",
            Scenario::Asleep => "asleep",
            Scenario::Absent => "absent",
            Scenario::Busy => "busy",
            Scenario::Refusing => "refusing",
            Scenario::Bluetooth => "bluetooth",
        }
    }
}

/// Сценарій, який можна змінити під час роботи.
#[derive(Clone, Default)]
pub struct SimHandle(Arc<AtomicU8>);

impl SimHandle {
    pub fn new(scenario: Scenario) -> Self {
        let handle = Self::default();
        handle.set(scenario);
        handle
    }

    pub fn set(&self, scenario: Scenario) {
        self.0.store(scenario as u8, Ordering::Relaxed);
    }

    pub fn get(&self) -> Scenario {
        Scenario::ALL[self.0.load(Ordering::Relaxed) as usize]
    }
}

#[derive(Clone)]
pub enum Mode {
    /// Справжні пристрої.
    Real,
    /// Не названі у списку відсутні. Ті, що видно не завжди, сюди потрапляють, лише якщо їх назвали.
    Sim(BTreeMap<DeviceId, SimHandle>),
}

impl Mode {
    pub fn from_env() -> Result<Mode, String> {
        match std::env::var_os("HUB_SIM") {
            None => Ok(Mode::Real),
            Some(value) => Mode::parse(&value.to_string_lossy()),
        }
    }

    pub fn parse(list: &str) -> Result<Mode, String> {
        let mut found: BTreeMap<_, _> = catalog::always()
            .map(|k| (k, SimHandle::new(Scenario::Absent)))
            .collect();
        for item in list
            .split(',')
            .map(str::trim)
            .filter(|s| !["", "none"].contains(s))
        {
            let (name, scenario) = item.split_once(':').unwrap_or((item, "ready"));
            let spec = catalog::all().iter().find(|s| s.sim == name);
            let device = spec.ok_or_else(|| item.to_string())?.device;
            let scenario = Scenario::ALL
                .into_iter()
                .find(|s| s.id() == scenario)
                .ok_or_else(|| item.to_string())?;
            found.insert(device, SimHandle::new(scenario));
        }
        Ok(Mode::Sim(found))
    }

    /// `None`: пристрій справжній.
    pub fn sim(&self, device: DeviceId) -> Option<SimHandle> {
        match self {
            Mode::Real => None,
            Mode::Sim(all) => Some(
                all.get(&device)
                    .cloned()
                    .unwrap_or(SimHandle::new(Scenario::Absent)),
            ),
        }
    }

    /// Усі пристрої імітації та їхні сценарії.
    pub fn scenarios(&self) -> Option<BTreeMap<DeviceId, Scenario>> {
        match self {
            Mode::Real => None,
            Mode::Sim(all) => Some(all.iter().map(|(id, h)| (*id, h.get())).collect()),
        }
    }

    pub fn is_sim(&self) -> bool {
        matches!(self, Mode::Sim(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenarios(list: &str) -> Vec<Scenario> {
        let mode = Mode::parse(list).unwrap();
        catalog::always()
            .map(|k| mode.sim(k).unwrap().get())
            .collect()
    }

    #[test]
    fn unlisted_devices_are_absent_not_real() {
        assert_eq!(
            scenarios("mouse"),
            [Scenario::Ready, Scenario::Absent, Scenario::Absent]
        );
        assert_eq!(scenarios(""), [Scenario::Absent; 3]);
        assert_eq!(scenarios("none"), [Scenario::Absent; 3]);
    }

    #[test]
    fn scenarios_in_the_list() {
        assert_eq!(
            scenarios("mouse:asleep, buds:low,keyboard"),
            [Scenario::Asleep, Scenario::Low, Scenario::Ready]
        );
    }

    #[test]
    fn a_typo_is_an_error() {
        assert_eq!(Mode::parse("mouse,budz").err().as_deref(), Some("budz"));
        assert!(Mode::parse("mouse:sleepy").is_err());
    }

    #[test]
    fn a_handle_changes_every_copy() {
        let mode = Mode::parse("mouse").unwrap();
        mode.sim(DeviceId::DEATHADDER).unwrap().set(Scenario::Busy);
        assert_eq!(
            mode.sim(DeviceId::DEATHADDER).unwrap().get(),
            Scenario::Busy
        );
    }
}
