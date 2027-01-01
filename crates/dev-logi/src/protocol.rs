//! HID++ 1.0 і 2.0. Формат і номери - із Solaar (`vendor/solaar`), код свій. Лише читання.
//!
//! Серійний номер є у двох відповідях: у регістрі приймача `B5/3n` і в загальному описі прошивки
//! (`0003`, функція 0). Обидва програма не просить.

use hub_core::ErrorCode;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU8, Ordering};

pub const SHORT: u8 = 0x10;
pub const LONG: u8 = 0x11;
pub const SHORT_LEN: usize = 7;
pub const LONG_LEN: usize = 20;
/// Сам приймач серед номерів пристроїв.
const RECEIVER: u8 = 0xFF;
/// Позначка наших запитів: за нею відрізняємо свою відповідь від чужої. Solaar має інші.
static MINE: AtomicU8 = AtomicU8::new(0x09);
/// Будь-яке число, яке пристрій має повторити.
const MARK: u8 = 0x5A;

const READ_LONG: u8 = 0x83;
const READ_SHORT: u8 = 0x81;
const PAIRING: u8 = 0xB5;
const OLD_ERROR: u8 = 0x8F;
const NEW_ERROR: u8 = 0xFF;
pub const SLOTS: RangeInclusive<u8> = 1..=6;

pub const NAME: u16 = 0x0005;
pub const FIRMWARE: u16 = 0x0003;
pub const BATTERY: u16 = 0x1000;
pub const UNIFIED: u16 = 0x1004;

/// Усі запити, які програма вміє надсилати. Перше число - місце клавіатури в приймачі, `index` -
/// номер можливості, який назвав сам пристрій.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Вид і ID пристрою на цьому місці. Відповідає приймач, навіть коли пристрій спить.
    Paired(u8),
    PairedName(u8),
    /// Яку версію протоколу має пристрій.
    Version(u8),
    /// Під яким номером у пристрої ця можливість.
    Feature(u8, u16),
    NameLength(u8, u8),
    NamePart(u8, u8, u8),
    FirmwarePart(u8, u8, u8),
    Battery(u8, u8),
    Unified(u8, u8),
    /// Далі старий протокол 1.0.
    OldFirmware(u8, u8),
    OldCharge(u8),
    OldLevel(u8),
}

pub type Request = [u8; SHORT_LEN];

fn mine() -> u8 {
    MINE.load(Ordering::Relaxed)
}

/// Інша позначка для `hub-cli`: він може читати водночас із програмою.
pub(crate) fn set_second() {
    MINE.store(0x0E, Ordering::Relaxed);
}

impl Ask {
    pub fn encode(self) -> Request {
        let call = |device, index, function: u8, a: [u8; 3]| {
            [
                SHORT,
                device,
                index,
                function << 4 | mine(),
                a[0],
                a[1],
                a[2],
            ]
        };
        let old = |device, kind, register, a| [SHORT, device, kind, register, a, 0, 0];
        match self {
            Ask::Paired(n) => old(RECEIVER, READ_LONG, PAIRING, 0x20 + n - 1),
            Ask::PairedName(n) => old(RECEIVER, READ_LONG, PAIRING, 0x40 + n - 1),
            Ask::Version(n) => call(n, 0, 1, [0, 0, MARK]),
            Ask::Feature(n, id) => {
                let [high, low] = id.to_be_bytes();
                call(n, 0, 0, [high, low, 0])
            }
            Ask::NameLength(n, index) => call(n, index, 0, [0; 3]),
            Ask::NamePart(n, index, from) => call(n, index, 1, [from, 0, 0]),
            Ask::FirmwarePart(n, index, part) => call(n, index, 1, [part, 0, 0]),
            Ask::Battery(n, index) => call(n, index, 0, [0; 3]),
            Ask::Unified(n, index) => call(n, index, 1, [0; 3]),
            Ask::OldFirmware(n, part) => old(n, READ_SHORT, 0xF1, part),
            Ask::OldCharge(n) => old(n, READ_SHORT, 0x0D, 0),
            Ask::OldLevel(n) => old(n, READ_SHORT, 0x07, 0),
        }
    }
}

/// Номер, під яким пристрій на цьому місці назвав можливість: місце, номер, можливість.
pub type Known = (u8, u8, u16);

