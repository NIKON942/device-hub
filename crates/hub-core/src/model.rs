//! Стан пристрою таким, яким його бачить інтерфейс. Лише те, що підтвердив сам пристрій.

use crate::{DeviceId, Macro, WriteKind};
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
    /// Пристрій відповів, що команду не виконав.
    Refused,
    /// Навушники не у вухах, тому режим не змінюють.
    NotWorn,
    /// Навушники у вухах: гучний звук пошуку вмикати не можна.
    InEar,
    /// Навушники не сказали, чи вони у вухах.
    WearUnknown,
    /// Команду надіслано, але пристрій віддає інше значення.
    NotApplied,
    /// Неприпустиме значення.
    Invalid,
    /// Донгл спільний для багатьох клавіатур, а ця ще не довела, що вона S75 Pro.
    NeedCable,
    /// Клавіатура та, але це можна зробити лише через кабель.
    OnlyCable,
    /// Через Bluetooth пристрій налаштувань не приймає.
    OverBluetooth,
    /// Пристрій щойно перейшов на інше з'єднання.
    Moved,
    /// Запис обірвався посередині.
    Interrupted,
    /// Дані надіслано повністю, але пристрій цього не підтвердив.
    Unconfirmed,
    /// Копію того, що буде записано, не вдалося зберегти на диску: запис не починали.
    CopyFailed,
    /// Програма не прочитала, що запис зітре: спершу потрібне читання через кабель.
    NeedRead,
    /// Обірвався інший запис: доки його не повторено, прочитати пристрій не можна.
    Unfinished,
    /// У пристрої вже не те, що бачив власник: дані оновлено, запису не було.
    Stale,
    Io,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 25] = [
        ErrorCode::NotFound,
        ErrorCode::Asleep,
        ErrorCode::ChannelBusy,
        ErrorCode::Conflict,
        ErrorCode::Timeout,
        ErrorCode::NotSupported,
        ErrorCode::BadReply,
        ErrorCode::BluetoothOff,
        ErrorCode::Refused,
        ErrorCode::NotWorn,
        ErrorCode::InEar,
        ErrorCode::WearUnknown,
        ErrorCode::NotApplied,
        ErrorCode::Invalid,
        ErrorCode::NeedCable,
        ErrorCode::OnlyCable,
        ErrorCode::OverBluetooth,
        ErrorCode::Moved,
        ErrorCode::Interrupted,
        ErrorCode::CopyFailed,
        ErrorCode::NeedRead,
        ErrorCode::Unfinished,
        ErrorCode::Stale,
        ErrorCode::Unconfirmed,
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
            ErrorCode::Refused => "refused",
            ErrorCode::NotWorn => "notWorn",
            ErrorCode::InEar => "inEar",
            ErrorCode::WearUnknown => "wearUnknown",
            ErrorCode::NotApplied => "notApplied",
            ErrorCode::Invalid => "invalid",
            ErrorCode::NeedCable => "needCable",
            ErrorCode::OnlyCable => "onlyCable",
            ErrorCode::OverBluetooth => "overBluetooth",
            ErrorCode::Moved => "moved",
            ErrorCode::Interrupted => "interrupted",
            ErrorCode::CopyFailed => "copyFailed",
            ErrorCode::NeedRead => "needRead",
            ErrorCode::Unfinished => "unfinished",
            ErrorCode::Stale => "stale",
            ErrorCode::Unconfirmed => "unconfirmed",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dpi {
    pub x: u16,
    pub y: u16,
}

/// Параметри в пам'яті клавіатури.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardOptions {
    /// Не пропускати Win і Alt + Tab. Котрий із двох байтів що забороняє, джерела кажуть по-різному,
    /// тому вони змінюються лише разом. `None` - заборонено щось одне.
    pub lock_windows: Option<bool>,
    pub lock_alt_f4: bool,
    /// 0 - ніколи, 1 - 1 хв, 2 - 5 хв, 3 - 30 хв. Інше - ще не записували.
    pub sleep: u8,
    /// Затримка проти подвійних натискань: 1 найшвидше, 5 найнадійніше. Інше - ще не записували.
    pub response: u8,
}

