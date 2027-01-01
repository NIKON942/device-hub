//! Імітація на рівні пакетів. Порядок команд перевіряє строго: зайвий чи пропущений пакет - помилка.
//! Записане зберігається, доки працює програма.

use crate::device::{Answered, Cable, Port, Radio, Screen, Usb};
use crate::protocol::{
    APPLY, BEGIN, BEGIN_MACROS, BLOCK, CHUNK, END, Frame, LIVE, LIVE_PACKETS, MACRO_PACKETS,
    Packet, READ_COLORS, Stored, Write,
};
use crate::{CABLE, DONGLES};
use hub_core::ErrorCode;
use hub_core::bluetooth::Nearby;
use hub_core::sim::{Scenario, SimHandle};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Begun,
    BegunMacros,
    /// Команда запису й скільки пакетів даних ще має прийти.
    Data(u8, u8),
    /// Скільки пакетів живого кадру ще має прийти.
    Live(usize),
    /// Скільки шматків картинки ще має прийти окремим каналом.
    Screen(usize),
    Saved,
    SavedMacros,
    /// Скільки блоків кольорів уже віддано.
    Reading(usize),
    /// Яку пам'ять читаємо й скільки пакетів уже віддано.
    Recalling(Stored, usize),
}

/// Команда, якою пишуть цей блок. Лише блоки, що через донгл ідуть 21 кадром.
fn written_by(block: Stored) -> Option<u8> {
    let write = match block {
        Stored::Colors => Write::Colors,
        Stored::BaseKeys => Write::BaseKeys,
        Stored::FnKeys => Write::FnKeys,
        _ => return None,
    };
    Some(write as u8)
}

/// Решта стертого пакета після нулів донгла.
const ERASED: u32 = (64 - crate::protocol::SPILL) * 0xFF;

#[derive(Default)]
pub struct Memory {
    step: Step,
    /// Дані поточного запису.
    incoming: Vec<u8>,
    reply: Option<Packet>,
    /// Останні дані кожної команди запису.
    pub flash: BTreeMap<u8, Vec<u8>>,
    /// Блоки, за якими лишилися нулі останнього кадру донгла.
    spilled: Vec<Stored>,
    /// Скільки разів писали у flash: пам'ять клавіатури зношується.
    pub writes: usize,
    /// Скільки ще пакетів запису прийме кабель, перш ніж "відірветься".
    pub cut_after: Option<usize>,
    /// Скільки разів поспіль відповісти "зайнята".
    pub busy: u8,
    /// Те саме на команду читання пам'яті.
    pub busy_reads: u8,
    /// Запис підтвердити, але даних не змінити.
    pub stuck: bool,
    /// Остання команда нижньої й бокової підсвітки.
    pub side: Option<u8>,
    /// Підсвітку вимкнули на самій клавіатурі.
    pub dark: bool,
    /// На "кінець" завжди відповідати "зайнята", хоч дані й збережено.
    pub vague_end: bool,
    /// Пропустити підтвердження читання й одразу віддати дані.
    pub hasty: bool,
    /// Сума прочитаного не збігається.
    pub garbled: bool,
    /// Те саме, але лише після наступного запису.
    pub garbled_after_write: bool,
    /// Прошивка не знає команд читання пам'яті.
    pub forgetful: bool,
    /// З донглом говорить інша клавіатура.
    pub foreign: bool,
    /// Кадр запису дійшов, але Windows повернула помилку.
    pub broken_send: bool,
    /// Після початку запису макросів власні призначення не діють, доки не прийде `BEGIN`.
    pub bypassed: bool,
    /// Прошивка не віддає макросів, а решту пам'яті читає.
    pub no_macros: bool,
    /// Останній установлений час.
    pub clock: Vec<u8>,
    /// Останній живий кадр, скільки їх показано й скільки разів ще відмовити.
    pub live: Vec<u8>,
    pub live_frames: usize,
    pub busy_live: usize,
    /// Скільки ще пакетів живого кадру прийме кабель.
    pub cut_live: Option<usize>,
    /// Скільки тиші треба, щоб забути обірване. `None` - забуває, щойно канал відкрито знову.
    pub watchdog: Option<Duration>,
    /// Скільки після живого кадру дані запису йдуть не туди, хоча сторінку вже стерто.
    pub lamp: Duration,
    heard: Option<Instant>,
    lit: Option<Instant>,
    /// Пам'ять екрана й скільки разів її записано.
    pub screen: Vec<u8>,
    pub screen_writes: usize,
    /// Шматків картинки не підтверджує.
    pub mute: bool,
    /// Стільки разів відмовить останній команді запису макросів.
    pub busy_last: usize,
}