/// Чи просить звіт лише прочитати. Дивиться на байти, а не на `Ask`. До можливості пропускає, лише
/// коли пристрій уже сказав, яка це: за самим номером функцій не розрізнити.
pub fn is_read(r: &Request, known: &[Known]) -> bool {
    let [report, device, kind, register, a, b, c] = *r;
    let slot = SLOTS.contains(&device);
    report == SHORT
        && match kind {
            READ_LONG => {
                let known = (0x20..=0x25).contains(&a) || (0x40..=0x45).contains(&a);
                device == RECEIVER && register == PAIRING && known && (b, c) == (0, 0)
            }
            READ_SHORT => slot && matches!((register, a), (0xF1, 1 | 2) | (0x0D | 0x07, 0)),
            _ if !slot || register & 0x0F != mine() => false,
            0 => match register >> 4 {
                0 => [NAME, FIRMWARE, BATTERY, UNIFIED].contains(&u16::from_be_bytes([a, b])),
                1 => (a, b) == (0, 0),
                _ => false,
            },
            1..=0x7F => known.iter().any(|(at, index, id)| {
                (*at, *index) == (device, kind)
                    && match (*id, register >> 4) {
                        (NAME, 0 | 1) | (BATTERY, 0) | (UNIFIED, 1) => true,
                        // Функція 0 прошивки віддає й номер самої клавіатури.
                        (FIRMWARE, 1) => true,
                        _ => false,
                    }
            }),
            _ => false,
        }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// Не на наш запит.
    Foreign,
    Done(Result<Vec<u8>, ErrorCode>),
}

pub fn decode(ask: &Request, r: &[u8]) -> Answer {
    let good = matches!(
        (r.first(), r.len()),
        (Some(&SHORT), SHORT_LEN) | (Some(&LONG), LONG_LEN)
    );
    // Деякі пристрої повертають свій номер навиворіт.
    if !good || ![ask[1], ask[1] ^ 0xFF].contains(&r[1]) {
        return Answer::Foreign;
    }
    if [OLD_ERROR, NEW_ERROR].contains(&r[2]) && r[3..5] == ask[2..4] {
        let old = r[2] == OLD_ERROR;
        return Answer::Done(Err(match (old, r[5]) {
            (true, 0x04 | 0x09) => ErrorCode::Asleep,
            (true, 0x08) => ErrorCode::NotFound,
            (true, 0x07) | (false, 0x08) => ErrorCode::Conflict,
            _ => ErrorCode::NotSupported,
        }));
    }
    // Приймач відповідає на той самий регістр і про інше місце.
    if r[2..4] != ask[2..4] || (ask[2] == READ_LONG && r[4] != ask[4]) {
        return Answer::Foreign;
    }
    Answer::Done(Ok(r[4..].to_vec()))
}

/// Пристрій на місці приймача.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub id: u16,
    pub keyboard: bool,
}

pub fn pair(a: &[u8]) -> Result<Pair, ErrorCode> {
    match a {
        [_, _, _, high, low, _, _, kind, ..] => Ok(Pair {
            id: u16::from_be_bytes([*high, *low]),
            keyboard: kind & 0x0F == 1,
        }),
        _ => Err(ErrorCode::BadReply),
    }
}

pub fn paired_name(a: &[u8]) -> Result<String, ErrorCode> {
    let length = usize::from(*a.get(1).ok_or(ErrorCode::BadReply)?);
    text(a.get(2..2 + length).ok_or(ErrorCode::BadReply)?)
}

/// Назва друкованими літерами ASCII: усе інше означає, що розібрали не те.
pub fn text(a: &[u8]) -> Result<String, ErrorCode> {
    let end = a.iter().position(|b| *b == 0).unwrap_or(a.len());
    let text = &a[..end];
    if text.is_empty() || !text.iter().all(|b| (0x20..0x7F).contains(b)) {
        return Err(ErrorCode::BadReply);
    }
    Ok(text.iter().map(|b| char::from(*b)).collect())
}

/// Чи новий це протокол. Відповідь має повторити нашу позначку.
pub fn is_modern(a: &[u8]) -> Result<bool, ErrorCode> {
    match a {
        [major, _, MARK, ..] => Ok(*major >= 2),
        _ => Err(ErrorCode::BadReply),
    }
}

/// Основна прошивка. `None` - це інша її частина, наприклад завантажувач.
pub fn firmware(a: &[u8]) -> Result<Option<String>, ErrorCode> {
    let [kind, _, _, _, major, minor, high, low, ..] = *a else {
        return Err(ErrorCode::BadReply);
    };
    if kind & 0x0F != 0 {
        return Ok(None);
    }
    old_firmware(&[0, major, minor], &[0, high, low]).map(Some)
}