/// Кнопки миші. Коди - у `dev-razer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseButton {
    Left,
    Right,
    Wheel,
    /// Передня з двох за коліщатком.
    TopFront,
    TopBack,
    /// Єдина кнопка DPI: у частини мишей замість двох верхніх.
    TopSingle,
    Forward,
    Back,
}

impl MouseButton {
    pub const ALL: [MouseButton; 8] = [
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Wheel,
        MouseButton::TopFront,
        MouseButton::TopBack,
        MouseButton::TopSingle,
        MouseButton::Forward,
        MouseButton::Back,
    ];

    pub fn id(self) -> &'static str {
        match self {
            MouseButton::Left => "left",
            MouseButton::Right => "right",
            MouseButton::Wheel => "wheel",
            MouseButton::TopFront => "topFront",
            MouseButton::TopBack => "topBack",
            MouseButton::TopSingle => "topSingle",
            MouseButton::Forward => "forward",
            MouseButton::Back => "back",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Click {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum ButtonAction {
    Disabled,
    Click {
        button: Click,
    },
    /// Коди HID: біти модифікаторів і клавіша.
    Key {
        modifiers: u8,
        usage: u8,
    },
    /// HID consumer usage.
    Media {
        usage: u16,
    },
    DpiUp,
    DpiDown,
    DpiCycle,
    /// Призначення, якого програма не розуміє. Самі байти лишаються в `ButtonState::raw`.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonState {
    pub button: MouseButton,
    pub action: ButtonAction,
    /// Як це зберігає миша: з цих байтів повертають початкове призначення.
    pub raw: [u8; 7],
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MouseDetails {
    /// `None`, якщо миша не змогла відповісти.
    pub dpi: Option<Dpi>,
    pub stages: Vec<Dpi>,
    /// Місце активного рівня в `stages`.
    pub active_stage: Option<usize>,
    pub polling_hz: Option<u16>,
    /// Через скільки секунд спокою миша засинає.
    pub idle_seconds: Option<u16>,
    /// Заряд, за якого сама миша попереджає світлодіодом.
    pub low_percent: Option<u8>,
    pub serial: Option<String>,
    /// Порожньо, якщо миша не віддає призначень.
    pub buttons: Vec<ButtonState>,
}

impl MouseDetails {
    pub fn button(&self, button: MouseButton) -> Option<&ButtonState> {
        self.buttons.iter().find(|b| b.button == button)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Equalizer {
    NatureBalance,
    BassBoost,
    ClearVocals,
}

impl Equalizer {
    pub const ALL: [Equalizer; 3] = [
        Equalizer::NatureBalance,
        Equalizer::BassBoost,
        Equalizer::ClearVocals,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Equalizer::NatureBalance => "natureBalance",
            Equalizer::BassBoost => "bassBoost",
            Equalizer::ClearVocals => "clearVocals",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn id(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tap {
    Single,
    Double,
    Triple,
    LongHold,
}

impl Tap {
    pub fn id(self) -> &'static str {
        match self {
            Tap::Single => "single",
            Tap::Double => "double",
            Tap::Triple => "triple",
            Tap::LongHold => "longHold",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TapAction {
    None,
    PlayPause,
    Previous,
    Next,
    Assistant,
    VolumeUp,
    VolumeDown,
    SwitchDevice,
    GameMode,
    /// Дія, якої програма не знає: її код лишається в `Gesture::code`.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gesture {
    pub side: Side,
    pub tap: Tap,
    pub action: TapAction,
    /// Кнопка й код дії кожного рядка таблиці: один жест буває в кількох.
    pub rows: Vec<[u8; 2]>,
    /// Дії, які ця модель дозволяє для цього жесту.
    pub options: Vec<TapAction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BudsDetails {
    pub noise: Option<NoiseMode>,
    /// Режими, які по черзі вмикає утримання.
    pub hold_cycle: Option<Vec<NoiseMode>>,
    pub equalizer: Option<Equalizer>,
    pub gestures: Vec<Gesture>,
    /// Пауза, коли навушник вийнято.
    pub wear_detection: Option<bool>,
    pub game_mode: Option<bool>,
    /// Чи є хоч один навушник у вусі. `None`, якщо про якийсь із двох нічого не відомо.
    pub worn: Option<bool>,
    /// Чи йде звук Windows на ці навушники.
    pub sound: Option<bool>,
}

/// Ефект підсвітки. Номери ефектів і поля - як у команді клавіатури.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lighting {
    /// 0 - вимкнено.
    pub mode: u8,
    pub color: [u8; 3],
    /// Райдужні кольори замість `color`.
    pub colorful: bool,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyColor {
    /// HID usage клавіші.
    pub key: u8,
    pub color: [u8; 3],
}

/// Власні кольори клавіш. Клавіші, якої немає у списку, підсвітка не вмикає.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paint {
    pub colors: Vec<KeyColor>,
    pub brightness: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyClick {
    Left,
    Right,
    Middle,
    Double,
    ScrollUp,
    ScrollDown,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum KeyAction {
    Disabled,
    /// Коди HID: біти модифікаторів і клавіша. Сам модифікатор теж може бути клавішею.
    Key {
        modifiers: u8,
        usage: u8,
    },
    /// HID consumer usage.
    Media {
        usage: u16,
    },
    Mouse {
        click: KeyClick,
    },
    /// Макрос за місцем у пам'яті, один раз на натискання.
    Macro {
        index: u8,
    },
    /// Дія, якої програма не розуміє: інший режим макросу або зроблене іншою програмою. Повертається в той самий
    /// запис без змін, призначити її самому не можна.
    Other {
        raw: [u8; 4],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBind {
    /// HID usage фізичної клавіші.
    pub key: u8,
    pub action: KeyAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layer {
    Base,
    Fn,
}

/// Що з підсвітки записано останнім.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Glow {
    Effect,
    Paint,
}

/// Прочитане з пам'яті клавіатури через кабель і записане програмою після того. Через донгл
/// прочитати не можна, тож там це останнє відоме.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyboardDetails {
    /// Донгл спільний для багатьох клавіатур: `false`, доки цю не бачили через кабель.
    pub confirmed: bool,
    /// Пам'ять клавіатури хоч раз прочитано. Доки ні, решта - лише записане самою програмою.
    pub recalled: bool,
    /// Кольори, які клавіші показували під час під'єднання кабелю або після "Оновити".
    pub shown: Vec<KeyColor>,
    /// Тоді ж підсвітка була не такою, як записано: її змінили на самій клавіатурі. Назви режиму
    /// клавіатура не повідомляє.
    pub elsewhere: bool,
    pub effect: Option<Lighting>,
    pub paint: Option<Paint>,
    pub glow: Option<Glow>,
    /// Записана іншою програмою підсвітка, якої ця не розуміє: лише самі байти.
    pub odd_light: Option<Vec<u8>>,
    /// Призначення, відмінні від заводських. `None` - шару не прочитано або не вдалося розібрати.
    pub base: Option<Vec<KeyBind>>,
    pub fn_layer: Option<Vec<KeyBind>>,
    /// Макроси за місцями, порожнє місце - без кроків. `None` - не прочитано або не розібрано.
    pub macros: Option<Vec<Macro>>,
    pub options: Option<KeyboardOptions>,
    /// Ті самі параметри байтами: незнайомі лишаються, якими були.
    pub options_raw: Option<Vec<u8>>,
    /// Чи ввімкнула програма нижню й бокову підсвітку. Прочитати її не можна.
    pub side: Option<bool>,
    /// Остання картинка, яку програма записала на екран.
    pub screen: Option<crate::screen::Shown>,
    /// Записи, що обірвалися: що тепер у клавіатурі, невідомо.
    pub unsure: Vec<WriteKind>,
}

impl KeyboardDetails {
    pub fn layer(&self, layer: Layer) -> Option<&Vec<KeyBind>> {
        match layer {
            Layer::Base => self.base.as_ref(),
            Layer::Fn => self.fn_layer.as_ref(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Details {
    Mouse(MouseDetails),
    Buds(BudsDetails),
    /// AULA.
    Keyboard(KeyboardDetails),
    /// Клавіатури Razer.
    Chroma(crate::ChromaDetails),
    /// Крім назви, прошивки й заряду, пристрій нічого не каже.
    Basic,
}

impl Details {
    /// Дописує лише те, чого ще не було. `true`, якщо щось додано.
    pub fn fill(&mut self, from: &Details) -> bool {
        fn put<T: Clone>(to: &mut Option<T>, from: &Option<T>) {
            if to.is_none() {
                to.clone_from(from);
            }
        }
        let before = self.clone();
        match (&mut *self, from) {
            (Details::Mouse(to), Details::Mouse(from)) => {
                if to.stages.is_empty() {
                    to.stages.clone_from(&from.stages);
                    to.active_stage = from.active_stage;
                }
                put(&mut to.dpi, &from.dpi);
                put(&mut to.polling_hz, &from.polling_hz);
                put(&mut to.idle_seconds, &from.idle_seconds);
                put(&mut to.low_percent, &from.low_percent);
                put(&mut to.serial, &from.serial);
                for b in &from.buttons {
                    if to.button(b.button).is_none() {
                        to.buttons.push(*b);
                    }
                }
            }
            (Details::Buds(to), Details::Buds(from)) => {
                put(&mut to.noise, &from.noise);
                put(&mut to.hold_cycle, &from.hold_cycle);
                put(&mut to.equalizer, &from.equalizer);
                put(&mut to.wear_detection, &from.wear_detection);
                put(&mut to.game_mode, &from.game_mode);
                for g in &from.gestures {
                    let same = |x: &Gesture| (x.side, x.tap) == (g.side, g.tap);
                    if !to.gestures.iter().any(same) {
                        to.gestures.push(g.clone());
                    }
                }
            }
            (Details::Chroma(to), Details::Chroma(from)) => {
                put(&mut to.brightness, &from.brightness);
                put(&mut to.game_mode, &from.game_mode);
            }
            (Details::Keyboard(to), Details::Keyboard(from)) => {
                if to.shown.is_empty() {
                    to.shown.clone_from(&from.shown);
                }
                // Нечитана копія - це записане програмою, а не початкове.
                if from.recalled {
                    if !to.recalled {
                        to.recalled = true;
                        to.effect = from.effect;
                        to.glow = from.glow;
                        to.odd_light.clone_from(&from.odd_light);
                    }
                    put(&mut to.paint, &from.paint);
                    put(&mut to.base, &from.base);
                    put(&mut to.fn_layer, &from.fn_layer);
                    put(&mut to.macros, &from.macros);
                    put(&mut to.options, &from.options);
                    put(&mut to.options_raw, &from.options_raw);
                }
            }
            _ => {}
        }
        *self != before
    }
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
    pub device: DeviceId,
    /// Родина: значок, назва й вид сторінки.
    pub kind: DeviceKind,
    pub link: Link,
    pub error: Option<ErrorCode>,
    pub connection: Option<Connection>,
    pub model: Option<String>,
    /// Що пристрій назвав сам. За донглом невпізнаної клавіатури може бути й чужа.
    pub id: Option<String>,
    pub firmware: Option<String>,
    pub battery: Vec<Cell>,
    pub details: Option<Details>,
    /// Коли прочитано дані вище, секунди Unix.
    pub read_at: Option<u64>,
}

impl DeviceState {
    pub fn new(device: DeviceId) -> Self {
        Self {
            device,
            kind: device.kind,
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
            details: Details::Keyboard(KeyboardDetails {
                confirmed: true,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn sleep_keeps_last_known_values() {
        let mut s = DeviceState::new(DeviceId::DEATHADDER);
        s.apply(Ok(reading(64)), 100);
        s.apply(Err(ErrorCode::Asleep), 200);
        assert_eq!((s.link, s.read_at), (Link::Asleep, Some(100)));
        assert_eq!(s.battery[0].percent, 64);
    }

    #[test]
    fn absence_clears_battery_and_return_restores_it() {
        let mut s = DeviceState::new(DeviceId::DEATHADDER);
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
        let mut s = DeviceState::new(DeviceId::ENCO);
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
