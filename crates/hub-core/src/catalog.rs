//! Опис моделей: лише дані з `models/models.json`. Той самий файл читає вікно. Нова модель відомої
//! родини - новий запис тут, а не код.

use crate::settings::{PopupButtons, PopupData};
use crate::{DeviceId, WriteKind};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Хто вміє говорити з моделлю: крейт `dev-*`. Програми-суперники теж свої в кожної родини.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Razer,
    Oppo,
    Aula,
    Logitech,
}

/// Межі миші. Обидва краї входять.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MouseLimits {
    pub dpi: [u16; 2],
    /// Найбільше рівнів DPI.
    pub stages: usize,
    pub polling: Vec<u16>,
    /// Секунди.
    pub idle: [u16; 2],
    /// Відсотки.
    pub threshold: [u8; 2],
}

impl MouseLimits {
    pub fn fits_dpi(&self, d: &crate::Dpi) -> bool {
        let [low, high] = self.dpi;
        (low..=high).contains(&d.x) && (low..=high).contains(&d.y)
    }

    pub fn fits_idle(&self, seconds: u16) -> bool {
        (self.idle[0]..=self.idle[1]).contains(&seconds)
    }

    pub fn fits_threshold(&self, percent: u8) -> bool {
        (self.threshold[0]..=self.threshold[1]).contains(&percent)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Spec {
    pub device: DeviceId,
    pub family: Family,
    /// Назва в `HUB_SIM` і `hub-cli --only`.
    pub sim: String,
    pub name: String,
    /// Коротка назва: нею розрізняють два пристрої одного виду.
    pub short: String,
    /// Чи перевіряв хтось програму на справжньому пристрої цієї моделі.
    pub tested: bool,
    /// Показувати завжди. Решта моделей видна, лише поки під'єднана.
    pub always: bool,
    /// Чи є що питати про заряд.
    pub battery: bool,
    /// Файл у `layouts/`.
    #[serde(default)]
    pub layout: Option<String>,
    /// Записи, які модель приймає. Кожен однаково потребує власної згоди.
    pub writes: Vec<WriteKind>,
    /// Що може показувати спливна панель.
    pub data: Vec<PopupData>,
    pub buttons: Vec<PopupButtons>,
    #[serde(default)]
    pub mouse: Option<MouseLimits>,
}

/// Усі моделі в порядку вікна.
pub fn all() -> &'static [Spec] {
    static ALL: OnceLock<Vec<Spec>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../../../models/models.json")).expect("models.json")
    })
}

/// Другий такий самий пристрій має той самий опис. `None` - моделі програма не знає.
pub fn of(device: DeviceId) -> Option<&'static Spec> {
    let same = |s: &&Spec| (s.device.kind, s.device.model) == (device.kind, device.model);
    all().iter().find(same)
}

/// Пристрої, які видно завжди, навіть від'єднані.
pub fn always() -> impl Iterator<Item = DeviceId> {
    all().iter().filter(|s| s.always).map(|s| s.device)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_model_is_described_once() {
        let ids: BTreeSet<DeviceId> = all().iter().map(|s| s.device).collect();
        let sims: BTreeSet<&str> = all().iter().map(|s| s.sim.as_str()).collect();
        assert_eq!((ids.len(), sims.len()), (all().len(), all().len()));
        assert_eq!(
            always().collect::<Vec<_>>(),
            [DeviceId::DEATHADDER, DeviceId::ENCO, DeviceId::S75]
        );
        for id in [DeviceId::HUNTSMAN, DeviceId::HUNTSMAN_JP, DeviceId::K235] {
            assert!(of(id).is_some_and(|s| !s.tested && !s.always), "{id}");
        }
        // Analog має інші команди: його тут бути не повинно.
        assert!(of("keyboard/1532:0282".parse().unwrap()).is_none());
        let twin = DeviceId {
            number: 2,
            ..DeviceId::S75
        };
        assert_eq!(of(twin), of(DeviceId::S75));
    }

    /// Записи моделі належать її виду, а K235 не має жодного.
    #[test]
    fn writes_belong_to_their_models() {
        for spec in all() {
            for write in &spec.writes {
                assert_eq!(write.kind(), spec.device.kind, "{}", spec.name);
            }
            assert_eq!(
                spec.mouse.is_some(),
                spec.device.kind == crate::DeviceKind::Mouse
            );
        }
        let used: BTreeSet<_> = all().iter().flat_map(|s| s.writes.clone()).collect();
        assert_eq!(used.len(), WriteKind::ALL.len());
        assert!(of(DeviceId::K235).unwrap().writes.is_empty());
    }

    #[test]
    fn named_layouts_exist() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../layouts");
        for layout in all().iter().filter_map(|s| s.layout.as_ref()) {
            assert!(folder.join(format!("{layout}.json")).is_file(), "{layout}");
        }
    }
}
