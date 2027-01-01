//! Команди Huntsman Mini (`1532:0257`, японська `1532:0269`). Звіт той самий, що й у миші. Джерела:
//! `vendor/openrazer/driver/razerkbd_driver.c` (вибір команд для моделі) і `razerchromacommon.c`
//! (байти), звірено з `vendor/openrazer-win`. На справжній клавіатурі жодної ще не перевірено.

use crate::protocol::{Report, report_as};
use hub_core::{ChromaEffect, ChromaMode, ErrorCode};
use serde::Deserialize;
use std::sync::OnceLock;
use std::time::Duration;

/// openrazer чекає 600 мкс, точнішої за мілісекунду паузи Windows не обіцяє.
pub const REPLY_DELAY: Duration = Duration::from_millis(1);

/// Номер транзакції підсвітки та решти команд.
const LIGHT: u8 = 0x3F;
const PLAIN: u8 = 0xFF;

const NOSTORE: u8 = 0x00;
const VARSTORE: u8 = 0x01;
const BACKLIGHT: u8 = 0x05;
const GAME_LED: u8 = 0x08;
/// Ефект "показати кольори клавіш".
const FRAME: u8 = 0x08;
/// Швидкість хвилі, яку завжди надсилає openrazer.
const WAVE_SPEED: u8 = 0x28;

pub const ROWS: usize = 5;
pub const COLUMNS: usize = 15;

const FIRMWARE: (u8, u8, u8) = (0x00, 0x81, 0x02);
const GET_BRIGHTNESS: (u8, u8, u8) = (0x0F, 0x84, 0x03);
const SET_BRIGHTNESS: (u8, u8, u8) = (0x0F, 0x04, 0x03);
const GET_LED: (u8, u8, u8) = (0x03, 0x80, 0x03);
const SET_LED: (u8, u8, u8) = (0x03, 0x00, 0x03);
const ROW: (u8, u8, u8) = (0x0F, 0x03, 0x47);

/// Усі команди читання.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Firmware,
    Brightness,
    GameMode,
}

impl Query {
    pub const ALL: [Query; 3] = [Query::Firmware, Query::Brightness, Query::GameMode];

    pub fn encode(self) -> Report {
        match self {
            Query::Firmware => report_as(PLAIN, FIRMWARE, &[]),
            Query::Brightness => report_as(LIGHT, GET_BRIGHTNESS, &[VARSTORE, BACKLIGHT]),
            Query::GameMode => report_as(PLAIN, GET_LED, &[VARSTORE, GAME_LED]),
        }
    }
}

pub type Row = [[u8; 3]; COLUMNS];

/// Усі команди запису.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Brightness(u8),
    GameMode(bool),
    /// Зберігається в пам'яті клавіатури.
    Effect(ChromaEffect),
    /// Кольори одного ряду. Видно їх після `Show`.
    Row(u8, Row),
    /// Показати надіслані кольори. У пам'ять клавіатури вони не йдуть.
    Show,
}

impl Write {
    pub fn encode(&self) -> Result<Report, ErrorCode> {
        Ok(match self {
            Write::Brightness(level) => {
                report_as(LIGHT, SET_BRIGHTNESS, &[VARSTORE, BACKLIGHT, *level])
            }
            Write::GameMode(on) => report_as(PLAIN, SET_LED, &[VARSTORE, GAME_LED, u8::from(*on)]),
            Write::Effect(effect) if effect.is_good() => encode_effect(effect),
            Write::Row(row, colors) if usize::from(*row) < ROWS => {
                let mut a = vec![0, 0, *row, 0, COLUMNS as u8 - 1];
                a.extend(colors.as_flattened());
                report_as(LIGHT, ROW, &a)
            }
            Write::Show => report_as(LIGHT, (0x0F, 0x02, 0x0C), &[NOSTORE, 0, FRAME]),
            _ => return Err(ErrorCode::Invalid),
        })
    }
}