/// Версія та збірка з двох регістрів старого протоколу. Числа показуємо шістнадцятковими, як Solaar.
pub fn old_firmware(version: &[u8], build: &[u8]) -> Result<String, ErrorCode> {
    match (version, build) {
        ([_, major, minor, ..], [_, high, low, ..]) => {
            let build = u16::from_be_bytes([*high, *low]);
            let tail = (build > 0).then(|| format!(".B{build:04X}"));
            Ok(format!(
                "{major:02X}.{minor:02X}{}",
                tail.unwrap_or_default()
            ))
        }
        _ => Err(ErrorCode::BadReply),
    }
}

/// Відсотки й чи заряджається. `None` - пристрій сам не знає.
pub type Charge = Option<(u8, bool)>;

const CHARGING: [u8; 3] = [1, 2, 4];

fn charge(percent: u8, charging: bool) -> Result<Charge, ErrorCode> {
    match percent {
        0 => Ok(None),
        1..=100 => Ok(Some((percent, charging))),
        _ => Err(ErrorCode::BadReply),
    }
}

pub fn battery(a: &[u8]) -> Result<Charge, ErrorCode> {
    match a {
        [percent, _, status, ..] => charge(*percent, CHARGING.contains(status)),
        _ => Err(ErrorCode::BadReply),
    }
}

/// Відсотків може не бути: тоді лишається один із чотирьох рівнів, тобто приблизне число.
pub fn unified(a: &[u8]) -> Result<Charge, ErrorCode> {
    match a {
        [percent, level, status, ..] => {
            let rough = match level {
                8 => 90,
                4 => 50,
                2 => 20,
                1 => 5,
                _ => 0,
            };
            let percent = if *percent > 0 { *percent } else { rough };
            charge(percent, CHARGING.contains(status))
        }
        _ => Err(ErrorCode::BadReply),
    }
}

pub fn old_charge(a: &[u8]) -> Result<Charge, ErrorCode> {
    match a {
        [percent, _, status, ..] => charge(*percent, status & 0xF0 == 0x50),
        _ => Err(ErrorCode::BadReply),
    }
}

