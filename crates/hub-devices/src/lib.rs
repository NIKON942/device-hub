//! Реєстр родин: хто вміє говорити з якою моделлю. Самі моделі описано в `models/models.json`.

use hub_core::DeviceId;
use hub_core::catalog::{self, Family};
use hub_core::journal::Journal;
use hub_core::sim::{Mode, Scenario};
use hub_core::worker::Device;
use std::path::PathBuf;

/// Слухач запису картинки: відсотки або `None`, коли скінчилося.
pub type Progress = Box<dyn Fn(Option<u8>) + Send + Sync>;

pub struct Context {
    pub journal: Journal,
    pub mode: Mode,
    /// Де лежать копії записаного. Без папки пам'ять клавіатур не змінити.
    pub folder: Option<PathBuf>,
    /// Цей самий пристрій уже бачили через кабель.
    pub seen: bool,
    pub progress: Option<Progress>,
    /// Лише читання: не чіпати навіть того, що стихає саме.
    pub quiet: bool,
}

/// Які моделі показувати зараз: ті, що видно завжди, і знайдені. `now` - показані досі: якщо родину не
/// вдалося перевірити, її пристрої лишаються.
pub fn find(mode: &Mode, now: &[DeviceId], journal: &Journal) -> Vec<DeviceId> {
    let found = match mode.scenarios() {
        Some(all) => all
            .into_iter()
            .filter(|(_, s)| *s != Scenario::Absent)
            .map(|(id, _)| id)
            .collect(),
        None => [
            dev_razer::find().unwrap_or_else(|| of_family(now, Family::Razer)),
            dev_logi::find(journal).unwrap_or_else(|| of_family(now, Family::Logitech)),
        ]
        .concat(),
    };
    let shown = |s: &&catalog::Spec| s.always || found.contains(&s.device);
    catalog::all()
        .iter()
        .filter(shown)
        .map(|s| s.device)
        .collect()
}

fn of_family(now: &[DeviceId], family: Family) -> Vec<DeviceId> {
    let mine = |id: &&DeviceId| catalog::of(**id).is_some_and(|s| s.family == family);
    now.iter().filter(mine).copied().collect()
}

/// `None` - такої моделі програма не знає.
pub fn open(id: DeviceId, c: Context) -> Option<Box<dyn Device>> {
    let sim = c.mode.sim(id);
    let folder = c.folder.as_deref();
    Some(match (catalog::of(id)?.family, id) {
        (Family::Razer, DeviceId::DEATHADDER) => Box::new(dev_razer::mouse(c.journal, sim)),
        (Family::Razer, _) if dev_razer::KEYBOARDS.contains(&id) => {
            Box::new(dev_razer::keyboard(id, c.journal, folder, sim))
        }
        (Family::Oppo, DeviceId::ENCO) => Box::new(dev_oppo::buds(c.journal, sim)),
        (Family::Aula, DeviceId::S75) => {
            let mut keyboard = dev_aula::keyboard(c.journal, c.seen, folder, sim);
            if let Some(progress) = c.progress {
                keyboard = keyboard.on_progress(progress);
            }
            if c.quiet {
                keyboard = keyboard.quiet();
            }
            Box::new(keyboard)
        }
        (Family::Logitech, DeviceId::K235) => Box::new(dev_logi::keyboard(c.journal, sim)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(mode: &Mode) -> Context {
        Context {
            journal: Journal::default(),
            mode: mode.clone(),
            folder: None,
            seen: false,
            progress: None,
            quiet: true,
        }
    }

    /// Кожна модель із каталогу має свій драйвер, і відповідає він саме за неї.
    #[test]
    fn every_model_opens_and_reads() {
        let names: Vec<_> = catalog::all().iter().map(|s| s.sim.as_str()).collect();
        let mode = Mode::parse(&names.join(",")).unwrap();
        assert_eq!(
            find(&mode, &[], &Journal::default()).len(),
            catalog::all().len()
        );
        for spec in catalog::all() {
            let mut device = open(spec.device, context(&mode)).unwrap();
            assert_eq!(device.id(), spec.device);
            let reading = device.read().unwrap();
            // Заряду S75 Pro на кабелі немає, хоча батарея є.
            let level = !reading.battery.is_empty();
            let cable = reading.connection == hub_core::Connection::Cable;
            assert_eq!(level, spec.battery && !cable, "{}", spec.name);
        }
    }

    #[test]
    fn untested_models_show_only_when_present() {
        let mode = Mode::parse("huntsman,k235:absent").unwrap();
        let found = find(&mode, &[], &Journal::default());
        assert!(found.contains(&DeviceId::HUNTSMAN) && !found.contains(&DeviceId::K235));
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn a_family_that_could_not_be_checked_keeps_its_devices() {
        let now = [DeviceId::S75, DeviceId::HUNTSMAN, DeviceId::K235];
        assert_eq!(of_family(&now, Family::Razer), [DeviceId::HUNTSMAN]);
        assert_eq!(of_family(&now, Family::Logitech), [DeviceId::K235]);
    }
}
