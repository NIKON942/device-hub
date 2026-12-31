//! Звіти Razer по 90 байтів. Формат: docs/PROTOCOLS.md; команди та розбір відповідей звірено з
//! `vendor/openrazer/driver/razermouse_driver.c` для `USB_DEVICE_ID_RAZER_DEATHADDER_V2_X_HYPERSPEED`.

use hub_core::change::{DPI_RANGE, IDLE_RANGE, MAX_STAGES, THRESHOLD_RANGE};
use hub_core::{ButtonAction, ButtonState, Click, Dpi, ErrorCode, MouseButton};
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
/// Профіль у пам'яті миші: призначення працює й без програми.
const PROFILE: u8 = 1;
const BUTTON_SIZE: u8 = 0x0A;

/// Усі команди читання, які програма вміє надсилати миші.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Firmware,
    Battery,
    Dpi,
    DpiStages,
    PollingRate,
    Serial,
    Idle,
    LowThreshold,
    /// Перевірено авторами freenapse та open-rzr на інших мишах, на цій моделі ще ні.
    Button(MouseButton),
}

impl Query {
    pub const PLAIN: [Query; 8] = [
        Query::Firmware,
        Query::Battery,
        Query::Dpi,
        Query::DpiStages,
        Query::PollingRate,
        Query::Serial,
        Query::Idle,
        Query::LowThreshold,
    ];

    pub fn all() -> impl Iterator<Item = Query> {
        Query::PLAIN
            .into_iter()
            .chain(MouseButton::ALL.map(Query::Button))
    }

    /// Клас, команда, розмір даних, перший аргумент.
    fn parts(self) -> (u8, u8, u8, u8) {
        match self {
            Query::Firmware => (0x00, 0x81, 0x02, 0),
            Query::Battery => (0x07, 0x80, 0x02, 0),
            Query::Dpi => (0x04, 0x85, 0x07, NOSTORE),
            Query::DpiStages => (0x04, 0x86, 0x26, VARSTORE),
            Query::PollingRate => (0x00, 0x85, 0x01, 0),
            Query::Serial => (0x00, 0x82, 0x16, 0),
            Query::Idle => (0x07, 0x83, 0x02, 0),
            Query::LowThreshold => (0x07, 0x81, 0x01, 0),
            Query::Button(_) => (0x02, 0x8C, BUTTON_SIZE, PROFILE),
        }
    }

    pub fn encode(self) -> Report {
        let (class, id, size, argument) = self.parts();
        let mut arguments = [argument, 0];
        if let Query::Button(button) = self {
            arguments[1] = button_code(button);
        }
        report(class, id, size, &arguments)
    }
}

/// Для цієї моделі openrazer надсилає поріг заряду з іншим номером, ніж решту команд.
fn transaction(class: u8, id: u8) -> u8 {
    if (class, id & !READ_BIT) == (0x07, 0x01) {
        0xFF
    } else {
        TRANSACTION
    }
}

fn report(class: u8, id: u8, size: u8, arguments: &[u8]) -> Report {
    let mut r = [0; REPORT_LEN];
    r[1] = transaction(class, id);
    r[5] = size;
    r[6] = class;
    r[7] = id;
    r[8..8 + arguments.len()].copy_from_slice(arguments);
    r[88] = checksum(&r);
    r
}

/// Усі команди запису, які програма вміє надсилати миші. На миші власника жодної ще не перевірено.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// Діюче значення. Для цієї моделі: `razer_attr_write_dpi` в openrazer.
    Dpi(Dpi),
    /// Рівні та місце активного. `razer_chroma_misc_set_dpi_stages`.
    Stages(Vec<Dpi>, usize),
    PollingRate(u16),
    /// Секунди.
    Idle(u16),
    /// Відсотки.
    LowThreshold(u8),
    /// Перевірено авторами freenapse та open-rzr на інших мишах.
    Button(MouseButton, [u8; 7]),
}