/// Старі клавіатури називають лише рівень.
pub fn old_level(a: &[u8]) -> Result<Charge, ErrorCode> {
    match a.first().ok_or(ErrorCode::BadReply)? {
        7 => Ok(Some((90, false))),
        5 => Ok(Some((50, false))),
        3 => Ok(Some((20, false))),
        1 => Ok(Some((5, false))),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(Ask, Request); 12] = [
        (Ask::Paired(1), [0x10, 0xFF, 0x83, 0xB5, 0x20, 0, 0]),
        (Ask::PairedName(6), [0x10, 0xFF, 0x83, 0xB5, 0x45, 0, 0]),
        (Ask::Version(2), [0x10, 2, 0, 0x19, 0, 0, 0x5A]),
        (Ask::Feature(1, 0x1004), [0x10, 1, 0, 0x09, 0x10, 0x04, 0]),
        (Ask::NameLength(1, 3), [0x10, 1, 3, 0x09, 0, 0, 0]),
        (Ask::NamePart(1, 3, 16), [0x10, 1, 3, 0x19, 16, 0, 0]),
        (Ask::FirmwarePart(1, 2, 1), [0x10, 1, 2, 0x19, 1, 0, 0]),
        (Ask::Battery(1, 5), [0x10, 1, 5, 0x09, 0, 0, 0]),
        (Ask::Unified(1, 6), [0x10, 1, 6, 0x19, 0, 0, 0]),
        (Ask::OldFirmware(1, 2), [0x10, 1, 0x81, 0xF1, 2, 0, 0]),
        (Ask::OldCharge(1), [0x10, 1, 0x81, 0x0D, 0, 0, 0]),
        (Ask::OldLevel(1), [0x10, 1, 0x81, 0x07, 0, 0, 0]),
    ];

    const KNOWN: [Known; 4] = [
        (1, 3, NAME),
        (1, 2, FIRMWARE),
        (1, 5, BATTERY),
        (1, 6, UNIFIED),
    ];

    #[test]
    fn exact_bytes_of_every_request() {
        for (ask, expected) in ALL {
            assert_eq!(ask.encode(), expected, "{ask:?}");
            assert!(is_read(&expected, &KNOWN), "{ask:?}");
        }
    }

    #[test]
    fn writes_pairing_and_serials_never_pass() {
        for bad in [
            // Запис регістрів, зокрема з'єднання, від'єднання та ввімкнення сповіщень.
            [0x10, 0xFF, 0x80, 0xB2, 1, 0, 0],
            [0x10, 0xFF, 0x80, 0x02, 2, 0, 0],
            [0x10, 0xFF, 0x80, 0x00, 0, 9, 0],
            [0x10, 0xFF, 0x82, 0xB5, 0x20, 0, 0],
            [0x10, 1, 0x80, 0x07, 0, 0, 0],
            // Серійний номер.
            [0x10, 0xFF, 0x83, 0xB5, 0x30, 0, 0],
            [0x10, 0xFF, 0x81, 0xF1, 1, 0, 0],
            // Той самий номер у загальному описі прошивки.
            [0x10, 1, 2, 0x09, 0, 0, 0],
            // Можливість, якої не просили або якої пристрій не називав.
            [0x10, 1, 0, 0x09, 0x18, 0x14, 0],
            [0x10, 1, 7, 0x19, 0, 0, 0],
            [0x10, 2, 3, 0x09, 0, 0, 0],
            [0x10, 1, 5, 0x19, 0, 0, 0],
            // Інші функції, довгий звіт, чуже місце.
            [0x10, 1, 5, 0x29, 0, 0, 0],
            [0x11, 1, 5, 0x09, 0, 0, 0],
            [0x10, 7, 5, 0x09, 0, 0, 0],
            [0x10, 1, 5, 0x0B, 0, 0, 0],
        ] {
            assert!(!is_read(&bad, &KNOWN), "{bad:02X?}");
        }
    }

    fn long(head: &[u8]) -> Vec<u8> {
        let mut r = head.to_vec();
        r.resize(LONG_LEN, 0);
        r
    }

    #[test]
    fn only_the_matching_reply_is_taken() {
        let ask = Ask::Paired(2).encode();
        let other = long(&[0x11, 0xFF, 0x83, 0xB5, 0x20, 0]);
        assert_eq!(decode(&ask, &other), Answer::Foreign);
        let version = Ask::Version(1).encode();
        for foreign in [
            vec![],
            vec![0x10, 1, 0],
            vec![0x10, 2, 0, 0x19, 4, 5, 0x5A],
            vec![0x10, 1, 0, 0x1B, 4, 5, 0x5A],
            vec![0x10, 1, 0x41, 0x04, 0x61, 0, 0],
        ] {
            assert_eq!(decode(&version, &foreign), Answer::Foreign);
        }
        let Answer::Done(Ok(a)) = decode(&version, &[0x10, 0xFE, 0, 0x19, 4, 5, 0x5A]) else {
            panic!()
        };
        assert_eq!(is_modern(&a), Ok(true));
        for (error, code) in [
            (9, ErrorCode::Asleep),
            (8, ErrorCode::NotFound),
            (1, ErrorCode::NotSupported),
        ] {
            let r = [0x10, 1, 0x8F, 0, 0x19, error, 0];
            assert_eq!(decode(&version, &r), Answer::Done(Err(code)));
        }
        let r = long(&[0x11, 1, 0xFF, 0, 0x19, 2]);
        assert_eq!(
            decode(&version, &r),
            Answer::Done(Err(ErrorCode::NotSupported))
        );
    }

    #[test]
    fn replies_are_read_as_solaar_reads_them() {
        let paired = [0x20, 0, 8, 0x12, 0x34, 0, 0, 0x51, 0];
        let expected = Pair {
            id: 0x1234,
            keyboard: true,
        };
        assert_eq!(pair(&paired), Ok(expected));
        assert_eq!(paired_name(b"\x40\x04K235\0").as_deref(), Ok("K235"));
        assert!(paired_name(b"\x40\x09K235").is_err());
        assert!(text(&[1, 2]).is_err());
        let main = [0x00, b'R', b'B', b'K', 0x67, 0x01, 0x00, 0x12, 1, 2];
        assert_eq!(firmware(&main), Ok(Some("67.01.B0012".into())));
        assert_eq!(firmware(&[1, 0, 0, 0, 1, 2, 0, 0, 0]), Ok(None));
        assert_eq!(
            old_firmware(&[1, 0x24, 0x01], &[2, 0, 0]).as_deref(),
            Ok("24.01")
        );
        assert_eq!(battery(&[70, 50, 0]), Ok(Some((70, false))));
        assert_eq!(battery(&[0, 0, 0]), Ok(None));
        assert_eq!(unified(&[0, 4, 0]), Ok(Some((50, false))));
        assert_eq!(unified(&[81, 8, 1]), Ok(Some((81, true))));
        assert_eq!(old_charge(&[40, 0, 0x50]), Ok(Some((40, true))));
        assert_eq!(old_level(&[3]), Ok(Some((20, false))));
        assert_eq!(battery(&[101, 0, 0]), Err(ErrorCode::BadReply));
    }
}