fn encode_effect(e: &ChromaEffect) -> Report {
    let count = e.colors.len() as u8;
    // Номер ефекту, три його параметри, далі кольори.
    let (effect, parameters) = match e.mode {
        ChromaMode::Off => (0, [0; 3]),
        ChromaMode::Static => (1, [0, 0, 1]),
        ChromaMode::Breathing => (2, [count, 0, count]),
        ChromaMode::Spectrum => (3, [0; 3]),
        ChromaMode::Wave => (4, [e.direction, WAVE_SPEED, 0]),
        ChromaMode::Reactive => (5, [0, e.speed, 1]),
        ChromaMode::Starlight => (7, [0, e.speed, count]),
    };
    let a = [
        &[VARSTORE, BACKLIGHT, effect][..],
        &parameters,
        e.colors.as_flattened(),
    ]
    .concat();
    report_as(LIGHT, (0x0F, 0x02, a.len() as u8), &a)
}

pub fn is_known_read(report: &Report) -> bool {
    Query::ALL.iter().any(|q| q.encode() == *report)
}

/// Чи є звіт одним із дозволених записів. Дивиться на байти, а не на `Write`.
pub fn is_known_write(r: &Report) -> bool {
    let a = &r[8..88];
    match (r[1], (r[6], r[7], r[5])) {
        (LIGHT, SET_BRIGHTNESS) => a[..2] == [VARSTORE, BACKLIGHT],
        (PLAIN, SET_LED) => a[..2] == [VARSTORE, GAME_LED] && a[2] <= 1,
        (LIGHT, ROW) => {
            a[..2] == [0, 0] && usize::from(a[2]) < ROWS && a[3..5] == [0, COLUMNS as u8 - 1]
        }
        (LIGHT, (0x0F, 0x02, 0x0C)) if a[0] == NOSTORE => a[..3] == [NOSTORE, 0, FRAME],
        (LIGHT, (0x0F, 0x02, 0x06 | 0x09 | 0x0C)) => {
            a[..2] == [VARSTORE, BACKLIGHT] && matches!(a[2], 0..=5 | 7)
        }
        _ => false,
    }
}

