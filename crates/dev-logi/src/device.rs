use crate::protocol::{
    Answer, Ask, BATTERY, Charge, FIRMWARE, Known, NAME, SLOTS, UNIFIED, battery, decode, firmware,
    is_modern, is_read, old_charge, old_firmware, old_level, pair, paired_name, text, unified,
};
use hub_core::journal::{Access, Journal};
use hub_core::worker::Device;
use hub_core::{Cell, Connection, Details, DeviceId, ErrorCode, Part, Reading};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Відкритий приймач.
pub trait Link {
    /// Скільки пристроїв він може мати.
    fn slots(&self) -> u8;
    fn send(&mut self, report: &[u8]) -> Result<(), ErrorCode>;
    /// Один вхідний звіт. `None` - поки нічого немає.
    fn receive(&mut self) -> Result<Option<Vec<u8>>, ErrorCode>;
}

pub trait Port: Send {
    /// Знайомі приймачі. Помилка - не вдалося навіть перевірити, чи вони є.
    fn receivers(&self) -> Result<Vec<Box<dyn Link>>, ErrorCode>;
    /// Клавіатури без такого приймача: їх називає Windows.
    fn direct(&self) -> Vec<Found> {
        vec![]
    }
}

/// Клавіатура Logitech. `id` - `046D:XXXX`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub id: String,
}

pub fn is_k235(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    // K2350 була б іншою клавіатурою.
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "K235")
}

/// Стільки ж чекає Solaar на відповідь приймача.
const DEADLINE: Duration = Duration::from_millis(900);

/// З приймачем говорить хтось один: пошук і читання йдуть із різних потоків.
fn alone() -> MutexGuard<'static, ()> {
    static BUSY: Mutex<()> = Mutex::new(());
    BUSY.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Talk<'a> {
    link: &'a mut dyn Link,
    journal: &'a Journal,
    deadline: Duration,
    /// Номери можливостей, які назвав сам пристрій.
    known: Vec<Known>,
}