impl Memory {
    /// Рядок підсвітки: ефект чи власні кольори. Як і справжня прошивка, замість `FF` віддає `FD`.
    fn colors(&self) -> Vec<u8> {
        let light = self.flash.get(&(Write::Light as u8));
        let mut all: Vec<u8> = match light {
            _ if self.dark => (0..BLOCK / 4).flat_map(|i| [i as u8, 0, 0, 0]).collect(),
            Some(l) if l[0] == 0x80 => {
                let mut all = self.flash[&(Write::Colors as u8)].clone();
                (0..BLOCK / 4 - 1).for_each(|i| all[i * 4] = i as u8);
                all
            }
            Some(l) if l[0] == 0 => (0..BLOCK / 4).flat_map(|i| [i as u8, 0, 0, 0]).collect(),
            Some(l) if l[8] == 0 => (0..BLOCK / 4)
                .flat_map(|i| [i as u8, l[1], l[2], l[3]])
                .collect(),
            // Заводська веселка, застиглий кадр.
            _ => (0..BLOCK / 4)
                .flat_map(|i| [i as u8, 255 - i as u8, (i * 5) as u8, 90])
                .collect(),
        };
        for cell in all.as_chunks_mut::<4>().0 {
            cell[1..].iter_mut().for_each(|v| *v = (*v).min(0xFD));
        }
        all
    }

    fn recall(&self, what: Stored) -> Vec<u8> {
        let write = match what {
            Stored::Info => {
                let mut all = vec![0xFF; 64];
                all[..10].copy_from_slice(&[0x40, 0x30, 0, 0, 0x45, 0x0C, 0x0A, 0x80, 0x10, 0x01]);
                return all;
            }
            Stored::Settings => Write::Options,
            Stored::Light => Write::Light,
            Stored::Colors => Write::Colors,
            Stored::BaseKeys => Write::BaseKeys,
            Stored::FnKeys => Write::FnKeys,
            Stored::Macros => Write::Macros,
        };
        if what == Stored::Settings && !self.flash.contains_key(&(write as u8)) {
            let mut all = vec![0; 64];
            (all[1], all[8]) = (1, 1);
            all[62..].copy_from_slice(&[0xAA, 0x55]);
            return all;
        }
        // Стерта пам'ять - самі `FF`.
        let mut all = self.flash.get(&(write as u8)).cloned().unwrap_or_default();
        all.resize(usize::from(what.count()) * 64, 0xFF);
        all
    }

