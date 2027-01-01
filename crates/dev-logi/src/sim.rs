//! Імітація приймача з однією клавіатурою на рівні байтів. Її ID вигаданий: `FFFF`.

use crate::device::{Link, Port};
use crate::protocol::{BATTERY, FIRMWARE, Known, LONG, LONG_LEN, NAME, SHORT, SHORT_LEN, UNIFIED};
use hub_core::ErrorCode;
use hub_core::sim::{Scenario, SimHandle};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum Kind {
    Modern,
    Unified,
    /// Заряду не називає.
    Silent,
    /// Старий протокол 1.0.
    Old,
}

pub struct SimPort(pub SimHandle);

impl Port for SimPort {
    fn receivers(&self) -> Result<Vec<Box<dyn Link>>, ErrorCode> {
        Ok(match self.0.get() {
            Scenario::Absent | Scenario::Bluetooth => vec![],
            scenario => vec![Box::new(Model::new(Kind::Modern, "K235", scenario))],
        })
    }
}

pub struct Model {
    kind: Kind,
    name: &'static str,
    scenario: Scenario,
    queue: VecDeque<Vec<u8>>,
}

/// Номери можливостей нижче, у `answer`.
pub const KNOWN: [Known; 4] = [
    (1, 3, NAME),
    (1, 2, FIRMWARE),
    (1, 5, BATTERY),
    (1, 6, UNIFIED),
];

const FULL_NAME: &[u8] = b"Wireless Keyboard K235";

impl Model {
    fn new(kind: Kind, name: &'static str, scenario: Scenario) -> Self {
        Self {
            kind,
            name,
            scenario,
            queue: VecDeque::new(),
        }
    }

    /// Дані відповіді або номер помилки протоколу 1.0.
    fn answer(&self, r: &[u8]) -> Result<Vec<u8>, u8> {
        let (device, index, function, a) = (r[1], r[2], r[3] >> 4, r[4]);
        if device == 0xFF {
            return match a {
                0x20 => Ok(vec![a, 0, 8, 0xFF, 0xFF, 0, 0, 1]),
                0x40 => Ok([&[a, self.name.len() as u8], self.name.as_bytes()].concat()),
                _ => Err(3),
            };
        }
        match self.scenario {
            Scenario::Asleep => return Err(9),
            Scenario::Busy => return Err(7),
            _ => {}
        }
        if self.kind == Kind::Old {
            return match (index, r[3], a) {
                (0x81, 0xF1, 1) => Ok(vec![1, 0x24, 0x01]),
                (0x81, 0xF1, 2) => Ok(vec![2, 0, 0x17]),
                (0x81, 0x07, _) => Ok(vec![3, 0, 0]),
                (0x81, _, _) => Err(2),
                _ => Err(1),
            };
        }
        let percent = if self.scenario == Scenario::Low {
            5
        } else {
            70
        };
        Ok(match (index, function) {
            (0, 1) => vec![4, 5, r[6]],
            (0, _) => vec![match (self.kind, u16::from_be_bytes([a, r[5]])) {
                (_, 0x0005) => 3,
                (_, 0x0003) => 2,
                (Kind::Modern, 0x1000) => 5,
                (Kind::Unified, 0x1004) => 6,
                _ => 0,
            }],
            (3, 0) => vec![FULL_NAME.len() as u8],
            (3, 1) => FULL_NAME.iter().skip(a.into()).take(16).copied().collect(),
            // Спершу завантажувач, потім основна прошивка.
            (2, 1) => vec![u8::from(a == 0), b'R', b'B', b'K', 0x12, 0x34, 0, 0x56, 0],
            (5, 0) => vec![percent, 50, 0],
            (6, 1) => vec![0, 4, 0],
            _ => return Err(1),
        })
    }
}

impl Link for Model {
    fn slots(&self) -> u8 {
        2
    }

    fn send(&mut self, r: &[u8]) -> Result<(), ErrorCode> {
        // Незнайома команда означає помилку в програмі.
        let request = r.try_into().map_err(|_| ErrorCode::NotSupported)?;
        if !crate::protocol::is_read(request, &KNOWN) {
            return Err(ErrorCode::NotSupported);
        }
        let (mut reply, length) = match self.answer(r) {
            Ok(data) => ([&[LONG], &r[1..4], &data].concat(), LONG_LEN),
            Err(code) => (vec![SHORT, r[1], 0x8F, r[2], r[3], code], SHORT_LEN),
        };
        reply.resize(length, 0);
        // Перед відповіддю приймач може сказати й щось своє.
        self.queue
            .push_back(vec![SHORT, 1, 0x41, 4, 0x61, 0xFF, 0xFF]);
        self.queue.push_back(reply);
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, ErrorCode> {
        Ok(self.queue.pop_front())
    }
}

#[cfg(test)]
impl Model {
    pub fn port(kind: Kind, name: &'static str) -> impl Port + 'static {
        struct One(Kind, &'static str);
        impl Port for One {
            fn receivers(&self) -> Result<Vec<Box<dyn Link>>, ErrorCode> {
                Ok(vec![Box::new(Model::new(self.0, self.1, Scenario::Ready))])
            }
        }
        One(kind, name)
    }
}