impl Talk<'_> {
    fn ask(&mut self, ask: Ask) -> Result<Vec<u8>, ErrorCode> {
        let request = ask.encode();
        // Другий захист після самого `Ask`: нічого, крім читання.
        if !is_read(&request, &self.known) {
            return Err(ErrorCode::NotSupported);
        }
        self.journal.add(DeviceId::K235, Access::Read, &request);
        self.link.send(&request)?;
        let start = Instant::now();
        while start.elapsed() < self.deadline {
            let Some(reply) = self.link.receive()? else {
                continue;
            };
            // Чужі звіти до журналу не йдуть: серед них можуть бути натискання клавіш.
            if let Answer::Done(result) = decode(&request, &reply) {
                self.journal.add(DeviceId::K235, Access::Reply, &reply);
                return result;
            }
        }
        // Приймач на місці, мовчить сама клавіатура.
        Err(ErrorCode::Asleep)
    }

    /// Клавіатури приймача: місце, назва, ID. І чи відповів він про всі місця.
    fn paired(&mut self) -> (Vec<(u8, Found)>, bool) {
        let (mut all, mut whole) = (vec![], true);
        let slots = self.link.slots();
        for slot in SLOTS.take_while(|n| *n <= slots) {
            let info = match self.ask(Ask::Paired(slot)) {
                Ok(a) => pair(&a),
                // Приймач мовчить: решту місць не питаємо.
                Err(ErrorCode::Asleep | ErrorCode::Io) => {
                    whole = false;
                    break;
                }
                // Порожнє місце.
                Err(ErrorCode::NotSupported | ErrorCode::NotFound) => continue,
                Err(other) => Err(other),
            };
            let Ok(info) = info else {
                whole = false;
                continue;
            };
            if !info.keyboard {
                continue;
            }
            let name = self
                .ask(Ask::PairedName(slot))
                .and_then(|a| paired_name(&a));
            whole &= name.is_ok();
            let found = Found {
                name: name.unwrap_or_default(),
                id: format!("046D:{:04X}", info.id),
            };
            all.push((slot, found));
        }
        (all, whole)
    }

    fn feature(&mut self, slot: u8, id: u16) -> Result<u8, ErrorCode> {
        match self.ask(Ask::Feature(slot, id))?.first() {
            Some(0) | None => Err(ErrorCode::NotSupported),
            Some(index) => {
                self.known.push((slot, *index, id));
                Ok(*index)
            }
        }
    }

    fn name(&mut self, slot: u8) -> Result<String, ErrorCode> {
        let index = self.feature(slot, NAME)?;
        let length = *self
            .ask(Ask::NameLength(slot, index))?
            .first()
            .ok_or(ErrorCode::BadReply)?;
        let mut name = vec![];
        while name.len() < usize::from(length) {
            let part = self.ask(Ask::NamePart(slot, index, name.len() as u8))?;
            if part.is_empty() {
                return Err(ErrorCode::BadReply);
            }
            name.extend(part);
        }
        name.truncate(length.into());
        text(&name)
    }

    fn modern_firmware(&mut self, slot: u8) -> Result<String, ErrorCode> {
        let index = self.feature(slot, FIRMWARE)?;
        // Скільки частин, каже функція 0, але разом із серійним номером. Тому просто питаємо перші.
        for part in 0..4 {
            if let Some(version) = firmware(&self.ask(Ask::FirmwarePart(slot, index, part))?)? {
                return Ok(version);
            }
        }
        Err(ErrorCode::NotSupported)
    }

    fn modern_charge(&mut self, slot: u8) -> Result<Charge, ErrorCode> {
        match self.feature(slot, UNIFIED) {
            Ok(index) => unified(&self.ask(Ask::Unified(slot, index))?),
            Err(ErrorCode::NotSupported) => {
                let index = self.feature(slot, BATTERY)?;
                battery(&self.ask(Ask::Battery(slot, index))?)
            }
            Err(other) => Err(other),
        }
    }

    fn old_charge(&mut self, slot: u8) -> Result<Charge, ErrorCode> {
        match self.ask(Ask::OldCharge(slot)) {
            Ok(a) => old_charge(&a),
            Err(ErrorCode::NotSupported) => old_level(&self.ask(Ask::OldLevel(slot))?),
            Err(other) => Err(other),
        }
    }

    fn read(&mut self, slot: u8, found: Found) -> Result<Reading, ErrorCode> {
        let modern = match self.ask(Ask::Version(slot)) {
            Ok(a) => is_modern(&a)?,
            // Старий пристрій цього запиту не знає.
            Err(ErrorCode::NotSupported) => false,
            Err(other) => return Err(other),
        };
        let (name, version, charge) = if modern {
            (
                extra(self.name(slot))?,
                extra(self.modern_firmware(slot))?,
                extra(self.modern_charge(slot))?,
            )
        } else {
            let version = self.ask(Ask::OldFirmware(slot, 1)).and_then(|version| {
                let build = self.ask(Ask::OldFirmware(slot, 2))?;
                old_firmware(&version, &build)
            });
            (None, extra(version)?, extra(self.old_charge(slot))?)
        };
        Ok(Reading {
            connection: Connection::Dongle,
            model: name.unwrap_or(found.name),
            id: found.id,
            firmware: version,
            battery: charge
                .flatten()
                .map(|(percent, charging)| Cell {
                    part: Part::Single,
                    percent,
                    charging: charging.then_some(true),
                })
                .into_iter()
                .collect(),
            details: Details::Basic,
        })
    }
}

/// Чого пристрій не має, те лишається невідомим і решти не ховає.
fn extra<T>(result: Result<T, ErrorCode>) -> Result<Option<T>, ErrorCode> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ErrorCode::NotSupported | ErrorCode::BadReply) => Ok(None),
        Err(other) => Err(other),
    }
}

/// Клавіатури всіх знайомих приймачів і чи це справді всі. Самі клавіатури при цьому не будимо.
pub fn paired(port: &dyn Port, journal: &Journal) -> (Vec<Found>, bool) {
    let _alone = alone();
    let (mut all, mut whole) = (vec![], true);
    let Ok(receivers) = port.receivers() else {
        return (all, false);
    };
    for mut link in receivers {
        let mut talk = Talk {
            link: link.as_mut(),
            journal,
            deadline: DEADLINE,
            known: vec![],
        };
        let (found, answered) = talk.paired();
        whole &= answered;
        all.extend(found.into_iter().map(|(_, found)| found));
    }
    (all, whole)
}

/// Logitech K235. Змінити в ній програма нічого не може.
pub struct Keyboard {
    port: Box<dyn Port>,
    journal: Journal,
    deadline: Duration,
}

impl Keyboard {
    pub(crate) fn new(port: Box<dyn Port>, journal: Journal) -> Self {
        Self {
            port,
            journal,
            deadline: DEADLINE,
        }
    }
}