    fn take(&mut self, p: &Packet) -> Result<(), ErrorCode> {
        if let (Some(limit), Some(at)) = (self.watchdog, self.heard)
            && at.elapsed() > limit
        {
            self.step = Step::Idle;
        }
        self.heard = Some(Instant::now());
        let live = matches!(self.step, Step::Live(_)) || p[1] == LIVE;
        if let Some(left) = self.cut_live.as_mut().filter(|_| live) {
            *left = left.checked_sub(1).ok_or(ErrorCode::Io)?;
        }
        let writing = matches!(p[1], BEGIN | BEGIN_MACROS)
            || matches!(
                self.step,
                Step::Begun
                    | Step::BegunMacros
                    | Step::Data(..)
                    | Step::Screen(_)
                    | Step::Saved
                    | Step::SavedMacros
            );
        if let Some(left) = self.cut_after.as_mut().filter(|_| writing) {
            *left = left.checked_sub(1).ok_or(ErrorCode::Io)?;
        }
        if let Step::Data(op, left) = self.step
            && left > 0
        {
            self.incoming.extend(p);
            self.step = Step::Data(op, left - 1);
            return Ok(());
        }
        if let Step::Live(left @ 1..) = self.step {
            self.incoming.extend(p);
            self.step = Step::Live(left - 1);
            return Ok(());
        }
        let mut reply = *p;
        reply[3] = 0x01;
        if self.busy > 0 && writing {
            self.busy -= 1;
            reply[3] = 0xFF;
            self.reply = Some(reply);
            return Ok(());
        }
        let write = Write::ALL.into_iter().find(|w| *w as u8 == p[1]);
        let stored = Stored::ALL.into_iter().find(|s| *s as u8 == p[1]);
        if let (Step::Idle, Some(what)) = (self.step, stored) {
            if p[8] != what.count() {
                return Err(ErrorCode::BadReply);
            }
            let refuses = self.forgetful || (self.no_macros && what == Stored::Macros);
            if refuses || self.busy_reads > 0 {
                self.busy_reads = self.busy_reads.saturating_sub(1);
                reply[3] = 0xFF;
            } else {
                self.step = Step::Recalling(what, 0);
            }
            self.reply = (reply[3] == 0xFF || !self.hasty).then_some(reply);
            return Ok(());
        }
        self.step = match (self.step, p[1], write) {
            _ if p[0] != 0x04 => return Err(ErrorCode::BadReply),
            (Step::Idle, BEGIN, _) => {
                self.bypassed = false;
                Step::Begun
            }
            (Step::Idle, BEGIN_MACROS, _) => {
                self.bypassed = true;
                Step::BegunMacros
            }
            (Step::BegunMacros, op, Some(Write::Macros)) => {
                assert!(p[8] > 0 && usize::from(p[8]) <= MACRO_PACKETS);
                self.incoming.clear();
                Step::Data(op, p[8])
            }
            (Step::Idle, LIVE, _) if self.busy_live > 0 => {
                self.busy_live -= 1;
                reply[3] = 0xFF;
                Step::Idle
            }
            (Step::Idle, LIVE, _) => {
                assert_eq!(p[8], LIVE_PACKETS);
                self.incoming.clear();
                Step::Live(LIVE_PACKETS.into())
            }
            (Step::Live(0), END, _) => {
                self.live = std::mem::take(&mut self.incoming);
                self.live_frames += 1;
                self.lit = Some(Instant::now());
                // Так клавіатура інколи відповідає й на показаний кадр.
                reply[3] = 0xFF;
                Step::Idle
            }
            (Step::Begun, 0x72, _) => {
                let count = usize::from(p[8]) | usize::from(p[9]) << 8;
                assert!(p[2] == 1 && (1..=2215).contains(&count));
                self.incoming.clear();
                Step::Screen(count)
            }
            (Step::Screen(0), END, _) => {
                self.screen = std::mem::take(&mut self.incoming);
                self.screen_writes += 1;
                if self.vague_end {
                    self.incoming.clone_from(&self.screen);
                    reply[3] = 0xFF;
                    Step::Screen(0)
                } else {
                    Step::Idle
                }
            }
            (Step::Begun, op, Some(w)) if w != Write::Macros => {
                let expected = match w {
                    Write::Light | Write::Options | Write::Clock => 1,
                    _ => 9,
                };
                if p[8] != expected {
                    return Err(ErrorCode::BadReply);
                }
                self.incoming.clear();
                Step::Data(op, p[8])
            }
            (Step::Data(op, 0), END, _) => {
                // Ефект, записаний донглом, коротший, і повертають його так само.
                let short = op == Write::Light as u8 && self.incoming[14..16] == [0xAA, 0x55];
                if !short && !self.incoming.ends_with(&[0xAA, 0x55]) {
                    return Err(ErrorCode::BadReply);
                }
                let data = std::mem::take(&mut self.incoming);
                if op == Write::Clock as u8 {
                    self.clock = data;
                    self.step = Step::Idle;
                    if self.vague_end {
                        reply[3] = 0xFF;
                        self.step = Step::Data(op, 0);
                        self.incoming = self.clock.clone();
                    }
                    self.reply = Some(reply);
                    return Ok(());
                }
                let astray = self.lit.is_some_and(|at| at.elapsed() < self.lamp);
                if op == Write::Light as u8 && data[0] >> 4 == 2 {
                    // Сторінку ефекту вже стерто, а нового на її місце прошивка не пише.
                    self.side = Some(data[0]);
                    self.flash.remove(&op);
                } else if astray {
                    self.flash.insert(op, vec![0xFF; data.len()]);
                } else if !self.stuck {
                    self.flash.insert(op, data);
                }
                self.spilled.retain(|block| written_by(*block) != Some(op));
                self.writes += 1;
                if op == Write::Macros as u8 {
                    Step::SavedMacros
                } else if op == Write::Options as u8 {
                    self.garbled |= std::mem::take(&mut self.garbled_after_write);
                    Step::Idle
                } else {
                    Step::Saved
                }
            }
            (step @ (Step::Saved | Step::SavedMacros), END, _) if self.vague_end => step,
            (Step::SavedMacros, BEGIN, _) if self.busy_last > 0 => {
                self.busy_last -= 1;
                reply[3] = 0xFF;
                Step::SavedMacros
            }
            (Step::SavedMacros, BEGIN, _) => {
                self.garbled |= std::mem::take(&mut self.garbled_after_write);
                self.bypassed = false;
                Step::Idle
            }
            (Step::Saved, APPLY, _) => {
                self.garbled |= std::mem::take(&mut self.garbled_after_write);
                Step::Idle
            }
            (Step::Idle, READ_COLORS, _) => Step::Reading(0),
            (Step::Reading(9), END, _) => Step::Idle,
            (Step::Recalling(what, n), END, _) if n == usize::from(what.count()) => {
                let sum: u32 = self.recall(what).iter().map(|b| u32::from(*b)).sum();
                // Прошивка захоплює ще один пакет: за макросами лежить шар Fn.
                let sum = match what {
                    Stored::Macros => {
                        let next = self.recall(Stored::FnKeys);
                        sum + next[..64].iter().map(|b| u32::from(*b)).sum::<u32>()
                    }
                    _ if self.spilled.contains(&what) => sum + ERASED,
                    _ => sum,
                };
                let sum = if self.garbled { sum / 2 } else { sum };
                reply[4..8].copy_from_slice(&sum.to_le_bytes());
                Step::Idle
            }
            _ => return Err(ErrorCode::BadReply),
        };
        if self.vague_end && p[1] == END && matches!(self.step, Step::Saved | Step::SavedMacros) {
            reply[3] = 0xFF;
        }
        self.reply = Some(reply);
        Ok(())
    }

