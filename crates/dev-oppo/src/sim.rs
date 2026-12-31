//! Імітація на рівні байтів каналу RFCOMM. Записане зберігається, доки працює програма.

use crate::device::{Port, Transport};
use crate::protocol::{Query, encode, is_known_write};
use buds_core::wire::{Message, Reassembler};
use hub_core::ErrorCode;
use hub_core::sim::{Scenario, SimHandle};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Пам'ять навушників у байтах протоколу.
struct Memory {
    noise: u8,
    hold: u8,
    equalizer: u8,
    gestures: Vec<[u8; 4]>,
    wear: u8,
    game: u8,
    /// Звук Windows: це вже не навушники, але перемикається разом із ними.
    sound: bool,
    /// Перше читання режиму після запису ще віддає старе, як у справжніх.
    stale: Option<u8>,
}

impl Memory {
    fn new() -> Self {
        let taps = |side, double| {
            [
                [side, 1, 1, 1],
                [side, 1, 2, double],
                [side, 1, 3, 0],
                [side, 1, 4, 8],
                [side, 1, 6, 0],
                [side, 6, 2, 0],
            ]
        };
        Self {
            noise: 0x01,
            hold: 0x05,
            equalizer: 0,
            // Потрійний дотик ліворуч записано двома рядками.
            gestures: [&taps(1, 5)[..], &[[1, 3, 3, 0]], &taps(2, 6)].concat(),
            wear: 1,
            game: 0,
            sound: true,
            stale: None,
        }
    }

    fn read(&mut self, query: Query, scenario: Scenario) -> Vec<u8> {
        let low = scenario == Scenario::Low;
        match query {
            // Біти команд: шум, жести, еквалайзер, перемикачі, пошук, носіння.
            Query::Handshake => vec![0, 0xFF, 0x05],
            Query::ProductId => vec![0, 0x10, 0x38, 0x06],
            Query::Firmware => {
                let text = b"1,2,119,2,2,119,3,2,104";
                [&[0, 3][..], text].concat()
            }
            Query::Battery if low => vec![0, 3, 1, 9, 2, 12, 3, 60],
            Query::Battery => vec![0, 3, 1, 80, 2, 75, 3, 60],
            Query::Noise => vec![0, 1, 1, self.stale.take().unwrap_or(self.noise)],
            Query::HoldCycle => vec![0, 2, 1, self.hold],
            Query::Equalizer => vec![0, self.equalizer],
            Query::Gestures => {
                [&[0, self.gestures.len() as u8][..], &self.gestures.concat()].concat()
            }
            Query::Features => vec![0, 3, 5, 0, 4, self.wear, 6, self.game],
            // "Відмовляє" - це навушники, що лежать не у вухах.
            Query::Wearing if scenario == Scenario::Refusing => vec![0, 2, 1, 1, 2, 1],
            Query::Wearing => vec![0, 2, 1, 3, 2, 3],
        }
    }

    /// Стан відповіді на запис.
    fn write(&mut self, cmd: u16, payload: &[u8], scenario: Scenario) -> u8 {
        match (cmd, payload) {
            (0x0400, _) => {}
            (0x0404, [1, ..]) if scenario == Scenario::Refusing => return 0x0E,
            _ if scenario == Scenario::Refusing => return 0x02,
            (0x0404, [1, _, mask]) => {
                self.stale = Some(std::mem::replace(&mut self.noise, *mask));
            }
            (0x0404, [_, _, mask]) => self.hold = *mask,
            (0x0406, [slot]) => self.equalizer = *slot,
            (0x0403, [4, on]) => self.wear = *on,
            (0x0403, [_, on]) => self.game = *on,
            // Як у частини справжніх моделей: з повідомлення зберігається лише перший рядок.
            (0x0401, [_, row @ ..]) => {
                match self.gestures.iter_mut().find(|g| g[..3] == row[..3]) {
                    Some(found) => found[3] = row[3],
                    None => return 2,
                }
            }
            _ => return 1,
        }
        0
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
            memory: Arc::new(Mutex::new(Memory::new())),
        }
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Port for SimPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        match self.handle.get() {
            Scenario::Absent => Err(ErrorCode::NotFound),
            Scenario::Busy => Err(ErrorCode::ChannelBusy),
            scenario => Ok(Box::new(SimBuds {
                scenario,
                memory: self.memory.clone(),
                frames: Reassembler::default(),
                out: vec![],
            })),
        }
    }

    fn connect(&self) -> Result<(), ErrorCode> {
        if self.handle.get() == Scenario::Absent {
            self.handle.set(Scenario::Ready);
        }
        self.memory().sound = true;
        Ok(())
    }

    fn disconnect(&self) -> Result<(), ErrorCode> {
        self.handle.set(Scenario::Absent);
        self.memory().sound = false;
        Ok(())
    }

    fn has_sound(&self) -> Option<bool> {
        Some(self.memory().sound)
    }

    fn take_sound(&self) -> Result<(), ErrorCode> {
        self.memory().sound = true;
        Ok(())
    }
}

struct SimBuds {
    scenario: Scenario,
    memory: Arc<Mutex<Memory>>,
    frames: Reassembler,
    out: Vec<u8>,
}

impl Transport for SimBuds {
    fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
        for asked in self.frames.push(bytes) {
            let query = Query::ALL
                .into_iter()
                .find(|q| q.message(asked.seq) == asked);
            let mut memory = self.memory.lock().unwrap_or_else(PoisonError::into_inner);
            let payload = match query {
                Some(query) => memory.read(query, self.scenario),
                None if is_known_write(&asked) => {
                    vec![memory.write(asked.cmd, &asked.payload, self.scenario)]
                }
                // Незнайома команда означає помилку в програмі, а не в навушниках.
                None => return Err(ErrorCode::NotSupported),
            };
            if self.scenario != Scenario::Asleep {
                self.out.extend(encode(&Message {
                    cmd: asked.cmd | 0x8000,
                    seq: asked.seq,
                    payload,
                }));
            }
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Vec<u8>, ErrorCode> {
        Ok(std::mem::take(&mut self.out))
    }
}
