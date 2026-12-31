//! Журнал обміну з пристроями: останні повідомлення в пам'яті, нікуди не надсилається.

use crate::{DeviceId, unix_now};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Команда просить дані.
    Read,
    /// Команда змінює щось у пристрої.
    Write,
    /// Відповідь або подія від пристрою.
    Reply,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub at: u64,
    pub device: DeviceId,
    pub access: Access,
    pub bytes: Vec<u8>,
}

impl Entry {
    /// Байти шістнадцятковими числами. Довгий ряд нулів скорочено: `00*80`.
    pub fn hex(&self) -> String {
        let runs = self.bytes.chunk_by(|a, b| a == b && *a == 0);
        let words = runs.map(|run| match run {
            [0, ..] if run.len() > 4 => format!("00*{}", run.len()),
            _ => run
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" "),
        });
        words.collect::<Vec<_>>().join(" ")
    }
}

#[derive(Default)]
struct Log {
    entries: VecDeque<Entry>,
    writes: usize,
    reads: usize,
}

#[derive(Clone, Default)]
pub struct Journal(Arc<Mutex<Log>>);

impl Journal {
    fn log(&self) -> MutexGuard<'_, Log> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn add(&self, device: DeviceId, access: Access, bytes: &[u8]) {
        let mut log = self.log();
        match access {
            Access::Read => log.reads += 1,
            Access::Write => log.writes += 1,
            Access::Reply => {}
        }
        if log.entries.len() == LIMIT {
            log.entries.pop_front();
        }
        log.entries.push_back(Entry {
            at: unix_now(),
            device,
            access,
            bytes: bytes.to_vec(),
        });
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.log().entries.iter().cloned().collect()
    }

    /// Скільки надіслано команд читання й запису за весь час, навіть якщо записи вже витіснено.
    pub fn counts(&self) -> (usize, usize) {
        let log = self.log();
        (log.reads, log.writes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_entries_but_counts_all() {
        let j = Journal::default();
        for i in 0..LIMIT + 10 {
            j.add(DeviceId::DEATHADDER, Access::Read, &[i as u8, 0, 0]);
        }
        j.add(DeviceId::DEATHADDER, Access::Write, &[1]);
        assert_eq!(j.entries().len(), LIMIT);
        assert_eq!(j.counts(), (LIMIT + 10, 1));
    }

    #[test]
    fn hex_shortens_long_runs_of_zeros() {
        let bytes = [vec![0, 0x1F, 0], vec![0; 9], vec![7]].concat();
        let e = Entry {
            at: 0,
            device: DeviceId::DEATHADDER,
            access: Access::Read,
            bytes,
        };
        assert_eq!(e.hex(), "00 1F 00*10 07");
    }
}
