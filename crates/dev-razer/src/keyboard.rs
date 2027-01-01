use crate::chroma::{COLUMNS, Query, ROWS, Row, Write, is_known_read, is_known_write, place};
use crate::copy::Copy;
use crate::device::{Port, Transport};
use crate::protocol::{Answer, Arguments, Report, decode};
use hub_core::journal::{Access, Journal};
use hub_core::worker::{Device, Written};
use hub_core::{
    Change, ChromaDetails, Connection, Details, DeviceId, ErrorCode, Glow, KeyColor, Reading,
    catalog,
};
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(1);
const MAX_PAUSE: Duration = Duration::from_millis(50);

/// Клавіатура Razer на кабелі.
pub struct Keyboard {
    device: DeviceId,
    port: Box<dyn Port>,
    journal: Journal,
    copy: Copy,
    reply_delay: Duration,
    deadline: Duration,
    /// Яскравість і режим гри, прочитані останніми.
    last: Option<(Option<u8>, Option<bool>)>,
}

impl Keyboard {
    pub(crate) fn new(
        device: DeviceId,
        port: Box<dyn Port>,
        journal: Journal,
        copy: Copy,
        reply_delay: Duration,
    ) -> Self {
        Self {
            device,
            port,
            journal,
            copy,
            reply_delay,
            deadline: DEADLINE,
            last: None,
        }
    }

    fn ask(&self, link: &mut dyn Transport, query: Query) -> Result<Arguments, ErrorCode> {
        let request = query.encode();
        if !is_known_read(&request) {
            return Err(ErrorCode::NotSupported);
        }
        self.exchange(link, Access::Read, &request)
    }

    /// Один запис, без повторів.
    fn tell(&self, link: &mut dyn Transport, write: &Write) -> Result<(), ErrorCode> {
        let request = write.encode()?;
        if !is_known_write(&request) {
            return Err(ErrorCode::NotSupported);
        }
        self.exchange(link, Access::Write, &request).map(|_| ())
    }

    fn exchange(
        &self,
        link: &mut dyn Transport,
        access: Access,
        request: &Report,
    ) -> Result<Arguments, ErrorCode> {
        self.journal.add(self.device, access, request);
        link.send(request)?;
        let start = Instant::now();
        let mut pause = self.reply_delay;
        let mut foreign = false;
        while start.elapsed() < self.deadline {
            std::thread::sleep(pause);
            pause = (pause * 8 / 5).clamp(Duration::from_millis(1), MAX_PAUSE);
            let reply = link.receive()?;
            let answer = decode(request, &reply);
            if answer != Answer::Pending {
                self.journal.add(self.device, Access::Reply, &reply);
            }
            match answer {
                Answer::Pending => {}
                Answer::Foreign => foreign = true,
                // Клавіатура на кабелі не спить: вона просто не відповіла.
                Answer::Done(Err(ErrorCode::Asleep)) => return Err(ErrorCode::Timeout),
                Answer::Done(result) => return result,
            }
        }
        Err(if foreign {
            ErrorCode::Conflict
        } else {
            ErrorCode::Timeout
        })
    }

    fn brightness(&self, link: &mut dyn Transport) -> Result<u8, ErrorCode> {
        self.ask(link, Query::Brightness)?.byte(2)
    }

