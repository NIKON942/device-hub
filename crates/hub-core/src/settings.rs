//! Налаштування програми: один JSON із номером версії схеми та резервною копією.

use crate::sim::Mode;
use crate::themes::{self, Theme};
use crate::{DeviceKind, WriteKind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
const MAX_THRESHOLDS: usize = 3;
const FILE: &str = "settings.json";
const BACKUP: &str = "settings.bak.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lang {
    #[default]
    Uk,
    En,
}

/// Комбінація клавіш у кодах HID: біти модифікаторів (Ctrl 1, Shift 2, Alt 4, Win 8) і клавіша.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hotkey {
    pub modifiers: u8,
    pub usage: u8,
}

impl Hotkey {
    /// Код клавіші Windows. `None`, якщо таку комбінацію не можна забирати в інших програм.
    pub fn virtual_key(self) -> Option<u16> {
        let key = match self.usage {
            0x04..=0x1D => u16::from(self.usage - 0x04) + 0x41,
            0x1E..=0x26 => u16::from(self.usage - 0x1E) + 0x31,
            0x27 => 0x30,
            0x3A..=0x45 => u16::from(self.usage - 0x3A) + 0x70,
            0x68..=0x73 => u16::from(self.usage - 0x68) + 0x7C,
            _ => return None,
        };
        // Самі лише Shift чи клавіша без нічого - це звичайний набір тексту. F13-F24 вільні.
        let good = self.modifiers < 0x10 && (self.modifiers & 0x0D != 0 || self.usage >= 0x68);
        good.then_some(key)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkeys {
    /// Під'єднати або від'єднати навушники.
    pub connect: Option<Hotkey>,
    /// Наступний режим шуму.
    pub noise: Option<Hotkey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnAction {
    /// Як без програми: клавішу не чіпаємо.
    Volume,
    Tracks,
    Desktops,
    /// Стрілки ліворуч і праворуч: перемотування відео.
    Arrows,
    /// Прокручування вбік під вказівником миші.
    Scroll,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PressAction {
    Screenshot,
    /// Як без програми.
    Mute,
    PlayPause,
    Nothing,
}

/// Дії коліщатка клавіатури. Вимкнено, доки власник не ввімкне: поруч може працювати AutoHotkey.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wheel {
    pub on: bool,
    pub turn: TurnAction,
    pub press: PressAction,
    pub alt_turn: TurnAction,
    pub ctrl_turn: TurnAction,
    pub shift_turn: TurnAction,
    pub ctrl_alt_turn: TurnAction,
    /// Поки програма займає весь екран, клавіш не перехоплювати: античити можуть бути проти.
    pub pause_fullscreen: bool,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            on: false,
            turn: TurnAction::Volume,
            press: PressAction::Screenshot,
            alt_turn: TurnAction::Tracks,
            ctrl_turn: TurnAction::Arrows,
            shift_turn: TurnAction::Scroll,
            ctrl_alt_turn: TurnAction::Desktops,
            pause_fullscreen: true,
        }
    }
}

/// Що показувати про пристрій у спливній панелі.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PopupData {
    Battery,
    Connection,
    Dpi,
    Polling,
    Noise,
    Equalizer,
    Lighting,
}

/// Ряди клавіш під назвою пристрою.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PopupButtons {
    Dpi,
    Polling,
    Noise,
    Connect,
}

/// Пристрій у спливній панелі. Порядок у списку - порядок на панелі.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PopupDevice {
    pub kind: DeviceKind,
    pub shown: bool,
    pub data: Vec<PopupData>,
    pub buttons: Vec<PopupButtons>,
}

impl PopupDevice {
    /// Лише заряд.
    fn new(kind: DeviceKind) -> Self {
        Self {
            kind,
            shown: true,
            data: vec![PopupData::Battery],
            buttons: vec![],
        }
    }

    /// Дані й кнопки, які має цей пристрій, у тому порядку, у якому їх видно. Клавіатура кнопок не
    /// має: кожен запис у неї зношує пам'ять, тому його роблять лише у вікні.
    pub fn choices(kind: DeviceKind) -> (&'static [PopupData], &'static [PopupButtons]) {
        use PopupData::*;
        match kind {
            DeviceKind::Mouse => (
                &[Battery, Dpi, Polling, Connection],
                &[PopupButtons::Dpi, PopupButtons::Polling],
            ),
            DeviceKind::Buds => (
                &[Battery, Noise, Equalizer, Connection],
                &[PopupButtons::Noise, PopupButtons::Connect],
            ),
            DeviceKind::Keyboard => (&[Battery, Lighting, Connection], &[]),
        }
    }

