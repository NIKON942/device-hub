//! Порядок обміну з клавіатурою: що й коли надсилати, коли зупинитися.

use crate::copy::Copy;
use crate::protocol::{self, BLOCK, END, Frame, Packet, READ_COLORS, Session, Write};
use crate::{CABLE, DONGLES};
use hub_core::journal::{Access, Journal};
use hub_core::worker::{Device, Written};
use hub_core::{
    Cell, Change, Connection, Details, DeviceKind, ErrorCode, Glow, KeyColor, KeyboardDetails,
    Layer, Paint, Part, Reading, WriteKind,
};
use std::thread::sleep;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usb {
    pub id: (u16, u16),
    /// REV із Windows, двійково-десяткове: `0x0110` - прошивка 1.10.
    pub release: u16,
}

pub trait Cable {
    fn send(&mut self, packet: &Packet) -> Result<(), ErrorCode>;
    fn receive(&mut self) -> Result<Packet, ErrorCode>;
}

pub trait Port: Send {
    /// Усі пристрої USB. Клавіатурі нічого не надсилається.
    fn list(&self) -> Result<Vec<Usb>, ErrorCode>;
    /// Чи запущено програму, що говорить із клавіатурою. Наша команда посеред її запису могла б
    /// завершити його раніше часу, тому тоді мовчимо зовсім.
    fn is_taken(&self) -> bool;
    fn cable(&self) -> Result<Box<dyn Cable>, ErrorCode>;
    /// `None` - клавіатура не відповіла.
    fn ask_dongle(&self, frame: &Frame) -> Result<Option<Frame>, ErrorCode>;
}

/// Паузи, без яких клавіатура губить пакети (`aula04Driver.ts`).
#[derive(Clone, Copy)]
pub struct Pace {
    /// Перед кожним пакетом запису й перед читанням відповіді.
    write: Duration,
    read: Duration,
    block: Duration,
    /// Доки нові кольори з'являться на клавішах.
    settle: Duration,
}

impl Pace {
    pub const REAL: Pace = Pace {
        write: Duration::from_millis(35),
        read: Duration::from_millis(10),
        block: Duration::from_millis(2),
        settle: Duration::from_millis(300),
    };
    pub const NONE: Pace = Pace {
        write: Duration::ZERO,
        read: Duration::ZERO,
        block: Duration::ZERO,
        settle: Duration::ZERO,
    };
}

/// Скільки разів надіслати керівну команду, доки клавіатура каже "зайнята": сама команда й два
/// повтори (CLAUDE.md, правило 5). Пакети даних не повторюємо ніколи.
const TRIES: u8 = 3;
const ACCEPTED: u8 = 0x01;
const BUSY: u8 = 0xFF;
/// За меншої яскравості клавіатура може віддавати вже притемнені кольори.
const FULL: u8 = hub_core::change::LIGHT_MAX;

pub struct Keyboard {
    port: Box<dyn Port>,
    journal: Journal,
    /// Цю клавіатуру вже бачили через кабель.
    seen: bool,
    copy: Copy,
    pace: Pace,
    /// Кольори, прочитані після під'єднання кабелю.
    shown: Vec<KeyColor>,
}

/// Чому запис не вдався і чи встигла клавіатура почати його.
struct Failure {
    error: ErrorCode,
    started: bool,
}

impl Keyboard {
    pub(crate) fn new(
        port: Box<dyn Port>,
        journal: Journal,
        seen: bool,
        copy: Copy,
        pace: Pace,
    ) -> Self {
        Self {
            port,
            journal,
            seen,
            copy,
            pace,
            shown: vec![],
        }
    }

    fn log(&self, access: Access, bytes: &[u8]) {
        self.journal.add(DeviceKind::Keyboard, access, bytes);
    }

    fn details(&self) -> Details {
        Details::Keyboard(KeyboardDetails {
            confirmed: self.seen,
            shown: self.shown.clone(),
            ..self.copy.now.clone()
        })
    }

    /// Керівна команда та її відповідь.
    fn ask(
        &self,
        cable: &mut dyn Cable,
        packet: &Packet,
        access: Access,
        pause: Duration,
    ) -> Result<Packet, ErrorCode> {
        sleep(pause);
        self.log(access, packet);
        cable.send(packet)?;
        sleep(pause);
        let reply = cable.receive()?;
        self.log(Access::Reply, &reply);
        Ok(reply)
    }