    fn game_mode(&self, link: &mut dyn Transport) -> Result<bool, ErrorCode> {
        match self.ask(link, Query::GameMode)?.byte(2)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ErrorCode::BadReply),
        }
    }

    fn details(&self) -> ChromaDetails {
        let (brightness, game_mode) = self.last.unwrap_or_default();
        ChromaDetails {
            brightness,
            game_mode,
            ..self.copy.now.clone()
        }
    }

    /// Прочитати, записати, якщо інше, перечитати й порівняти. `true` - команда запису пішла.
    fn put<T: PartialEq>(
        &self,
        link: &mut dyn Transport,
        get: fn(&Self, &mut dyn Transport) -> Result<T, ErrorCode>,
        write: &Write,
        wanted: &T,
    ) -> Result<bool, ErrorCode> {
        if get(self, link)? == *wanted {
            return Ok(false);
        }
        match self.tell(link, write) {
            // Відповіді немає або вона зіпсована, а запис міг відбутися: вирішить перечитування.
            Ok(()) | Err(ErrorCode::BadReply | ErrorCode::Timeout) => {}
            Err(other) => return Err(other),
        }
        if get(self, link)? == *wanted {
            Ok(true)
        } else {
            Err(ErrorCode::NotApplied)
        }
    }

    /// Підсвітка, якої не прочитати: копія на диску спершу каже "невідомо", а після підтвердження
    /// клавіатури - що саме записано.
    fn light(
        &mut self,
        link: &mut dyn Transport,
        writes: &[Write],
        next: ChromaDetails,
    ) -> Result<(), ErrorCode> {
        let unknown = ChromaDetails {
            glow: None,
            ..self.copy.now.clone()
        };
        self.copy.save(unknown).map_err(|_| ErrorCode::CopyFailed)?;
        for (i, write) in writes.iter().enumerate() {
            let last = i + 1 == writes.len();
            self.tell(link, write).map_err(|e| match e {
                ErrorCode::Refused | ErrorCode::NotSupported | ErrorCode::Invalid => e,
                _ if last => ErrorCode::Unconfirmed,
                _ => ErrorCode::Interrupted,
            })?;
        }
        // Записане вже видно на клавіатурі. Не зберегли - файл чесно каже "невідомо".
        if self.copy.save(next.clone()).is_err() {
            self.copy.now = next;
        }
        Ok(())
    }

    fn apply(&mut self, change: &Change) -> Result<bool, ErrorCode> {
        let mut link = self.port.open()?;
        let link = link.as_mut();
        match change {
            Change::ChromaBrightness { level } => {
                let write = Write::Brightness(*level);
                let wrote = self.put(link, Self::brightness, &write, level)?;
                self.last.get_or_insert_default().0 = Some(*level);
                Ok(wrote)
            }
            Change::ChromaGame { on } => {
                let wrote = self.put(link, Self::game_mode, &Write::GameMode(*on), on)?;
                self.last.get_or_insert_default().1 = Some(*on);
                Ok(wrote)
            }
            Change::ChromaEffect { effect, again } => {
                let now = &self.copy.now;
                if !again && now.glow == Some(Glow::Effect) && now.effect.as_ref() == Some(effect) {
                    return Ok(false);
                }
                let next = ChromaDetails {
                    effect: Some(effect.clone()),
                    glow: Some(Glow::Effect),
                    ..now.clone()
                };
                self.light(link, &[Write::Effect(effect.clone())], next)?;
                Ok(true)
            }
            Change::ChromaPaint { colors, again } => {
                let now = &self.copy.now;
                if !again && now.glow == Some(Glow::Paint) && now.paint.as_ref() == Some(colors) {
                    return Ok(false);
                }
                let mut writes = frame(colors)?;
                writes.push(Write::Show);
                let next = ChromaDetails {
                    paint: Some(colors.clone()),
                    glow: Some(Glow::Paint),
                    ..now.clone()
                };
                self.light(link, &writes, next)?;
                Ok(true)
            }
            _ => Err(ErrorCode::NotSupported),
        }
    }
}

/// Усі ряди: клавіші, яких немає у списку, гаснуть.
fn frame(colors: &[KeyColor]) -> Result<Vec<Write>, ErrorCode> {
    let mut rows: [Row; ROWS] = [[[0; 3]; COLUMNS]; ROWS];
    for c in colors {
        let (row, column) = place(c.key).ok_or(ErrorCode::Invalid)?;
        rows[row][column] = c.color;
    }
    Ok((0u8..).zip(rows).map(|(i, r)| Write::Row(i, r)).collect())
}

/// Другорядне значення: його відсутність не ховає решти.
fn extra<T>(result: Result<T, ErrorCode>) -> Result<Option<T>, ErrorCode> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ErrorCode::NotSupported | ErrorCode::Refused | ErrorCode::BadReply) => Ok(None),
        Err(other) => Err(other),
    }
}

impl Device for Keyboard {
    fn id(&self) -> DeviceId {
        self.device
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        self.last = None;
        let mut link = self.port.open()?;
        let link = link.as_mut();
        let firmware = self.ask(link, Query::Firmware)?.firmware()?;
        let brightness = extra(self.brightness(link))?;
        self.last = Some((brightness, extra(self.game_mode(link))?));
        let (vendor, product) = crate::usb(self.device).ok_or(ErrorCode::NotSupported)?;
        Ok(Reading {
            connection: Connection::Cable,
            model: catalog::of(self.device).map_or_else(String::new, |s| s.name.clone()),
            id: format!("{vendor:04X}:{product:04X}"),
            firmware: Some(firmware),
            battery: vec![],
            details: Details::Chroma(self.details()),
        })
    }