    /// Кожен пристрій рівно один раз, без чужих даних і повторів.
    fn tidy(list: &mut Vec<PopupDevice>) {
        let mut seen = vec![];
        list.retain(|d| !seen.contains(&d.kind) && (seen.push(d.kind), true).1);
        for kind in DeviceKind::ALL {
            if !seen.contains(&kind) {
                list.push(PopupDevice::new(kind));
            }
        }
        for d in list {
            let (data, buttons) = PopupDevice::choices(d.kind);
            d.data = pick(data, &d.data);
            d.buttons = pick(buttons, &d.buttons);
        }
    }
}

fn pick<T: Copy + PartialEq>(all: &[T], chosen: &[T]) -> Vec<T> {
    all.iter().filter(|x| chosen.contains(x)).copied().collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema: u32,
    /// `system` або назва однієї теми.
    pub theme: String,
    /// Теми для режиму `system`.
    pub light_theme: String,
    pub dark_theme: String,
    /// Власні теми. Вбудовані лежать у `themes/`.
    pub themes: Vec<Theme>,
    pub language: Lang,
    /// Ширина бічної панелі вікна в логічних пікселях.
    pub side_width: u16,
    /// Блок на панелі завдань.
    pub block: bool,
    /// Відступ блока від лівого краю панелі в логічних пікселях. `None` - вибрати самому.
    pub block_offset: Option<i32>,
    pub low_battery: bool,
    pub low_thresholds: Vec<u8>,
    /// Клавіатуру вже бачили через кабель, тож донгл можна вважати її донглом.
    pub keyboard_seen: bool,
    /// Типи запису, на які власник погодився і які пристрій уже підтвердив.
    pub consents: Vec<WriteKind>,
    /// Те саме для запису в клавіатуру через донгл: там інші команди.
    pub dongle_consents: Vec<WriteKind>,
    pub hotkeys: Hotkeys,
    pub wheel: Wheel,
    pub popup: Vec<PopupDevice>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            theme: themes::SYSTEM.into(),
            light_theme: themes::LIGHT.into(),
            dark_theme: themes::DARK.into(),
            themes: vec![],
            language: Lang::Uk,
            side_width: 180,
            block: true,
            block_offset: None,
            low_battery: true,
            low_thresholds: vec![20, 10],
            keyboard_seen: false,
            consents: vec![],
            dongle_consents: vec![],
            hotkeys: Hotkeys::default(),
            wheel: Wheel::default(),
            popup: DeviceKind::ALL.map(PopupDevice::new).to_vec(),
        }
    }
}

impl Settings {
    /// Прибирає з налаштувань те, чого програма не вміє показати чи виконати.
    pub fn tidy(&mut self) {
        self.low_thresholds.retain(|t| (1..=90).contains(t));
        self.low_thresholds.sort_unstable_by(|a, b| b.cmp(a));
        self.low_thresholds.dedup();
        self.low_thresholds.truncate(MAX_THRESHOLDS);
        for key in [&mut self.hotkeys.connect, &mut self.hotkeys.noise] {
            *key = key.filter(|k| k.virtual_key().is_some());
        }
        // Межі ті самі, що в `SideEdge.tsx`: ширша панель не лишила б місця рисунку клавіатури.
        self.side_width = self.side_width.clamp(160, 280);
        PopupDevice::tidy(&mut self.popup);
        self.tidy_themes();
    }
}

/// Папка даних. `HUB_DATA_DIR` - для перевірок, імітація має власну, щоб не зачепити справжні налаштування.
pub fn data_dir(mode: &Mode) -> PathBuf {
    if let Some(dir) = std::env::var_os("HUB_DATA_DIR") {
        let dir = PathBuf::from(dir);
        // Початкові значення з імітації не мають стати початковими для справжнього пристрою.
        return if mode.is_sim() { dir.join("sim") } else { dir };
    }
    let base = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DeviceHub");
    if mode.is_sim() {
        base.join("sim")
    } else {
        base
    }
}

pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Пошкоджений файл не губиться: беремо резервну копію, а його відкладаємо як `settings.broken.json`.
    /// Файл новішої версії теж відкладаємо, щоб не перезаписати.
    pub fn load(&self) -> Settings {
        let main = self.folder.join(FILE);
        match read(&main) {
            Read::Good(s) => return *s,
            Read::Missing => {}
            Read::Broken => drop(fs::copy(&main, self.folder.join("settings.broken.json"))),
            Read::Newer(v) => {
                let _ = fs::copy(&main, self.folder.join(format!("settings.v{v}.json")));
                return Settings::default();
            }
        }
        match read(&self.folder.join(BACKUP)) {
            Read::Good(s) => *s,
            _ => Settings::default(),
        }
    }

    /// Пише через тимчасовий файл, щоб збій посеред запису не лишив половину.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let (main, temp) = (self.folder.join(FILE), self.folder.join("settings.tmp"));
        fs::write(&temp, serde_json::to_vec_pretty(settings)?)?;
        if matches!(read(&main), Read::Good(_)) {
            fs::copy(&main, self.folder.join(BACKUP))?;
        }
        fs::rename(temp, main)
    }
}