/// Клас, команда й розмір кожного дозволеного запису.
const WRITES: [(u8, u8, u8); 6] = [
    (0x04, 0x05, 0x07),
    (0x04, 0x06, 0x26),
    (0x00, 0x05, 0x01),
    (0x07, 0x03, 0x02),
    (0x07, 0x01, 0x01),
    (0x02, 0x0C, BUTTON_SIZE),
];

impl Write {
    /// `Invalid`, якщо значення поза межами: обрізати його мовчки означало б записати не те.
    pub fn encode(&self) -> Result<Report, ErrorCode> {
        let good = |d: &Dpi| DPI_RANGE.contains(&d.x) && DPI_RANGE.contains(&d.y);
        let ((class, id, size), arguments) = match self {
            Write::Dpi(dpi) if good(dpi) => {
                (WRITES[0], [&[VARSTORE][..], &dpi_bytes(dpi)].concat())
            }
            Write::Stages(stages, active)
                if (1..=MAX_STAGES).contains(&stages.len())
                    && *active < stages.len()
                    && stages.iter().all(good) =>
            {
                // Активний рівень рахують від 1, а номери самих рівнів - від 0: так пишуть
                // openrazer, freenapse і open-rzr.
                let mut a = vec![VARSTORE, *active as u8 + 1, stages.len() as u8];
                for (i, dpi) in stages.iter().enumerate() {
                    a.push(i as u8);
                    a.extend(dpi_bytes(dpi));
                }
                (WRITES[1], a)
            }
            Write::PollingRate(hz) => {
                let code = match hz {
                    1000 => 1,
                    500 => 2,
                    125 => 8,
                    _ => return Err(ErrorCode::Invalid),
                };
                (WRITES[2], vec![code])
            }
            Write::Idle(seconds) if IDLE_RANGE.contains(seconds) => {
                (WRITES[3], seconds.to_be_bytes().to_vec())
            }
            Write::LowThreshold(percent) if THRESHOLD_RANGE.contains(percent) => {
                (WRITES[4], vec![(u16::from(*percent) * 255 / 100) as u8])
            }
            Write::Button(button, function) => {
                let head = [PROFILE, button_code(*button), 0];
                (WRITES[5], [&head[..], function].concat())
            }
            _ => return Err(ErrorCode::Invalid),
        };
        Ok(report(class, id, size, &arguments))
    }
}

/// X, Y та два запасні байти.
fn dpi_bytes(dpi: &Dpi) -> [u8; 6] {
    let ([a, b], [c, d]) = (dpi.x.to_be_bytes(), dpi.y.to_be_bytes());
    [a, b, c, d, 0, 0]
}

/// Коди кнопок: перші п'ять однакові на всіх мишах freenapse. Для двох верхніх цієї моделі джерела
/// немає, тому питаємо обидва відомі варіанти: `0B`/`0C` (Basilisk V2) та `60` (решта мишей).
pub fn button_code(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 0x01,
        MouseButton::Right => 0x02,
        MouseButton::Wheel => 0x03,
        MouseButton::Back => 0x04,
        MouseButton::Forward => 0x05,
        MouseButton::TopFront => 0x0B,
        MouseButton::TopBack => 0x0C,
        MouseButton::TopSingle => 0x60,
    }
}

const CLICKS: [(Click, u8); 5] = [
    (Click::Left, 1),
    (Click::Right, 2),
    (Click::Middle, 3),
    (Click::Back, 4),
    (Click::Forward, 5),
];

/// Категорія, довжина, п'ять байтів даних. `None` - дія, яку програма лише показує.
pub fn encode_action(action: ButtonAction) -> Option<[u8; 7]> {
    Some(match action {
        ButtonAction::Disabled => [0; 7],
        ButtonAction::Click { button } => {
            let code = CLICKS.iter().find(|c| c.0 == button)?.1;
            [1, 1, code, 0, 0, 0, 0]
        }
        ButtonAction::Key { modifiers, usage } => [2, 2, modifiers, usage, 0, 0, 0],
        ButtonAction::Media { usage } => {
            let [high, low] = usage.to_be_bytes();
            [0x0A, 2, high, low, 0, 0, 0]
        }
        ButtonAction::DpiUp => [6, 1, 1, 0, 0, 0, 0],
        ButtonAction::DpiDown => [6, 1, 2, 0, 0, 0, 0],
        ButtonAction::DpiCycle => [6, 1, 6, 0, 0, 0, 0],
        ButtonAction::Other => return None,
    })
}