impl Device for Keyboard {
    fn id(&self) -> DeviceId {
        DeviceId::K235
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        let _alone = alone();
        let mut whole = true;
        for mut link in self.port.receivers()? {
            let mut talk = Talk {
                link: link.as_mut(),
                journal: &self.journal,
                deadline: self.deadline,
                known: vec![],
            };
            let (found, answered) = talk.paired();
            whole &= answered;
            let mine = found.into_iter().find(|(_, f)| is_k235(&f.name));
            if let Some((slot, found)) = mine {
                return talk.read(slot, found);
            }
        }
        // Приймач не відповів: чи є клавіатура, невідомо.
        Err(if whole {
            ErrorCode::NotFound
        } else {
            ErrorCode::Io
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{KNOWN, Kind, Model, SimPort};
    use hub_core::Change;
    use hub_core::sim::{Scenario, SimHandle};

    fn keyboard(port: impl Port + 'static) -> (Keyboard, Journal) {
        let journal = Journal::default();
        let mut keyboard = Keyboard::new(Box::new(port), journal.clone());
        keyboard.deadline = Duration::from_millis(30);
        (keyboard, journal)
    }

    #[test]
    fn reads_the_name_firmware_and_battery_and_writes_nothing() {
        let (mut k, journal) = keyboard(SimPort(SimHandle::new(Scenario::Ready)));
        let r = k.read().unwrap();
        assert_eq!(
            (r.model.as_str(), r.id.as_str(), r.firmware.as_deref()),
            ("Wireless Keyboard K235", "046D:FFFF", Some("12.34.B0056"))
        );
        assert_eq!((r.battery[0].percent, r.battery[0].charging), (70, None));
        assert_eq!(r.details, Details::Basic);
        let change = Change::ChromaBrightness { level: 1 };
        assert_eq!(k.write(&change).unwrap_err(), ErrorCode::NotSupported);
        assert_eq!(journal.counts().1, 0);
        // Кожен надісланий байт - дозволене читання.
        for entry in journal.entries() {
            if entry.access != Access::Reply {
                assert!(
                    is_read(entry.bytes[..].try_into().unwrap(), &KNOWN),
                    "{entry:?}"
                );
            }
        }
    }

    #[test]
    fn a_keyboard_without_a_battery_or_with_the_old_protocol_still_reads() {
        for (kind, percent) in [
            (Kind::Silent, None),
            (Kind::Unified, Some(50)),
            (Kind::Old, Some(20)),
        ] {
            let (mut k, _) = keyboard(Model::port(kind, "K235"));
            let r = k.read().unwrap();
            assert_eq!(r.battery.first().map(|c| c.percent), percent, "{kind:?}");
            assert!(r.firmware.is_some() && r.model.contains("K235"), "{kind:?}");
        }
    }

    #[test]
    fn scenarios() {
        for (scenario, error) in [
            (Scenario::Absent, ErrorCode::NotFound),
            (Scenario::Asleep, ErrorCode::Asleep),
            (Scenario::Busy, ErrorCode::Conflict),
        ] {
            let (mut k, _) = keyboard(SimPort(SimHandle::new(scenario)));
            assert_eq!(k.read().unwrap_err(), error);
        }
    }

    /// Приймач є, але каже "зайнятий" або мовчить.
    #[test]
    fn a_receiver_that_does_not_answer_is_not_an_absent_keyboard() {
        struct Bad(Option<u8>, Vec<Vec<u8>>);
        impl Link for Bad {
            fn slots(&self) -> u8 {
                1
            }
            fn send(&mut self, r: &[u8]) -> Result<(), ErrorCode> {
                let reply = self.0.map(|e| vec![0x10, r[1], 0x8F, r[2], r[3], e, 0]);
                self.1.extend(reply);
                Ok(())
            }
            fn receive(&mut self) -> Result<Option<Vec<u8>>, ErrorCode> {
                Ok(self.1.pop())
            }
        }
        struct One(Option<u8>);
        impl Port for One {
            fn receivers(&self) -> Result<Vec<Box<dyn Link>>, ErrorCode> {
                Ok(vec![Box::new(Bad(self.0, vec![]))])
            }
        }
        for (error, whole, code) in [
            (Some(8), true, ErrorCode::NotFound),
            (Some(7), false, ErrorCode::Io),
            (None, false, ErrorCode::Io),
        ] {
            assert_eq!(paired(&One(error), &Journal::default()), (vec![], whole));
            let (mut k, _) = keyboard(One(error));
            assert_eq!(k.read().unwrap_err(), code);
        }
    }

    #[test]
    fn a_strange_keyboard_is_named_but_not_taken() {
        let port = Model::port(Kind::Modern, "K270");
        let (found, whole) = paired(&port, &Journal::default());
        assert_eq!((found.len(), found[0].name.as_str()), (1, "K270"));
        assert!(whole);
        let (mut k, _) = keyboard(port);
        assert_eq!(k.read().unwrap_err(), ErrorCode::NotFound);
        assert!(is_k235("Wireless Keyboard K235") && is_k235("k235"));
        assert!(!is_k235("K2350") && !is_k235("MK235") && !is_k235(""));
    }
}
