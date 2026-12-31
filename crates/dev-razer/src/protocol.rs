//! Звіти Razer по 90 байтів. Формат: docs/PROTOCOLS.md; команди та розбір відповідей звірено з
//! `vendor/openrazer/driver/razermouse_driver.c` для `USB_DEVICE_ID_RAZER_DEATHADDER_V2_X_HYPERSPEED`.

use hub_core::{Dpi, ErrorCode};
use std::time::Duration;

pub const REPORT_LEN: usize = 90;
pub type Report = [u8; REPORT_LEN];

const TRANSACTION: u8 = 0x1F;
/// Комірка налаштувань: `NOSTORE` - діюче значення, `VARSTORE` - збережене в миші.
const NOSTORE: u8 = 0x00;
const VARSTORE: u8 = 0x01;
/// Пауза перед першим читанням відповіді.
pub const REPLY_DELAY: Duration = Duration::from_millis(150);
/// Біт 7 номера команди відрізняє читання від запису.
const READ_BIT: u8 = 0x80;

/// Усі команди, які програма вміє надсилати миші. Команд запису тут немає.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Firmware,
    Battery,
    Dpi,
    DpiStages,
    PollingRate,
}

impl Query {
    pub const ALL: [Query; 5] = [
        Query::Firmware,
        Query::Battery,
        Query::Dpi,
        Query::DpiStages,
        Query::PollingRate,
    ];

    /// Клас, команда, розмір даних, перший аргумент.
    fn parts(self) -> (u8, u8, u8, u8) {
        match self {
            Query::Firmware => (0x00, 0x81, 0x02, 0),
            Query::Battery => (0x07, 0x80, 0x02, 0),
            Query::Dpi => (0x04, 0x85, 0x07, NOSTORE),
            Query::DpiStages => (0x04, 0x86, 0x26, VARSTORE),
            Query::PollingRate => (0x00, 0x85, 0x01, 0),
        }
    }

    pub fn encode(self) -> Report {
        let (class, id, size, argument) = self.parts();
        let mut r = [0; REPORT_LEN];
        r[1] = TRANSACTION;
        r[5] = size;
        r[6] = class;
        r[7] = id;
        r[8] = argument;
        r[88] = checksum(&r);
        r
    }
}

pub fn checksum(report: &Report) -> u8 {
    report[2..88].iter().fold(0, |sum, b| sum ^ b)
}

/// Чи просить звіт лише прочитати. Дивиться на байти, а не на `Query`, тому перевіряє й сам `encode`.
pub fn is_read(report: &Report) -> bool {
    report[7] & READ_BIT != 0
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// Миша ще готує відповідь: прочитати згодом.
    Pending,
    /// Відповідь на іншу команду.
    Foreign,
    Done(Result<Arguments, ErrorCode>),
}

/// Дані відповіді, обрізані до заявленого розміру.
#[derive(Debug, PartialEq, Eq)]
pub struct Arguments(Vec<u8>);

pub fn decode(query: Query, r: &Report) -> Answer {
    let (class, id, ..) = query.parts();
    match r[0] {
        0x00 | 0x01 => return Answer::Pending,
        _ if (r[6], r[7]) != (class, id) => return Answer::Foreign,
        0x02 => {}
        0x04 => return Answer::Done(Err(ErrorCode::Asleep)),
        0x05 => return Answer::Done(Err(ErrorCode::NotSupported)),
        _ => return Answer::Done(Err(ErrorCode::Io)),
    }
    let size = r[5] as usize;
    if r[88] != checksum(r) || size > 80 {
        return Answer::Done(Err(ErrorCode::BadReply));
    }
    Answer::Done(Ok(Arguments(r[8..8 + size].to_vec())))
}

impl Arguments {
    fn byte(&self, at: usize) -> Result<u8, ErrorCode> {
        self.0.get(at).copied().ok_or(ErrorCode::BadReply)
    }

    fn word(&self, at: usize) -> Result<u16, ErrorCode> {
        Ok(u16::from_be_bytes([self.byte(at)?, self.byte(at + 1)?]))
    }

    fn dpi_at(&self, at: usize) -> Result<Dpi, ErrorCode> {
        let dpi = Dpi {
            x: self.word(at)?,
            y: self.word(at + 2)?,
        };
        if dpi.x == 0 || dpi.y == 0 {
            Err(ErrorCode::BadReply)
        } else {
            Ok(dpi)
        }
    }

    pub fn firmware(&self) -> Result<String, ErrorCode> {
        Ok(format!("{}.{}", self.byte(0)?, self.byte(1)?))
    }

    /// Миша віддає 0-255. Нуль - це "ще не знаю": з порожньою батарейкою вона б не відповіла.
    pub fn battery_percent(&self) -> Result<Option<u8>, ErrorCode> {
        let raw = u32::from(self.byte(1)?);
        Ok((raw > 0).then(|| ((raw * 100 + 127) / 255).max(1) as u8))
    }

    pub fn dpi(&self) -> Result<Dpi, ErrorCode> {
        self.dpi_at(1)
    }