    /// Кадр донгла: пишеться одразу, у відповідь повертається його початок.
    fn hear(&mut self, f: &Frame) -> Option<Frame> {
        if let Some(left) = &mut self.cut_after {
            *left = left.checked_sub(1)?;
        }
        let sum = f[..31].iter().fold(0, |sum: u8, b| sum.wrapping_add(*b));
        assert_eq!(sum, f[31]);
        let mut reply = *f;
        match f[0] {
            0x20 => reply[3] = 9,
            0x02 => {
                let pid = if self.foreign { 0x0B } else { 0x0A };
                let known = [0x40, 0x30, 0, 0, 0x45, 0x0C, pid, 0x80, 0x10, 0x01];
                reply[3..13].copy_from_slice(&known);
            }
            command => {
                let write = Write::ALL.into_iter().find(|w| w.over_dongle() == command);
                let write = write.expect("a known command");
                let part = &f[3..3 + usize::from(f[1])];
                if write == Write::Clock {
                    self.clock = part.to_vec();
                    return Some(reply);
                }
                if write == Write::Light && part[0] >> 4 == 2 {
                    self.side = Some(part[0]);
                } else if matches!(write, Write::Light | Write::Options) {
                    let mut all = [0; 64];
                    all[..part.len()].copy_from_slice(part);
                    self.flash.insert(write as u8, all.to_vec());
                } else if write == Write::Macros {
                    if f[2] == 0 {
                        self.incoming.clear();
                    }
                    assert_eq!(self.incoming.len(), usize::from(f[2]) * 28);
                    assert!(f[2] < 36);
                    self.incoming.extend(part);
                    // Останній кадр коротший або порожній.
                    if f[1] == 28 {
                        return Some(reply);
                    }
                    let all = std::mem::take(&mut self.incoming);
                    self.flash.insert(write as u8, all);
                } else {
                    if f[2] == 0 {
                        self.incoming.clear();
                    }
                    assert_eq!(self.incoming.len(), usize::from(f[2]) * 28);
                    self.incoming.extend(part);
                    if f[2] < 20 {
                        return Some(reply);
                    }
                    assert_eq!(self.incoming.len(), BLOCK);
                    let block = |b: &Stored| written_by(*b) == Some(write as u8);
                    self.spilled.extend(Stored::ALL.into_iter().filter(block));
                    let all = std::mem::take(&mut self.incoming);
                    self.flash.insert(write as u8, all);
                }
                self.writes += 1;
            }
        }
        Some(reply)
    }