enum Read {
    Good(Box<Settings>),
    Missing,
    Broken,
    Newer(u32),
}

fn read(path: &Path) -> Read {
    let Ok(bytes) = fs::read(path) else {
        return Read::Missing;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Read::Broken;
    };
    match value["schema"].as_u64() {
        Some(v) if v > SCHEMA as u64 => Read::Newer(v as u32),
        Some(_) => serde_json::from_value(value).map_or(Read::Broken, Read::Good),
        None => Read::Broken,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_never_take_plain_typing() {
        let key = |modifiers, usage| Hotkey { modifiers, usage }.virtual_key();
        // Ctrl+Alt+B, Win+0, F13.
        assert_eq!(key(5, 0x05), Some(0x42));
        assert_eq!((key(8, 0x27), key(0, 0x68)), (Some(0x30), Some(0x7C)));
        for (modifiers, usage) in [(0, 0x05), (2, 0x05), (0, 0x3A), (1, 0x28), (0x11, 0x05)] {
            assert_eq!(key(modifiers, usage), None);
        }
    }

    /// Папка у `target`, щоб тести нічого не лишали поза проєктом.
    fn store(name: &str) -> Store {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-settings")
            .join(name);
        let _ = fs::remove_dir_all(&folder);
        Store::new(folder)
    }

    fn dark() -> Settings {
        Settings {
            theme: themes::DARK.into(),
            ..Settings::default()
        }
    }

    #[test]
    fn round_trip_and_defaults() {
        let s = store("round");
        assert_eq!(s.load(), Settings::default());
        s.save(&dark()).unwrap();
        assert_eq!(s.load(), dark());
    }

    #[test]
    fn a_broken_file_falls_back_to_the_backup() {
        let s = store("broken");
        s.save(&dark()).unwrap();
        s.save(&Settings {
            language: Lang::En,
            ..dark()
        })
        .unwrap();
        fs::write(s.folder.join(FILE), "{ oops").unwrap();
        assert_eq!(s.load(), dark());
        assert!(s.folder.join("settings.broken.json").exists());
    }

    #[test]
    fn a_broken_file_never_replaces_a_good_backup() {
        let s = store("backup");
        s.save(&dark()).unwrap();
        s.save(&dark()).unwrap();
        fs::write(s.folder.join(FILE), "{ oops").unwrap();
        s.save(&Settings::default()).unwrap();
        assert!(matches!(read(&s.folder.join(BACKUP)), Read::Good(b) if *b == dark()));
    }

    #[test]
    fn a_newer_file_is_set_aside() {
        let s = store("newer");
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(s.folder.join(FILE), r#"{"schema":9,"theme":"neon"}"#).unwrap();
        assert_eq!(s.load(), Settings::default());
        assert!(s.folder.join("settings.v9.json").exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let s = store("fields");
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(
            s.folder.join(FILE),
            r#"{"schema":1,"theme":"dark","old":1}"#,
        )
        .unwrap();
        assert_eq!(s.load(), dark());
    }

    #[test]
    fn the_popup_has_each_device_once_and_only_what_it_can_show() {
        let mut s = Settings::default();
        s.popup.clear();
        s.tidy();
        assert_eq!(s, Settings::default());
        assert!(
            s.popup
                .iter()
                .all(|d| d.shown && d.data == [PopupData::Battery] && d.buttons.is_empty())
        );
        let keyboard = PopupDevice {
            kind: DeviceKind::Keyboard,
            shown: false,
            data: vec![PopupData::Dpi, PopupData::Lighting, PopupData::Battery],
            buttons: vec![PopupButtons::Noise],
        };
        s.popup = vec![keyboard.clone(), keyboard];
        s.tidy();
        let kinds: Vec<_> = s.popup.iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [DeviceKind::Keyboard, DeviceKind::Mouse, DeviceKind::Buds]
        );
        assert_eq!(s.popup[0].data, [PopupData::Battery, PopupData::Lighting]);
        assert!(!s.popup[0].shown && s.popup[0].buttons.is_empty());
    }
}