    /// Рівні та місце активного серед них. Кожен рівень: номер, X, Y, два запасні байти.
    pub fn stages(&self) -> Result<(Vec<Dpi>, Option<usize>), ErrorCode> {
        let (active, count) = (self.byte(1)?, self.byte(2)? as usize);
        let starts = || (0..count).map(|i| 3 + i * 7);
        let stages = starts()
            .map(|at| self.dpi_at(at + 1))
            .collect::<Result<Vec<_>, _>>()?;
        let numbers = starts()
            .map(|at| self.byte(at))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((stages, numbers.iter().position(|n| *n == active)))
    }

    pub fn polling_hz(&self) -> Result<u16, ErrorCode> {
        match self.byte(0)? {
            1 => Ok(1000),
            2 => Ok(500),
            8 => Ok(125),
            _ => Err(ErrorCode::BadReply),
        }
    }
}

/// Відповідь миші на запит: для імітації та тестів.
pub(crate) fn reply(query: Query, status: u8, data: &[u8]) -> Report {
    let mut r = query.encode();
    r[0] = status;
    r[8] = 0;
    r[8..8 + data.len()].copy_from_slice(data);
    r[88] = checksum(&r);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(query: Query, data: &[u8]) -> Arguments {
        match decode(query, &reply(query, 2, data)) {
            Answer::Done(Ok(a)) => a,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn exact_bytes_of_every_query() {
        let expect = |q: Query, class, id, size, argument, sum| {
            let mut r = [0; REPORT_LEN];
            (r[1], r[5], r[6], r[7], r[8], r[88]) = (0x1F, size, class, id, argument, sum);
            assert_eq!(q.encode(), r, "{q:?}");
        };
        expect(Query::Firmware, 0x00, 0x81, 0x02, 0, 0x83);
        expect(Query::Battery, 0x07, 0x80, 0x02, 0, 0x85);
        expect(Query::Dpi, 0x04, 0x85, 0x07, 0, 0x86);
        expect(Query::DpiStages, 0x04, 0x86, 0x26, 1, 0xA5);
        expect(Query::PollingRate, 0x00, 0x85, 0x01, 0, 0x84);
    }

    #[test]
    fn every_query_only_reads() {
        assert!(Query::ALL.iter().all(|q| is_read(&q.encode())));
        let mut write = Query::Dpi.encode();
        write[7] = 0x05;
        assert!(!is_read(&write));
    }

    #[test]
    fn values() {
        assert_eq!(done(Query::Firmware, &[1, 4]).firmware().unwrap(), "1.4");
        let battery = |raw| done(Query::Battery, &[0, raw]).battery_percent().unwrap();
        assert_eq!(
            [0, 1, 128, 163, 255].map(battery),
            [None, Some(1), Some(50), Some(64), Some(100)]
        );
        let dpi = done(Query::Dpi, &[0, 0x06, 0x40, 0x06, 0x40])
            .dpi()
            .unwrap();
        assert_eq!(dpi, Dpi { x: 1600, y: 1600 });
        let hz = |raw| done(Query::PollingRate, &[raw]).polling_hz();
        assert_eq!(
            (hz(1), hz(2), hz(8), hz(3)),
            (Ok(1000), Ok(500), Ok(125), Err(ErrorCode::BadReply))
        );
    }

    /// Приклад із коментаря в `razer_attr_read_dpi_stages`.
    #[test]
    fn stages_from_the_openrazer_example() {
        let data = [
            1, 2, 2, 1, 0x03, 0x20, 0x03, 0x20, 0, 0, 2, 0x07, 0x08, 0x07, 0x08, 0, 0,
        ];
        let (stages, active) = done(Query::DpiStages, &data).stages().unwrap();
        assert_eq!(stages, [Dpi { x: 800, y: 800 }, Dpi { x: 1800, y: 1800 }]);
        assert_eq!(active, Some(1));
    }

    #[test]
    fn a_stage_count_past_the_data_is_a_bad_reply() {
        assert_eq!(
            done(Query::DpiStages, &[1, 1, 9]).stages(),
            Err(ErrorCode::BadReply)
        );
    }

    #[test]
    fn statuses() {
        let status = |s| decode(Query::Battery, &reply(Query::Battery, s, &[0, 9]));
        assert_eq!(status(0), Answer::Pending);
        assert_eq!(status(1), Answer::Pending);
        assert_eq!(status(3), Answer::Done(Err(ErrorCode::Io)));
        assert_eq!(status(4), Answer::Done(Err(ErrorCode::Asleep)));
        assert_eq!(status(5), Answer::Done(Err(ErrorCode::NotSupported)));
        assert_eq!(
            decode(Query::Battery, &reply(Query::Dpi, 2, &[])),
            Answer::Foreign
        );
        let mut broken = reply(Query::Battery, 2, &[0, 9]);
        broken[88] ^= 1;
        assert_eq!(
            decode(Query::Battery, &broken),
            Answer::Done(Err(ErrorCode::BadReply))
        );
    }
}