    fn give(&mut self) -> Result<Packet, ErrorCode> {
        if let Some(reply) = self.reply.take() {
            return Ok(reply);
        }
        if let Step::Recalling(what, i) = self.step {
            let all = self.recall(what);
            self.step = Step::Recalling(what, i + 1);
            return all[i * 64..]
                .first_chunk()
                .copied()
                .ok_or(ErrorCode::BadReply);
        }
        let Step::Reading(i) = self.step else {
            return Err(ErrorCode::BadReply);
        };
        let colors = self.colors();
        let packet = colors[i * 64..].first_chunk().ok_or(ErrorCode::BadReply)?;
        self.step = Step::Reading(i + 1);
        Ok(*packet)
    }
}

pub struct SimPort {
    handle: SimHandle,
    memory: Arc<Mutex<Memory>>,
}

impl SimPort {
    pub fn new(handle: SimHandle) -> Self {
        Self {
            handle,
            memory: Arc::default(),
        }
    }

    #[cfg(test)]
    pub fn memory(&self) -> Arc<Mutex<Memory>> {
        self.memory.clone()
    }
}

pub fn lock(memory: &Mutex<Memory>) -> MutexGuard<'_, Memory> {
    memory.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Port for SimPort {
    fn list(&self) -> Result<Vec<Usb>, ErrorCode> {
        let usb = |id| {
            Ok(vec![Usb {
                id,
                release: 0x0110,
            }])
        };
        match self.handle.get() {
            Scenario::Absent | Scenario::Bluetooth => Ok(vec![]),
            Scenario::Asleep => Err(ErrorCode::Asleep),
            Scenario::Busy => Err(ErrorCode::Conflict),
            // Заряд клавіатура віддає лише через донгл.
            Scenario::Low => usb(DONGLES[0]),
            Scenario::Ready | Scenario::Refusing => usb(CABLE),
        }
    }

    fn is_taken(&self) -> bool {
        false
    }

    fn cable(&self) -> Result<Box<dyn Cable + Send>, ErrorCode> {
        // Новий сеанс: усе, що обірвалося, забуто.
        let mut memory = lock(&self.memory);
        if memory.watchdog.is_none() {
            memory.step = Step::Idle;
        }
        drop(memory);
        Ok(Box::new(SimCable {
            refusing: self.handle.get() == Scenario::Refusing,
            memory: self.memory.clone(),
        }))
    }

    fn screen(&self) -> Result<Box<dyn Screen>, ErrorCode> {
        Ok(Box::new(SimPanel(self.memory.clone())))
    }

    fn radio(&self, request: &Frame) -> Result<Option<Answered>, ErrorCode> {
        let mut radio = SimRadio(self.memory.clone());
        let reply = radio.ask(request)?;
        Ok(reply.map(|r| (Box::new(radio) as Box<dyn Radio>, r)))
    }

    fn bluetooth(&self) -> Option<Nearby> {
        (self.handle.get() == Scenario::Bluetooth).then_some(Nearby { battery: Some(64) })
    }
}

struct SimPanel(Arc<Mutex<Memory>>);

impl Screen for SimPanel {
    fn send(&mut self, chunk: &[u8]) -> Result<Vec<u8>, ErrorCode> {
        let mut memory = lock(&self.0);
        if let Some(left) = &mut memory.cut_after {
            *left = left.checked_sub(1).ok_or(ErrorCode::Io)?;
        }
        assert_eq!(chunk.len(), CHUNK);
        let Step::Screen(left @ 1..) = memory.step else {
            return Err(ErrorCode::Timeout);
        };
        memory.incoming.extend(chunk);
        memory.step = Step::Screen(left - 1);
        if memory.mute {
            return Err(ErrorCode::Timeout);
        }
        Ok(vec![0x01, 0x5A, 0x02])
    }
}

struct SimRadio(Arc<Mutex<Memory>>);

impl Radio for SimRadio {
    fn ask(&mut self, frame: &Frame) -> Result<Option<Frame>, ErrorCode> {
        let mut memory = lock(&self.0);
        let reply = memory.hear(frame);
        if memory.broken_send && !matches!(frame[0], 0x02 | 0x20) {
            return Err(ErrorCode::Io);
        }
        Ok(reply)
    }
}

struct SimCable {
    refusing: bool,
    memory: Arc<Mutex<Memory>>,
}

impl Cable for SimCable {
    fn send(&mut self, packet: &Packet) -> Result<(), ErrorCode> {
        let mut memory = lock(&self.memory);
        if self.refusing && packet[..2] == [0x04, BEGIN] {
            memory.busy = 1;
        }
        memory.take(packet)
    }

    fn receive(&mut self) -> Result<Packet, ErrorCode> {
        lock(&self.memory).give()
    }
}
