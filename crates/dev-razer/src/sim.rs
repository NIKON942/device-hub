//! Імітація на рівні байтів: справжні кодування й розбір працюють так само, як із мишею.
//! Записане зберігається, доки працює програма.

use crate::chroma;
use crate::device::{Port, Transport};
use crate::protocol::{Query, REPORT_LEN, Report, button_code, is_known_write, is_read, reply};
use hub_core::bluetooth::Nearby;
use hub_core::sim::{Scenario, SimHandle};
use hub_core::{ErrorCode, MouseButton};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// Пам'ять миші: аргументи відповіді за класом і командою читання, кнопки окремо за кодом.
struct Memory {
    values: BTreeMap<(u8, u8), Vec<u8>>,
    buttons: BTreeMap<u8, [u8; 7]>,
}

const STAGES: [u16; 5] = [400, 800, 1600, 3200, 6400];

impl Memory {
    fn new() -> Self {
        let mut stages = vec![1, 3, STAGES.len() as u8];
        for (i, dpi) in STAGES.iter().enumerate() {
            let [high, low] = dpi.to_be_bytes();
            stages.extend([i as u8 + 1, high, low, high, low, 0, 0]);
        }
        let values = [
            (Query::Firmware, vec![1, 4]),
            (Query::Battery, vec![0, 163]),
            (Query::Dpi, vec![0, 0x06, 0x40, 0x06, 0x40, 0, 0]),
            (Query::PollingRate, vec![1]),
            (Query::Serial, b"SIM0000000000001".to_vec()),
            (Query::Idle, vec![0x01, 0x2C]),
            (Query::LowThreshold, vec![0x26]),
            (Query::DpiStages, stages),
        ];
        let buttons = [
            (MouseButton::Left, [1, 1, 1, 0, 0, 0, 0]),
            (MouseButton::Right, [1, 1, 2, 0, 0, 0, 0]),
            (MouseButton::Wheel, [1, 1, 3, 0, 0, 0, 0]),
            (MouseButton::TopFront, [6, 1, 1, 0, 0, 0, 0]),
            (MouseButton::TopBack, [6, 1, 2, 0, 0, 0, 0]),
            // Ctrl+Shift+M: так міг би бути записаний мут у Discord.
            (MouseButton::Forward, [2, 2, 3, 0x10, 0, 0, 0]),
            (MouseButton::Back, [1, 1, 4, 0, 0, 0, 0]),
        ];
        Self {
            values: values
                .into_iter()
                .map(|(q, data)| (command(&q.encode()), data))
                .collect(),
            buttons: buttons.map(|(b, raw)| (button_code(b), raw)).into(),
        }
    }

    /// Статус і дані відповіді.
    fn answer(&mut self, r: &Report) -> (u8, Vec<u8>) {
        let (class, id) = command(r);
        let data = &r[8..8 + r[5] as usize];
        match (class, id) {
            (2, 0x8C) => match self.buttons.get(&data[1]) {
                Some(raw) => (2, [&data[..3], raw].concat()),
                None => (3, vec![]),
            },
            (2, _) => match self.buttons.get_mut(&data[1]) {
                Some(raw) => {
                    raw.copy_from_slice(&data[3..10]);
                    (2, data.to_vec())
                }
                None => (3, vec![]),
            },
            _ if is_read(r) => (2, self.values[&(class, id)].clone()),
            _ => {
                self.values.insert((class, id | 0x80), data.to_vec());
                (2, data.to_vec())
            }
        }
    }
}

fn command(r: &Report) -> (u8, u8) {
    (r[6], r[7])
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
}

impl Port for SimPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        match self.handle.get() {
            Scenario::Absent | Scenario::Bluetooth => Err(ErrorCode::NotFound),
            scenario => Ok(Box::new(SimMouse {
                scenario,
                memory: self.memory.clone(),
                last: [0; REPORT_LEN],
            })),
        }
    }

    fn bluetooth(&self) -> Option<Nearby> {
        (self.handle.get() == Scenario::Bluetooth).then_some(Nearby { battery: Some(64) })
    }
}

struct SimMouse {
    scenario: Scenario,
    memory: Arc<Mutex<Memory>>,
    last: Report,
}

impl Transport for SimMouse {
    fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
        // Незнайома команда означає помилку в програмі, а не в миші.
        if !Query::all().any(|q| q.encode() == *report) && !is_known_write(report) {
            return Err(ErrorCode::NotSupported);
        }
        self.last = *report;
        Ok(())
    }

    fn receive(&mut self) -> Result<Report, ErrorCode> {
        let request = &self.last;
        match self.scenario {
            Scenario::Asleep => return Ok(reply(request, 4, &[])),
            Scenario::Busy => {
                let mut other = *request;
                other[7] ^= 1;
                return Ok(reply(&other, 2, &[]));
            }
            Scenario::Refusing if !is_read(request) => return Ok(reply(request, 5, &[])),
            Scenario::Low if command(request) == command(&Query::Battery.encode()) => {
                return Ok(reply(request, 2, &[0, 20]));
            }
            _ => {}
        }
        let (status, data) = self
            .memory
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answer(request);
        Ok(reply(request, status, &data))
    }
}

/// Huntsman Mini: пам'ятає лише те, що справжня вміє віддати.
pub struct KeyboardPort {
    handle: SimHandle,
    /// Яскравість і режим гри.
    memory: Arc<Mutex<[u8; 2]>>,
}

impl KeyboardPort {
    pub fn new(handle: SimHandle) -> Self {
        Self {
            handle,
            memory: Arc::new(Mutex::new([178, 0])),
        }
    }
}

impl Port for KeyboardPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        match self.handle.get() {
            Scenario::Absent | Scenario::Bluetooth => Err(ErrorCode::NotFound),
            scenario => Ok(Box::new(SimKeyboard {
                scenario,
                memory: self.memory.clone(),
                last: [0; REPORT_LEN],
            })),
        }
    }
}

struct SimKeyboard {
    scenario: Scenario,
    memory: Arc<Mutex<[u8; 2]>>,
    last: Report,
}

impl Transport for SimKeyboard {
    fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
        if !chroma::is_known_read(report) && !chroma::is_known_write(report) {
            return Err(ErrorCode::NotSupported);
        }
        self.last = *report;
        Ok(())
    }

    fn receive(&mut self) -> Result<Report, ErrorCode> {
        let r = &self.last;
        match self.scenario {
            Scenario::Asleep => return Ok(reply(r, 4, &[])),
            Scenario::Busy => {
                let mut other = *r;
                other[7] ^= 1;
                return Ok(reply(&other, 2, &[]));
            }
            Scenario::Refusing if !is_read(r) => return Ok(reply(r, 5, &[])),
            _ => {}
        }
        let mut memory = self.memory.lock().unwrap_or_else(PoisonError::into_inner);
        let [light, game] = &mut *memory;
        let data = match command(r) {
            (0x00, 0x81) => vec![2, 1],
            (0x0F, 0x84) => vec![r[8], r[9], *light],
            (0x03, 0x80) => vec![r[8], r[9], *game],
            (class, _) => {
                match (class, r[7]) {
                    (0x0F, 0x04) => *light = r[10],
                    (0x03, 0x00) => *game = r[10],
                    _ => {}
                }
                r[8..8 + usize::from(r[5])].to_vec()
            }
        };
        Ok(reply(r, 2, &data))
    }
}