    fn write(&mut self, change: &Change) -> Result<Written, ErrorCode> {
        let wrote = self.apply(change)?;
        Ok(Written {
            details: Some(Details::Chroma(self.details())),
            wrote,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::sim::{Scenario, SimHandle};
    use hub_core::{ChromaEffect, ChromaMode};
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-razer")
            .join(name);
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn sim(name: &str) -> (Keyboard, Journal, SimHandle) {
        let (journal, handle) = (Journal::default(), SimHandle::new(Scenario::Ready));
        let folder = folder(name);
        let sim = Some(handle.clone());
        let mut keyboard = crate::keyboard(DeviceId::HUNTSMAN, journal.clone(), Some(&folder), sim);
        keyboard.deadline = Duration::from_millis(30);
        keyboard.read().unwrap();
        (keyboard, journal, handle)
    }

    fn write(k: &mut Keyboard, change: Change) -> Result<(ChromaDetails, bool), ErrorCode> {
        let written = k.write(&change)?;
        match written.details {
            Some(Details::Chroma(c)) => Ok((c, written.wrote)),
            other => panic!("{other:?}"),
        }
    }

    fn red() -> Change {
        Change::ChromaEffect {
            effect: ChromaEffect {
                mode: ChromaMode::Static,
                colors: vec![[255, 0, 0]],
                speed: 0,
                direction: 0,
            },
            again: false,
        }
    }

    fn paint(key: u8) -> Change {
        let color = [1, 2, 3];
        Change::ChromaPaint {
            colors: vec![KeyColor { key, color }],
            again: false,
        }
    }

    #[test]
    fn reading_writes_nothing() {
        let (mut keyboard, journal, _) = sim("read");
        let r = keyboard.read().unwrap();
        assert_eq!(
            (r.id.as_str(), r.firmware.as_deref(), r.battery.len()),
            ("1532:0257", Some("2.1"), 0)
        );
        let Details::Chroma(c) = r.details else {
            panic!()
        };
        assert_eq!((c.brightness, c.game_mode), (Some(178), Some(false)));
        assert_eq!((c.effect, c.glow, journal.counts()), (None, None, (6, 0)));
    }

    #[test]
    fn readable_values_are_written_once_and_checked() {
        let (mut k, journal, handle) = sim("values");
        for (change, wrote) in [
            (Change::ChromaBrightness { level: 64 }, true),
            (Change::ChromaBrightness { level: 64 }, false),
            (Change::ChromaGame { on: true }, true),
        ] {
            assert_eq!(write(&mut k, change).unwrap().1, wrote);
        }
        let c = k.details();
        assert_eq!((c.brightness, c.game_mode), (Some(64), Some(true)));
        assert_eq!(journal.counts().1, 2);
        handle.set(Scenario::Refusing);
        let result = write(&mut k, Change::ChromaBrightness { level: 1 });
        assert_eq!(result.unwrap_err(), ErrorCode::NotSupported);
        assert_eq!(journal.counts().1, 3);
    }

    #[test]
    fn light_is_remembered_and_written_only_when_it_changes() {
        let (mut k, journal, _) = sim("light");
        assert!(write(&mut k, red()).unwrap().1);
        assert!(!write(&mut k, red()).unwrap().1);
        assert_eq!(journal.counts().1, 1);
        // П'ять рядів і команда показати їх.
        let (c, wrote) = write(&mut k, paint(41)).unwrap();
        assert!(wrote && c.glow == Some(Glow::Paint) && c.effect.is_some());
        assert_eq!(journal.counts().1, 7);
        // Після кольорів той самий ефект треба записати знову.
        assert!(write(&mut k, red()).unwrap().1);
        let folder = k.copy.file_folder();
        let fresh = Copy::new(Some(&folder), DeviceId::HUNTSMAN);
        assert_eq!(fresh.now.glow, Some(Glow::Effect));
        // Клавіші, якої тут немає, не малюємо зовсім.
        assert_eq!(write(&mut k, paint(58)).unwrap_err(), ErrorCode::Invalid);
        assert_eq!(journal.counts().1, 8);
    }

    #[test]
    fn a_broken_write_leaves_the_light_unknown() {
        let (mut k, journal, handle) = sim("broken");
        write(&mut k, red()).unwrap();
        handle.set(Scenario::Asleep);
        let before = journal.counts().1;
        assert_eq!(
            write(&mut k, paint(41)).unwrap_err(),
            ErrorCode::Interrupted
        );
        assert_eq!((k.copy.now.glow, journal.counts().1), (None, before + 1));
        assert_eq!(write(&mut k, red()).unwrap_err(), ErrorCode::Unconfirmed);
        // Без місця для копії підсвітку не пишемо зовсім.
        let mut blind = crate::keyboard(
            DeviceId::HUNTSMAN,
            journal.clone(),
            None,
            Some(SimHandle::new(Scenario::Ready)),
        );
        let before = journal.counts();
        assert_eq!(write(&mut blind, red()).unwrap_err(), ErrorCode::CopyFailed);
        assert_eq!(journal.counts(), before);
    }

    #[test]
    fn scenarios() {
        for (scenario, error) in [
            (Scenario::Absent, ErrorCode::NotFound),
            (Scenario::Asleep, ErrorCode::Timeout),
            (Scenario::Busy, ErrorCode::Conflict),
        ] {
            let (mut k, _, handle) = sim(scenario.id());
            handle.set(scenario);
            assert_eq!(k.read().unwrap_err(), error);
        }
    }
}