    /// Кольори, які клавіші показують зараз. Під час ефекту це один його кадр.
    fn read_colors(&self) -> Result<Vec<KeyColor>, ErrorCode> {
        let mut cable = self.port.cable()?;
        let pause = self.pace.read;
        let count = (BLOCK / 64) as u8;
        let request = protocol::command(READ_COLORS, count);
        let reply = self.ask(cable.as_mut(), &request, Access::Read, pause)?;
        let mut block = [0; BLOCK];
        let mut result = if (reply[1], reply[3]) == (READ_COLORS, ACCEPTED) {
            Ok(())
        } else {
            Err(ErrorCode::BadReply)
        };
        if result.is_ok() {
            for part in block.as_chunks_mut::<64>().0 {
                sleep(self.pace.block);
                match cable.receive() {
                    Ok(packet) => *part = packet,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            self.log(Access::Reply, &block);
        }
        // Читання завжди закриваємо, навіть невдале: так робить і драйвер AULA.
        let end = self.ask(
            cable.as_mut(),
            &protocol::command(END, 0),
            Access::Read,
            pause,
        );
        result.and(end)?;
        protocol::colors(&block).ok_or(ErrorCode::BadReply)
    }

    fn read_battery(&self) -> Result<u8, ErrorCode> {
        let request = protocol::battery_request();
        self.log(Access::Read, &request);
        let reply = self.port.ask_dongle(&request)?.ok_or(ErrorCode::Asleep)?;
        self.log(Access::Reply, &reply);
        protocol::battery(&reply).ok_or(ErrorCode::BadReply)
    }

    /// Команда запису з повтором, доки клавіатура зайнята.
    fn order(&self, cable: &mut dyn Cable, packet: &Packet) -> Result<(), ErrorCode> {
        for _ in 0..TRIES {
            let reply = self.ask(cable, packet, Access::Write, self.pace.write)?;
            match reply[3] {
                ACCEPTED if reply[1] == packet[1] => return Ok(()),
                BUSY => {}
                _ => return Err(ErrorCode::BadReply),
            }
        }
        Err(ErrorCode::Refused)
    }

    fn run(&self, cable: &mut dyn Cable, session: &Session) -> Result<(), Failure> {
        let packets = session.packets();
        let ([begin, header], rest) = packets.split_first_chunk().expect("a whole session");
        let failed = |started| move |error| Failure { error, started };
        // Відмова на початку нічого не змінює, а втрачена відповідь може означати, що запис почато.
        self.order(cable, begin).map_err(|error| Failure {
            error,
            started: error != ErrorCode::Refused,
        })?;
        self.order(cable, header).map_err(failed(true))?;
        let (data, [end, apply]) = rest.split_last_chunk().expect("a whole session");
        for packet in data {
            sleep(self.pace.write);
            self.log(Access::Write, packet);
            // Після збою не надсилаємо нічого, навіть "кінець": він зберіг би половину даних.
            cable.send(packet).map_err(failed(true))?;
        }
        sleep(self.pace.write);
        // За джерелами клавіатура інколи відповідає тут "зайнята", хоча дані зберегла. Тому запис
        // доводимо до кінця, але підтвердженим такий не вважаємо.
        let ended = self.order(cable, end);
        if !matches!(ended, Ok(()) | Err(ErrorCode::Refused)) {
            return ended.map_err(failed(true));
        }
        self.ask(cable, apply, Access::Write, self.pace.write)
            .map_err(failed(true))?;
        ended.map_err(|_| failed(true)(ErrorCode::Unconfirmed))
    }

    fn send(&self, sessions: &[Session]) -> Result<(), Failure> {
        let mut cable = self.port.cable().map_err(|error| Failure {
            error,
            started: false,
        })?;
        let mut unclear = None;
        for (i, session) in sessions.iter().enumerate() {
            match self.run(cable.as_mut(), session) {
                Ok(()) => {}
                // Сеанс закрито повністю: без наступного режим лишився б без своїх кольорів.
                Err(f) if f.error == ErrorCode::Unconfirmed => unclear = Some(f),
                Err(f) => {
                    return Err(Failure {
                        started: f.started || i > 0,
                        ..f
                    });
                }
            }
        }
        unclear.map_or(Ok(()), Err)
    }

    /// Порівнює кольори на клавішах із записаними. Ефекти й призначення прочитати не можна.
    fn compare(&self, paint: &Paint) -> Result<(), ErrorCode> {
        if paint.brightness != FULL {
            return Ok(());
        }
        sleep(self.pace.settle);
        let now = self.read_colors().map_err(|_| ErrorCode::Unconfirmed)?;
        let wanted = |key| paint.colors.iter().find(|c| c.key == key);
        let same = now
            .iter()
            .all(|c| c.color == wanted(c.key).map_or([0; 3], |w| w.color));
        if same {
            Ok(())
        } else {
            Err(ErrorCode::NotApplied)
        }
    }
}

/// Що саме записати, як після цього виглядатиме копія й чи просять записати те саме ще раз.
fn plan(
    change: &Change,
    copy: &KeyboardDetails,
) -> Result<(Vec<Session>, KeyboardDetails, bool), ErrorCode> {
    let mut next = copy.clone();
    let (sessions, again) = match change {
        Change::Lighting { lighting, again } => {
            next.effect = Some(*lighting);
            next.glow = Some(Glow::Effect);
            (protocol::effect(lighting), *again)
        }
        Change::Paint { paint, again } => {
            let mut paint = paint.clone();
            paint.colors.sort_by_key(|c| c.key);
            next.paint = Some(paint.clone());
            next.glow = Some(Glow::Paint);
            (protocol::paint(&paint)?, *again)
        }
        Change::Keymap {
            layer,
            binds,
            again,
        } => {
            let (slot, write) = match layer {
                Layer::Base => (&mut next.base, Write::BaseKeys),
                Layer::Fn => (&mut next.fn_layer, Write::FnKeys),
            };
            // Порядок у списку нічого не означає, тож і зайвого запису не дає.
            let mut binds = binds.clone();
            binds.sort_by_key(|b| b.key);
            let sessions = protocol::keys(write, &binds)?;
            *slot = Some(binds);
            (sessions, *again)
        }
        _ => return Err(ErrorCode::NotSupported),
    };
    Ok((sessions, next, again))
}

fn firmware(release: u16) -> String {
    format!("{:x}.{:02x}", release >> 8, release & 0xFF)
}

impl Device for Keyboard {
    fn kind(&self) -> DeviceKind {
        DeviceKind::Keyboard
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        let all = self.port.list()?;
        let cable = all.iter().find(|d| d.id == CABLE);
        let dongle = || all.iter().find(|d| DONGLES.contains(&d.id));
        let mut battery = vec![];
        let (found, connection) = match cable {
            Some(d) => {
                self.seen = true;
                // Доки не вдасться, а потім уже ні: це значення до запису, а не живий вигляд.
                // Після обірваного запису не читаємо: читання закінчується командою "кінець", і вона
                // могла б зберегти половину даних.
                if self.shown.is_empty() && self.copy.now.unsure.is_empty() && !self.port.is_taken()
                {
                    // Без кольорів клавіатура так само корисна: лише підсвітку не змінити.
                    self.shown = self.read_colors().unwrap_or_default();
                }
                (d, Connection::Cable)
            }
            None => {
                self.shown.clear();
                let d = dongle().ok_or(ErrorCode::NotFound)?;
                // Чужу клавіатуру з таким самим донглом не питаємо ні про що.
                if self.seen && !self.port.is_taken() {
                    battery.push(Cell {
                        part: Part::Single,
                        percent: self.read_battery()?,
                        charging: None,
                    });
                }
                (d, Connection::Dongle)
            }
        };
        Ok(Reading {
            connection,
            model: "AULA S75 Pro".into(),
            id: format!("{:04X}:{:04X}", found.id.0, found.id.1),
            // REV донгла - це прошивка донгла, а не клавіатури.
            firmware: (connection == Connection::Cable).then(|| firmware(found.release)),
            battery,
            details: self.details(),
        })
    }

    fn write(&mut self, change: &Change) -> Result<Written, ErrorCode> {
        change.check()?;
        let kind = change.write_kind().ok_or(ErrorCode::NotSupported)?;
        let before = self.copy.now.clone();
        let (sessions, mut next, again) = plan(change, &before)?;
        if next == before && !before.unsure.contains(&kind) && !again {
            return Ok(Written {
                details: Some(self.details()),
                wrote: false,
            });
        }
        if !self.port.list()?.iter().any(|d| d.id == CABLE) {
            return Err(ErrorCode::NeedCable);
        }
        if self.port.is_taken() {
            return Err(ErrorCode::Conflict);
        }
        // Обрив живлення посеред запису теж має лишити слід, тому позначка лягає на диск до нього.
        if !next.unsure.contains(&kind) {
            next.unsure.push(kind);
        }
        self.copy
            .save(next.clone())
            .map_err(|_| ErrorCode::CopyFailed)?;
        if let Err(Failure { error, started }) = self.send(&sessions) {
            if error == ErrorCode::Unconfirmed {
                return Err(error);
            }
            if started {
                return Err(ErrorCode::Interrupted);
            }
            // Клавіатура й не починала: у ній те, що було.
            let _ = self.copy.save(before);
            return Err(error);
        }
        if let Change::Paint { paint, .. } = change {
            self.compare(paint)?;
        }
        next.unsure.retain(|k| *k != kind && !settles(kind, *k));
        // Не збереглося - лишиться позначка, і наступне "Застосувати" просто запише ще раз.
        let _ = self.copy.save(next);
        Ok(Written {
            details: Some(self.details()),
            wrote: true,
        })
    }
}

/// Власні кольори пишуть і режим підсвітки, тож після них обірваний запис ефекту вже не важить.
fn settles(done: WriteKind, other: WriteKind) -> bool {
    (done, other) == (WriteKind::KeyboardPaint, WriteKind::KeyboardLight)
}