/// Місце клавіші в матриці за HID usage. `None` - такої клавіші на рисунку немає.
pub fn place(key: u8) -> Option<(usize, usize)> {
    #[derive(Deserialize)]
    struct Key {
        code: u8,
        at: (usize, usize),
    }
    #[derive(Deserialize)]
    struct File {
        keys: Vec<Key>,
    }
    static KEYS: OnceLock<Vec<Key>> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        let file = include_str!("../../../layouts/razer-huntsman-mini.json");
        serde_json::from_str::<File>(file).expect("layout").keys
    });
    keys.iter().find(|k| k.code == key).map(|k| k.at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::REPORT_LEN;
    use std::collections::BTreeSet;

    /// Звіт, складений у тесті вручну.
    fn bytes(transaction: u8, size: u8, class: u8, id: u8, arguments: &[u8]) -> Report {
        let mut r = [0; REPORT_LEN];
        (r[1], r[5], r[6], r[7]) = (transaction, size, class, id);
        r[8..8 + arguments.len()].copy_from_slice(arguments);
        r[88] = r[2..88].iter().fold(0, |x, b| x ^ b);
        r
    }

    #[test]
    fn exact_bytes_of_every_read() {
        for (query, expected, sum) in [
            (Query::Firmware, bytes(0xFF, 2, 0x00, 0x81, &[]), 0x83),
            (Query::Brightness, bytes(0x3F, 3, 0x0F, 0x84, &[1, 5]), 0x8C),
            (Query::GameMode, bytes(0xFF, 3, 0x03, 0x80, &[1, 8]), 0x89),
        ] {
            let r = query.encode();
            assert_eq!((r, r[88]), (expected, sum), "{query:?}");
            assert!(is_known_read(&r) && !is_known_write(&r));
        }
    }

    fn effect(mode: ChromaMode, colors: &[[u8; 3]], speed: u8, direction: u8) -> Write {
        Write::Effect(ChromaEffect {
            mode,
            colors: colors.to_vec(),
            speed,
            direction,
        })
    }

    #[test]
    fn exact_bytes_of_every_write() {
        use ChromaMode::*;
        const A: [u8; 3] = [0x11, 0x22, 0x33];
        const B: [u8; 3] = [0x44, 0x55, 0x66];
        let light = |size, a: &[u8]| bytes(0x3F, size, 0x0F, 0x02, a);
        let mut row = [[0; 3]; COLUMNS];
        (row[1], row[14]) = (A, B);
        let mut drawn = vec![0, 0, 4, 0, 14, 0, 0, 0, 0x11, 0x22, 0x33];
        drawn.resize(5 + 42, 0);
        drawn.extend(B);
        for (write, expected) in [
            (
                Write::Brightness(0xB2),
                bytes(0x3F, 3, 0x0F, 0x04, &[1, 5, 0xB2]),
            ),
            (Write::GameMode(true), bytes(0xFF, 3, 3, 0, &[1, 8, 1])),
            (Write::GameMode(false), bytes(0xFF, 3, 3, 0, &[1, 8, 0])),
            (effect(Off, &[], 0, 0), light(6, &[1, 5, 0])),
            (
                effect(Static, &[A], 0, 0),
                light(9, &[1, 5, 1, 0, 0, 1, 0x11, 0x22, 0x33]),
            ),
            (effect(Breathing, &[], 0, 0), light(6, &[1, 5, 2])),
            (
                effect(Breathing, &[A], 0, 0),
                light(9, &[1, 5, 2, 1, 0, 1, 0x11, 0x22, 0x33]),
            ),
            (
                effect(Breathing, &[A, B], 0, 0),
                light(12, &[1, 5, 2, 2, 0, 2, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66]),
            ),
            (effect(Spectrum, &[], 0, 0), light(6, &[1, 5, 3])),
            (effect(Wave, &[], 0, 1), light(6, &[1, 5, 4, 1, 0x28])),
            (
                effect(Reactive, &[A], 4, 0),
                light(9, &[1, 5, 5, 0, 4, 1, 0x11, 0x22, 0x33]),
            ),
            (effect(Starlight, &[], 3, 0), light(6, &[1, 5, 7, 0, 3, 0])),
            (
                effect(Starlight, &[A, B], 1, 0),
                light(12, &[1, 5, 7, 0, 1, 2, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66]),
            ),
            (Write::Row(4, row), bytes(0x3F, 0x47, 0x0F, 0x03, &drawn)),
            (Write::Show, light(12, &[0, 0, 8])),
        ] {
            let r = write.encode().unwrap();
            assert_eq!(r, expected, "{write:?}");
            assert!(is_known_write(&r) && !is_known_read(&r), "{write:?}");
        }
    }

    #[test]
    fn nothing_else_passes_the_guard() {
        assert!(Write::Row(5, [[0; 3]; COLUMNS]).encode().is_err());
        assert!(effect(ChromaMode::Static, &[], 0, 0).encode().is_err());
        for (transaction, size, class, id, a) in [
            // Режим пристрою, серійний номер, інша лампочка, колесо ефекту, якого модель не має.
            (0xFF, 2, 0x00, 0x04, &[3, 0][..]),
            (0xFF, 0x16, 0x00, 0x82, &[]),
            (0xFF, 3, 0x03, 0x00, &[1, 7, 1]),
            (0x3F, 6, 0x0F, 0x02, &[1, 5, 6]),
            (0x3F, 6, 0x0F, 0x02, &[1, 4, 0]),
            (0x3F, 12, 0x0F, 0x02, &[0, 5, 1]),
            (0x1F, 3, 0x0F, 0x04, &[1, 5, 9]),
        ] {
            let r = bytes(transaction, size, class, id, a);
            assert!(!is_known_write(&r) && !is_known_read(&r), "{a:?}");
        }
    }

    #[test]
    fn every_key_has_its_own_place() {
        let all: Vec<_> = (0..=255).filter_map(place).collect();
        let places: BTreeSet<_> = all.iter().collect();
        assert_eq!((all.len(), places.len()), (61, 61));
        assert!(
            all.iter()
                .all(|(r, c)| *r < ROWS && (1..COLUMNS).contains(c))
        );
        // Esc, пробіл і правий Ctrl.
        assert_eq!(
            [41, 44, 228].map(place),
            [Some((0, 1)), Some((4, 7)), Some((4, 14))]
        );
    }
}