pub fn decode_action(raw: [u8; 7]) -> ButtonAction {
    let guess = match raw {
        [0, ..] => ButtonAction::Disabled,
        [1, _, code, ..] => match CLICKS.iter().find(|c| c.1 == code) {
            Some(&(button, _)) => ButtonAction::Click { button },
            None => ButtonAction::Other,
        },
        [2, _, modifiers, usage, ..] => ButtonAction::Key { modifiers, usage },
        [0x0A, _, high, low, ..] => ButtonAction::Media {
            usage: u16::from_be_bytes([high, low]),
        },
        [6, _, 1, ..] => ButtonAction::DpiUp,
        [6, _, 2, ..] => ButtonAction::DpiDown,
        [6, _, 6, ..] => ButtonAction::DpiCycle,
        _ => ButtonAction::Other,
    };
    // Показуємо лише те, що зрозуміли до останнього байта.
    if encode_action(guess) == Some(raw) {
        guess
    } else {
        ButtonAction::Other
    }
}

pub fn checksum(report: &Report) -> u8 {
    report[2..88].iter().fold(0, |sum, b| sum ^ b)
}

/// Чи просить звіт лише прочитати. Дивиться на байти, а не на `Query`, тому перевіряє й сам `encode`.
pub fn is_read(report: &Report) -> bool {
    report[7] & READ_BIT != 0
}

