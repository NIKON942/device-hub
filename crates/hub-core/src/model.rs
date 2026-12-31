//! Стан пристрою таким, яким його бачить інтерфейс. Лише те, що підтвердив сам пристрій.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    Mouse,
    Buds,
    Keyboard,
}

impl DeviceKind {
    pub const ALL: [DeviceKind; 3] = [DeviceKind::Mouse, DeviceKind::Buds, DeviceKind::Keyboard];

    pub fn id(self) -> &'static str {
        match self {
            DeviceKind::Mouse => "mouse",
            DeviceKind::Buds => "buds",
            DeviceKind::Keyboard => "keyboard",
        }
    }

    pub fn from_id(id: &str) -> Option<DeviceKind> {
        DeviceKind::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// Чому не вдалося прочитати пристрій. Текст для людини - у файлах перекладу, ключ `error.<код>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    /// Пристрою немає в системі.
    NotFound,
    /// Пристрій спить або вимкнений.
    Asleep,
    /// Канал зайнятий іншою програмою.
    ChannelBusy,
    /// Прийшла відповідь на чужу команду: з пристроєм говорить ще хтось.
    Conflict,
    Timeout,
    NotSupported,
    /// Відповідь не вдалося розібрати.
    BadReply,
    /// Bluetooth вимкнений.
    BluetoothOff,
    Io,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 9] = [
        ErrorCode::NotFound,
        ErrorCode::Asleep,
        ErrorCode::ChannelBusy,
        ErrorCode::Conflict,
        ErrorCode::Timeout,
        ErrorCode::NotSupported,
        ErrorCode::BadReply,
        ErrorCode::BluetoothOff,
        ErrorCode::Io,
    ];

    pub fn code(self) -> &'static str {
        match self {
            ErrorCode::NotFound => "notFound",
            ErrorCode::Asleep => "asleep",
            ErrorCode::ChannelBusy => "channelBusy",
            ErrorCode::Conflict => "conflict",
            ErrorCode::Timeout => "timeout",
            ErrorCode::NotSupported => "notSupported",
            ErrorCode::BadReply => "badReply",
            ErrorCode::BluetoothOff => "bluetoothOff",
            ErrorCode::Io => "io",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    /// Ще не питали.
    Unknown,
    /// Відповідає.
    Ready,
    /// Під'єднаний, але спить: показуємо останнє відоме.
    Asleep,
    /// Немає в системі.
    Absent,
    /// Є, але прочитати не вдалося: причина в `error`.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Connection {
    Dongle,
    Cable,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    /// Пристрій з однією батареєю.
    Single,
    Left,
    Right,
    Case,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub part: Part,
    pub percent: u8,
    /// `None`: пристрій цього не повідомляє (миша на змінній батарейці).
    pub charging: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dpi {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MouseDetails {
    /// `None`, якщо миша не змогла відповісти.
    pub dpi: Option<Dpi>,
    pub stages: Vec<Dpi>,
    /// Місце активного рівня в `stages`.
    pub active_stage: Option<usize>,
    pub polling_hz: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NoiseMode {
    Cancelling,
    Off,
    Transparency,
    TransparencyVoice,
}

impl NoiseMode {
    pub const ALL: [NoiseMode; 4] = [
        NoiseMode::Cancelling,
        NoiseMode::Off,
        NoiseMode::Transparency,
        NoiseMode::TransparencyVoice,
    ];

    pub fn id(self) -> &'static str {
        match self {
            NoiseMode::Cancelling => "cancelling",
            NoiseMode::Off => "off",
            NoiseMode::Transparency => "transparency",
            NoiseMode::TransparencyVoice => "transparencyVoice",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudsDetails {
    pub noise: Option<NoiseMode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardDetails {
    /// Донгл спільний для багатьох клавіатур: `false`, доки цю не бачили через кабель.
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Details {
    Mouse(MouseDetails),
    Buds(BudsDetails),
    Keyboard(KeyboardDetails),
}

/// Одне вдале читання пристрою.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub connection: Connection,
    pub model: String,
    /// USB VID:PID або product id навушників.
    pub id: String,
    pub firmware: Option<String>,
    pub battery: Vec<Cell>,
    pub details: Details,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceState {
    pub kind: DeviceKind,
    pub link: Link,
    pub error: Option<ErrorCode>,
    pub connection: Option<Connection>,
    pub model: Option<String>,
    pub id: Option<String>,
    pub firmware: Option<String>,
    pub battery: Vec<Cell>,
    pub details: Option<Details>,
    /// Коли прочитано дані вище, секунди Unix.
    pub read_at: Option<u64>,
}

impl DeviceState {
    pub fn new(kind: DeviceKind) -> Self {
        Self {
            kind,
            link: Link::Unknown,
            error: None,
            connection: None,
            model: None,
            id: None,
            firmware: None,
            battery: Vec::new(),
            details: None,
            read_at: None,
        }
    }

    /// Накладає результат читання. Невдача не стирає останні відомі дані: вони лишаються з часом
    /// читання. Коли пристрою немає, лишаються назва й ідентифікатор, а заряд прибираємо.
    pub fn apply(&mut self, result: Result<Reading, ErrorCode>, now: u64) {
        match result {
            Ok(r) => {
                self.link = Link::Ready;
                self.error = None;
                self.connection = Some(r.connection);
                self.model = Some(r.model);
                self.id = Some(r.id);
                self.firmware = r.firmware;
                self.battery = r.battery;
                self.details = Some(r.details);
                self.read_at = Some(now);
            }
            Err(code) => {
                self.link = match code {
                    ErrorCode::Asleep => Link::Asleep,
                    ErrorCode::NotFound | ErrorCode::BluetoothOff => Link::Absent,
                    _ => Link::Failed,
                };
                self.error = Some(code);
                if self.link == Link::Absent {
                    self.connection = None;
                    self.battery.clear();
                    self.details = None;
                    self.read_at = None;
                }
            }
        }
    }

    /// Найменший заряд самого пристрою, без кейса.
    pub fn lowest(&self) -> Option<Cell> {
        self.battery
            .iter()
            .filter(|c| c.part != Part::Case)
            .min_by_key(|c| c.percent)
            .copied()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn reading(percent: u8) -> Reading {
        Reading {
            connection: Connection::Dongle,
            model: "Test".into(),
            id: "1".into(),
            firmware: None,
            battery: vec![Cell {
                part: Part::Single,
                percent,
                charging: None,
            }],
            details: Details::Keyboard(KeyboardDetails { confirmed: true }),
        }
    }

    #[test]
    fn sleep_keeps_last_known_values() {
        let mut s = DeviceState::new(DeviceKind::Mouse);
        s.apply(Ok(reading(64)), 100);
        s.apply(Err(ErrorCode::Asleep), 200);
        assert_eq!((s.link, s.read_at), (Link::Asleep, Some(100)));
        assert_eq!(s.battery[0].percent, 64);
    }

    #[test]
    fn absence_clears_battery_and_return_restores_it() {
        let mut s = DeviceState::new(DeviceKind::Mouse);
        s.apply(Ok(reading(64)), 100);
        s.apply(Err(ErrorCode::NotFound), 200);
        assert_eq!(s.link, Link::Absent);
        assert!(s.battery.is_empty() && s.read_at.is_none());
        assert_eq!(s.model.as_deref(), Some("Test"));
        s.apply(Ok(reading(63)), 300);
        assert_eq!(
            (s.link, s.error, s.battery[0].percent),
            (Link::Ready, None, 63)
        );
    }

    #[test]
    fn lowest_ignores_the_case() {
        let mut s = DeviceState::new(DeviceKind::Buds);
        let cell = |part, percent| Cell {
            part,
            percent,
            charging: Some(false),
        };
        s.battery = vec![
            cell(Part::Left, 80),
            cell(Part::Right, 75),
            cell(Part::Case, 5),
        ];
        assert_eq!(s.lowest().unwrap().percent, 75);
    }
}
