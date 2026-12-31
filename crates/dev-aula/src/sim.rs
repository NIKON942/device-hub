//! Імітація на рівні пакетів. Порядок команд перевіряє строго: зайвий чи пропущений пакет - помилка.
//! Записане зберігається, доки працює програма.

use crate::device::{Cable, Port, Usb};
use crate::protocol::{APPLY, BEGIN, BLOCK, END, Frame, Packet, READ_COLORS, Write};
use crate::{CABLE, DONGLES};
use hub_core::ErrorCode;
use hub_core::sim::{Scenario, SimHandle};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    Begun,
    /// Команда запису й скільки пакетів даних ще має прийти.
    Data(u8, u8),
    Saved,
    /// Скільки блоків кольорів уже віддано.
    Reading(usize),
}

#[derive(Default)]
pub struct Memory {
    step: Step,
    /// Дані поточного запису.
    incoming: Vec<u8>,
    reply: Option<Packet>,
    /// Останні дані кожної команди запису.
    pub flash: BTreeMap<u8, Vec<u8>>,
    /// Скільки разів писали у flash: пам'ять клавіатури зношується.
    pub writes: usize,
    /// Скільки ще пакетів прийме кабель, перш ніж "відірветься".
    pub cut_after: Option<usize>,
    /// Скільки разів поспіль відповісти "зайнята".
    pub busy: u8,
    /// На "кінець" завжди відповідати "зайнята", хоч дані й збережено.
    pub vague_end: bool,
}

impl Memory {
    /// Рядок підсвітки: ефект чи власні кольори.
    fn colors(&self) -> Vec<u8> {
        let light = self.flash.get(&(Write::Light as u8));
        match light {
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
        }
    }

    fn take(&mut self, p: &Packet) -> Result<(), ErrorCode> {
        if let Some(left) = &mut self.cut_after {
            *left = left.checked_sub(1).ok_or(ErrorCode::Io)?;
        }
        if let Step::Data(op, left) = self.step
            && left > 0
        {
            self.incoming.extend(p);
            self.step = Step::Data(op, left - 1);
            return Ok(());
        }
        let mut reply = *p;
        reply[3] = 0x01;
        if self.busy > 0 {
            self.busy -= 1;
            reply[3] = 0xFF;
            self.reply = Some(reply);
            return Ok(());
        }
        let write = Write::ALL.into_iter().find(|w| *w as u8 == p[1]);
        self.step = match (self.step, p[1], write) {
            _ if p[0] != 0x04 => return Err(ErrorCode::BadReply),
            (Step::Idle, BEGIN, _) => Step::Begun,
            (Step::Begun, op, Some(w)) => {
                let expected = if w == Write::Light { 1 } else { 9 };
                if p[8] != expected {
                    return Err(ErrorCode::BadReply);
                }
                self.incoming.clear();
                Step::Data(op, p[8])
            }
            (Step::Data(op, 0), END, _) => {
                if !self.incoming.ends_with(&[0xAA, 0x55]) {
                    return Err(ErrorCode::BadReply);
                }
                self.flash.insert(op, std::mem::take(&mut self.incoming));
                self.writes += 1;
                Step::Saved
            }
            (Step::Saved, END, _) if self.vague_end => Step::Saved,
            (Step::Saved, APPLY, _) => Step::Idle,
            (Step::Idle, READ_COLORS, _) => Step::Reading(0),
            (Step::Reading(9), END, _) => Step::Idle,
            _ => return Err(ErrorCode::BadReply),
        };
        if self.vague_end && p[1] == END && matches!(self.step, Step::Saved) {
            reply[3] = 0xFF;
        }
        self.reply = Some(reply);
        Ok(())
    }

    fn give(&mut self) -> Result<Packet, ErrorCode> {
        if let Some(reply) = self.reply.take() {
            return Ok(reply);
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
            Scenario::Absent => Ok(vec![]),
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

    fn cable(&self) -> Result<Box<dyn Cable>, ErrorCode> {
        // Новий сеанс: усе, що обірвалося, забуто.
        lock(&self.memory).step = Step::Idle;
        Ok(Box::new(SimCable {
            refusing: self.handle.get() == Scenario::Refusing,
            memory: self.memory.clone(),
        }))
    }

    fn ask_dongle(&self, frame: &Frame) -> Result<Option<Frame>, ErrorCode> {
        let mut reply = *frame;
        reply[3] = 9;
        Ok(Some(reply))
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