/// Чи є звіт одним із дозволених записів. Теж дивиться на байти.
pub fn is_known_write(report: &Report) -> bool {
    let place = match (report[6], report[7]) {
        // DPI й рівні - лише в постійну пам'ять, кнопки - лише профіль 1 без Hypershift.
        (0x04, _) => report[8] == VARSTORE,
        (0x02, _) => report[8] == PROFILE && report[10] == 0,
        _ => true,
    };
    place && WRITES.contains(&(report[6], report[7], report[5]))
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

pub fn decode(request: &Report, r: &Report) -> Answer {
    match r[0] {
        0x00 | 0x01 => return Answer::Pending,
        _ if r[6..8] != request[6..8] => return Answer::Foreign,
        // Відповідь про попередню кнопку ще лежить у миші: чекаємо на свою.
        0x02 if request[6..8] == [0x02, 0x8C] && r[8..10] != request[8..10] => {
            return Answer::Foreign;
        }
        0x02 => {}
        0x03 => return Answer::Done(Err(ErrorCode::Refused)),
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
    /// Активний рахують від 1. На номери не дивимося: приклад openrazer має їх від 1, а записують
    /// їх від 0.
    pub fn stages(&self) -> Result<(Vec<Dpi>, Option<usize>), ErrorCode> {
        let (active, count) = (self.byte(1)?, self.byte(2)? as usize);
        if count > MAX_STAGES {
            return Err(ErrorCode::BadReply);
        }
        let stages = (0..count)
            .map(|i| self.dpi_at(4 + i * 7))
            .collect::<Result<Vec<_>, _>>()?;
        let active = usize::from(active).checked_sub(1);
        Ok((stages, active.filter(|a| *a < count)))
    }

    pub fn serial(&self) -> Result<String, ErrorCode> {
        let text: String = self
            .0
            .iter()
            .take_while(|b| **b != 0)
            .map(|b| char::from(*b))
            .collect();
        if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric()) {
            Ok(text)
        } else {
            Err(ErrorCode::BadReply)
        }
    }

    pub fn idle_seconds(&self) -> Result<u16, ErrorCode> {
        self.word(0)
    }

    pub fn low_percent(&self) -> Result<u8, ErrorCode> {
        Ok(((u32::from(self.byte(0)?) * 100 + 127) / 255) as u8)
    }

    /// Миша повторює профіль і кнопку: чужа відповідь означала б чуже призначення.
    pub fn button(&self, button: MouseButton) -> Result<ButtonState, ErrorCode> {
        if (self.byte(0)?, self.byte(1)?) != (PROFILE, button_code(button)) {
            return Err(ErrorCode::BadReply);
        }
        let raw: [u8; 7] = self
            .0
            .get(3..10)
            .and_then(|r| r.try_into().ok())
            .ok_or(ErrorCode::BadReply)?;
        Ok(ButtonState {
            button,
            action: decode_action(raw),
            raw,
        })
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
pub(crate) fn reply(request: &Report, status: u8, data: &[u8]) -> Report {
    let mut r = *request;
    r[0] = status;
    r[8..88].fill(0);
    r[8..8 + data.len()].copy_from_slice(data);
    r[88] = checksum(&r);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(query: Query, data: &[u8]) -> Arguments {
        let request = query.encode();
        match decode(&request, &reply(&request, 2, data)) {
            Answer::Done(Ok(a)) => a,
            other => panic!("{other:?}"),
        }
    }

    /// Звіт, складений у тесті вручну, без спільного з програмою коду.
    fn bytes(size: u8, class: u8, id: u8, arguments: &[u8]) -> Report {
        let mut r = [0; REPORT_LEN];
        // Лише поріг заряду має інший номер.
        let transaction = if class == 7 && id & 0x7F == 1 {
            0xFF
        } else {
            0x1F
        };
        (r[1], r[5], r[6], r[7]) = (transaction, size, class, id);
        r[8..8 + arguments.len()].copy_from_slice(arguments);
        r[88] = r[2..88].iter().fold(0, |x, b| x ^ b);
        r
    }

    #[test]
    fn exact_bytes_of_every_query() {
        let expect = |q: Query, class, id, size, argument, sum| {
            let mut r = [0; REPORT_LEN];
            let transaction = if q == Query::LowThreshold { 0xFF } else { 0x1F };
            (r[1], r[5], r[6], r[7], r[8], r[88]) = (transaction, size, class, id, argument, sum);
            assert_eq!(q.encode(), r, "{q:?}");
        };
        expect(Query::Firmware, 0x00, 0x81, 0x02, 0, 0x83);
        expect(Query::Battery, 0x07, 0x80, 0x02, 0, 0x85);
        expect(Query::Dpi, 0x04, 0x85, 0x07, 0, 0x86);
        expect(Query::DpiStages, 0x04, 0x86, 0x26, 1, 0xA5);
        expect(Query::PollingRate, 0x00, 0x85, 0x01, 0, 0x84);
        expect(Query::Serial, 0x00, 0x82, 0x16, 0, 0x94);
        expect(Query::Idle, 0x07, 0x83, 0x02, 0, 0x86);
        expect(Query::LowThreshold, 0x07, 0x81, 0x01, 0, 0x87);
        let codes = [1, 2, 3, 0x0B, 0x0C, 0x60, 5, 4];
        for (button, code) in MouseButton::ALL.into_iter().zip(codes) {
            let r = bytes(0x0A, 0x02, 0x8C, &[1, code, 0]);
            assert_eq!(Query::Button(button).encode(), r, "{button:?}");
        }
    }

    /// Приклади значень - з тестів freenapse (`report_roundtrip_and_crc`, `dpi_stages_layout`) та
    /// з `razerchromacommon.c`.
    #[test]
    fn exact_bytes_of_every_write() {
        let dpi = |x, y| Dpi { x, y };
        let cases = [
            (
                Write::Dpi(dpi(1600, 800)),
                bytes(0x07, 0x04, 0x05, &[1, 0x06, 0x40, 0x03, 0x20, 0, 0]),
            ),
            (
                Write::Stages(vec![dpi(400, 400), dpi(800, 800), dpi(1600, 1600)], 1),
                bytes(
                    0x26,
                    0x04,
                    0x06,
                    &[
                        1, 2, 3, 0, 0x01, 0x90, 0x01, 0x90, 0, 0, 1, 0x03, 0x20, 0x03, 0x20, 0, 0,
                        2, 0x06, 0x40, 0x06, 0x40, 0, 0,
                    ],
                ),
            ),
            (Write::PollingRate(1000), bytes(1, 0, 5, &[1])),
            (Write::PollingRate(500), bytes(1, 0, 5, &[2])),
            (Write::PollingRate(125), bytes(1, 0, 5, &[8])),
            (Write::Idle(300), bytes(2, 7, 3, &[0x01, 0x2C])),
            (Write::Idle(900), bytes(2, 7, 3, &[0x03, 0x84])),
            // 0x3F = 25%, 0x26 = 15%, 0x0C = 5%.
            (Write::LowThreshold(25), bytes(1, 7, 1, &[0x3F])),
            (Write::LowThreshold(15), bytes(1, 7, 1, &[0x26])),
            (Write::LowThreshold(5), bytes(1, 7, 1, &[0x0C])),
            (
                Write::Button(MouseButton::Back, [2, 2, 3, 0x10, 0, 0, 0]),
                bytes(0x0A, 0x02, 0x0C, &[1, 4, 0, 2, 2, 3, 0x10]),
            ),
        ];
        for (write, expect) in cases {
            let r = write.encode().unwrap();
            assert_eq!(r, expect, "{write:?}");
            assert!(is_known_write(&r) && !is_read(&r), "{write:?}");
        }
    }

    #[test]
    fn values_outside_the_limits_are_not_encoded() {
        let dpi = |x| Dpi { x, y: 800 };
        for write in [
            Write::Dpi(dpi(99)),
            Write::Dpi(dpi(14001)),
            Write::Stages(vec![], 0),
            Write::Stages(vec![dpi(800); 6], 0),
            Write::Stages(vec![dpi(800)], 1),
            Write::PollingRate(250),
            Write::Idle(59),
            Write::Idle(901),
            Write::LowThreshold(4),
            Write::LowThreshold(26),
        ] {
            assert_eq!(write.encode(), Err(ErrorCode::Invalid), "{write:?}");
        }
    }

    #[test]
    fn queries_only_read_and_unknown_writes_are_not_allowed() {
        for q in Query::all() {
            assert!(is_read(&q.encode()) && !is_known_write(&q.encode()));
        }
        // Режим пристрою, спарювання донгла, профілі: у програмі їх не має бути.
        for (class, id, size) in [(0, 4, 2), (0, 0x41, 3), (0, 0x42, 2), (5, 2, 1), (5, 3, 1)] {
            assert!(!is_known_write(&bytes(size, class, id, &[])));
        }
        // Тимчасове DPI, інший профіль, шар Hypershift.
        assert!(!is_known_write(&bytes(7, 4, 5, &[0])));
        assert!(!is_known_write(&bytes(10, 2, 0x0C, &[2, 4, 0])));
        assert!(!is_known_write(&bytes(10, 2, 0x0C, &[1, 4, 1])));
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
        assert_eq!(done(Query::Idle, &[1, 0x2C]).idle_seconds(), Ok(300));
        let serial = done(Query::Serial, b"PM2143H01234567").serial();
        assert_eq!(serial.as_deref(), Ok("PM2143H01234567"));
        assert!(done(Query::Serial, &[0xFF; 22]).serial().is_err());
        for percent in [5, 10, 15, 20, 25] {
            let raw = Write::LowThreshold(percent).encode().unwrap()[8];
            assert_eq!(done(Query::LowThreshold, &[raw]).low_percent(), Ok(percent));
        }
    }

    /// Приклад із коментаря в `razer_attr_read_dpi_stages`, та ті самі рівні з номерами від 0,
    /// як їх записують.
    #[test]
    fn stages_from_the_openrazer_example() {
        for first in [1, 0] {
            let data = [
                1,
                2,
                2,
                first,
                0x03,
                0x20,
                0x03,
                0x20,
                0,
                0,
                first + 1,
                0x07,
                0x08,
                0x07,
                0x08,
                0,
                0,
            ];
            let (stages, active) = done(Query::DpiStages, &data).stages().unwrap();
            assert_eq!(stages, [Dpi { x: 800, y: 800 }, Dpi { x: 1800, y: 1800 }]);
            assert_eq!(active, Some(1));
        }
    }

    #[test]
    fn a_stage_count_past_the_data_is_a_bad_reply() {
        for count in [2, 9] {
            assert_eq!(
                done(Query::DpiStages, &[1, 1, count]).stages(),
                Err(ErrorCode::BadReply)
            );
        }
    }

    /// Байти - з таблиць `BASILISK_V2_BUTTONS` і `BUTTONS` та конструкторів freenapse.
    #[test]
    fn button_functions() {
        let click = |button| ButtonAction::Click { button };
        let cases = [
            ([0, 0, 0, 0, 0, 0, 0], ButtonAction::Disabled),
            ([1, 1, 1, 0, 0, 0, 0], click(Click::Left)),
            ([1, 1, 5, 0, 0, 0, 0], click(Click::Forward)),
            (
                [2, 2, 3, 0x10, 0, 0, 0],
                ButtonAction::Key {
                    modifiers: 3,
                    usage: 0x10,
                },
            ),
            (
                [0x0A, 2, 0, 0xCD, 0, 0, 0],
                ButtonAction::Media { usage: 0xCD },
            ),
            ([6, 1, 1, 0, 0, 0, 0], ButtonAction::DpiUp),
            ([6, 1, 2, 0, 0, 0, 0], ButtonAction::DpiDown),
            ([6, 1, 6, 0, 0, 0, 0], ButtonAction::DpiCycle),
        ];
        for (raw, action) in cases {
            assert_eq!(
                (decode_action(raw), encode_action(action)),
                (action, Some(raw))
            );
        }
        // Макрос, приціл зі своїм DPI, незвичні байти: показуємо як "інше" й не перекодовуємо.
        for raw in [
            [3, 3, 0, 1, 1, 0, 0],
            [6, 5, 5, 3, 0x14, 3, 0x14],
            [2, 2, 3, 0x10, 0, 0, 9],
        ] {
            assert_eq!(decode_action(raw), ButtonAction::Other);
        }
        assert_eq!(encode_action(ButtonAction::Other), None);
    }

    #[test]
    fn a_reply_about_another_button_is_refused() {
        let data = [1, 4, 0, 1, 1, 4, 0, 0, 0, 0];
        let arguments = done(Query::Button(MouseButton::Back), &data);
        assert!(arguments.button(MouseButton::Back).is_ok());
        assert!(arguments.button(MouseButton::Forward).is_err());
        let request = Query::Button(MouseButton::Forward).encode();
        assert_eq!(
            decode(&request, &reply(&request, 2, &data)),
            Answer::Foreign
        );
    }

    #[test]
    fn statuses() {
        let request = Query::Battery.encode();
        let status = |s| decode(&request, &reply(&request, s, &[0, 9]));
        assert_eq!(status(0), Answer::Pending);
        assert_eq!(status(1), Answer::Pending);
        assert_eq!(status(3), Answer::Done(Err(ErrorCode::Refused)));
        assert_eq!(status(4), Answer::Done(Err(ErrorCode::Asleep)));
        assert_eq!(status(5), Answer::Done(Err(ErrorCode::NotSupported)));
        assert_eq!(
            decode(&request, &reply(&Query::Dpi.encode(), 2, &[])),
            Answer::Foreign
        );
        let mut broken = reply(&request, 2, &[0, 9]);
        broken[88] ^= 1;
        assert_eq!(
            decode(&request, &broken),
            Answer::Done(Err(ErrorCode::BadReply))
        );
    }
}
