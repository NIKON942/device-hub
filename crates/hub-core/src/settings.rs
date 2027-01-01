//! Налаштування програми: один JSON із номером версії схеми та резервною копією.

use crate::live::Live;
use crate::macros::{MAX_REPEAT, Macro, MacroStep};
use crate::sim::Mode;
use crate::themes::{self, Theme};
use crate::{Connection, DeviceId, DeviceKind, WriteKind, catalog};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// 2 - згоди й панель за ID пристрою, а не за родиною.
pub const SCHEMA: u32 = 2;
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

/// Клавіші F13-F24: їх надсилає кнопка миші, а натискати на клавіатурі їх нема чим.
const HELPER_KEYS: RangeInclusive<u8> = 0x68..=0x73;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum HelperAction {
    Macro {
        r#macro: Macro,
    },
    /// Відкрити файл, наче двічі клацнули по ньому.
    Launch {
        path: String,
        #[serde(default)]
        args: String,
    },
}

/// Те, що програма робить сама, коли кнопка миші надсилає клавішу `key`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Helper {
    pub key: u8,
    pub action: HelperAction,
}

impl Helper {
    pub fn is_good(&self) -> bool {
        HELPER_KEYS.contains(&self.key)
            && match &self.action {
                HelperAction::Macro { r#macro: m } => {
                    let restarts = |s: &MacroStep| matches!(s, MacroStep::Down { key } if HELPER_KEYS.contains(key));
                    !m.steps.is_empty()
                        && m.steps.len() <= 1000
                        && (1..=MAX_REPEAT).contains(&m.repeat)
                        && m.is_sound()
                        && !m.steps.iter().any(restarts)
                }
                HelperAction::Launch { path, .. } => Path::new(path).is_absolute(),
            }
    }

    /// Код клавіші Windows.
    pub fn virtual_key(&self) -> Option<u16> {
        let usage = self.key;
        Hotkey {
            modifiers: 0,
            usage,
        }
        .virtual_key()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Helpers {
    /// Макросів у грі на весь екран не відтворювати: античіт може вважати їх забороненими.
    pub pause_fullscreen: bool,
    pub list: Vec<Helper>,
}

impl Helpers {
    pub fn is_good(&self) -> bool {
        let mut keys: Vec<u8> = self.list.iter().map(|h| h.key).collect();
        keys.sort_unstable();
        keys.dedup();
        keys.len() == self.list.len() && self.list.iter().all(Helper::is_good)
    }
}

impl Default for Helpers {
    fn default() -> Self {
        Self {
            pause_fullscreen: true,
            list: vec![],
        }
    }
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
    /// Як коліщатко миші: праворуч - униз.
    ScrollVertical,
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
    pub device: DeviceId,
    pub shown: bool,
    pub data: Vec<PopupData>,
    pub buttons: Vec<PopupButtons>,
}

impl PopupDevice {
    /// Лише заряд, а без батареї - з'єднання.
    fn new(device: DeviceId) -> Self {
        let first = [PopupData::Battery, PopupData::Connection];
        let (data, _) = PopupDevice::choices(device);
        Self {
            device,
            shown: true,
            data: first
                .into_iter()
                .find(|d| data.contains(d))
                .into_iter()
                .collect(),
            buttons: vec![],
        }
    }

    /// Дані й кнопки, які має цей пристрій, у тому порядку, у якому їх видно. Клавіатура кнопок не
    /// має: кожен запис у неї зношує пам'ять, тому його роблять лише у вікні.
    pub fn choices(device: DeviceId) -> (&'static [PopupData], &'static [PopupButtons]) {
        catalog::of(device).map_or((&[], &[]), |s| (&s.data, &s.buttons))
    }

    /// Кожен пристрій не більше ніж один раз, без чужих даних і повторів. Ті, що видно завжди, у
    /// списку завжди. Решту дописує `include`, коли її знайдено, і далі налаштування лишаються.
    fn tidy(list: &mut Vec<PopupDevice>) {
        let mut seen = vec![];
        list.retain(|d| catalog::of(d.device).is_some());
        list.retain(|d| !seen.contains(&d.device) && (seen.push(d.device), true).1);
        for device in catalog::always() {
            if !seen.contains(&device) {
                list.push(PopupDevice::new(device));
            }
        }
        for d in list {
            let (data, buttons) = PopupDevice::choices(d.device);
            d.data = pick(data, &d.data);
            d.buttons = pick(buttons, &d.buttons);
        }
    }
}

fn pick<T: Copy + PartialEq>(all: &[T], chosen: &[T]) -> Vec<T> {
    all.iter().filter(|x| chosen.contains(x)).copied().collect()
}

/// Типи запису, на які власник погодився і які пристрій уже підтвердив.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Consents {
    pub main: Vec<WriteKind>,
    /// Клавіатура через донгл має інші команди, тому й згоди там окремі.
    pub dongle: Vec<WriteKind>,
}

impl Consents {
    pub fn over(&self, device: DeviceId, connection: Option<Connection>) -> &[WriteKind] {
        if apart(device, connection) {
            &self.dongle
        } else {
            &self.main
        }
    }

    pub fn add(&mut self, device: DeviceId, connection: Option<Connection>, write: WriteKind) {
        let list = if apart(device, connection) {
            &mut self.dongle
        } else {
            &mut self.main
        };
        if !list.contains(&write) {
            list.push(write);
        }
    }
}

fn apart(device: DeviceId, connection: Option<Connection>) -> bool {
    (device.kind, connection) == (DeviceKind::Keyboard, Some(Connection::Dongle))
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
    /// Клавіатури, які вже бачили через кабель: донгл можна вважати їхнім.
    pub seen: Vec<DeviceId>,
    pub consents: BTreeMap<DeviceId, Consents>,
    pub hotkeys: Hotkeys,
    pub wheel: Wheel,
    /// Макроси й запуск програм кнопками миші.
    pub helpers: Helpers,
    /// Жива підсвітка клавіатури.
    pub live: Live,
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
            seen: vec![],
            consents: BTreeMap::new(),
            hotkeys: Hotkeys::default(),
            helpers: Helpers::default(),
            wheel: Wheel::default(),
            live: Live::default(),
            popup: catalog::always().map(PopupDevice::new).collect(),
        }
    }
}

impl Settings {
    /// Знайдений пристрій отримує свій рядок у спливній панелі.
    pub fn include(&mut self, device: DeviceId) {
        if catalog::of(device).is_some() && !self.popup.iter().any(|d| d.device == device) {
            self.popup.push(PopupDevice::new(device));
        }
    }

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
        let mut used = vec![];
        self.helpers.list.retain(|h| {
            let good = h.is_good() && !used.contains(&h.key);
            used.push(h.key);
            good
        });
        self.live.tidy();
        PopupDevice::tidy(&mut self.popup);
        self.tidy_themes();
    }
}

/// Папка `data` поряд із програмою робить її портативною: усе своє вона тримає там.
fn beside(exe: &Path) -> Option<PathBuf> {
    let data = exe.parent()?.join("data");
    data.is_dir().then_some(data)
}

/// Чи це портативна копія. `HUB_DATA_DIR` для перевірок важливіша.
pub fn is_portable() -> bool {
    std::env::var_os("HUB_DATA_DIR").is_none() && own_dir().is_some()
}

/// Своя папка замість звичайних у профілі користувача: для налаштувань і для даних вікна.
pub fn own_dir() -> Option<PathBuf> {
    match std::env::var_os("HUB_DATA_DIR") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => beside(&std::env::current_exe().ok()?),
    }
}

/// Папка налаштувань. Імітація має власну, щоб не зачепити справжні.
pub fn data_dir(mode: &Mode) -> PathBuf {
    if let Some(dir) = own_dir() {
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
        self.keep_older(&main);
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

    /// Файл попередньої схеми лишається поруч як `settings.v1.json`: перший же запис замінить його новим.
    fn keep_older(&self, main: &Path) {
        let Ok(bytes) = fs::read(main) else { return };
        let old = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["schema"].as_u64())
            .filter(|v| *v < u64::from(SCHEMA));
        if let Some(v) = old {
            let copy = self.folder.join(format!("settings.v{v}.json"));
            if !copy.exists() {
                let _ = fs::write(copy, bytes);
            }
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
    let Ok(mut value) = serde_json::from_slice::<Value>(&bytes) else {
        return Read::Broken;
    };
    match value["schema"].as_u64() {
        Some(v) if v > SCHEMA as u64 => Read::Newer(v as u32),
        Some(v) => {
            if v < 2 {
                upgrade(&mut value);
            }
            serde_json::from_value(value).map_or(Read::Broken, Read::Good)
        }
        None => Read::Broken,
    }
}

/// Схема 1 знала лише види, і кожного був рівно один пристрій. Усе, що їм належало, переходить до
/// цих самих трьох пристроїв, а не до моделей, доданих пізніше.
fn upgrade(value: &mut Value) {
    let Some(all) = value.as_object_mut() else {
        return;
    };
    let mut consents = BTreeMap::<DeviceId, Value>::new();
    for (old, new) in [("consents", "main"), ("dongleConsents", "dongle")] {
        let Some(Value::Array(list)) = all.remove(old) else {
            continue;
        };
        for write in list {
            // Назва типу запису починається з родини: `mousePolling`.
            let owner = catalog::always()
                .find(|d| write.as_str().is_some_and(|w| w.starts_with(d.kind.id())));
            if let Some(owner) = owner {
                let known = consents.entry(owner).or_insert_with(|| json!({}));
                match known[new].as_array_mut() {
                    Some(list) => list.push(write),
                    None => known[new] = json!([write]),
                }
            }
        }
    }
    all.insert("consents".into(), json!(consents));
    if all.remove("keyboardSeen") == Some(Value::Bool(true)) {
        all.insert("seen".into(), json!([DeviceId::S75]));
    }
    for d in all
        .get_mut("popup")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let kind = d["kind"].as_str().and_then(DeviceKind::from_id);
        let owner = catalog::always().find(|id| Some(id.kind) == kind);
        if let (Some(owner), Some(d)) = (owner, d.as_object_mut()) {
            d.remove("kind");
            d.insert("device".into(), json!(owner));
        }
    }
    all.insert("schema".into(), json!(SCHEMA));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_with_mistakes_are_dropped() {
        use MacroStep::*;
        let made = |key, steps| Helper {
            key,
            action: HelperAction::Macro {
                r#macro: Macro {
                    name: "m".into(),
                    steps,
                    repeat: 1,
                },
            },
        };
        let press = |key| vec![Down { key }, Up { key }];
        let launch = |key, path: &str| Helper {
            key,
            action: HelperAction::Launch {
                path: path.into(),
                args: String::new(),
            },
        };
        let mut s = Settings::default();
        s.helpers.list = vec![
            made(0x68, press(4)),
            // Та сама клавіша вдруге, звичайна клавіша, залишена натиснутою, сам себе, порожній.
            made(0x68, press(5)),
            made(0x04, press(4)),
            made(0x69, vec![Down { key: 4 }]),
            made(0x6A, press(0x6A)),
            made(0x6B, vec![]),
            launch(0x6C, "notepad.exe"),
            launch(0x73, r"C:\Example\app.exe"),
        ];
        s.tidy();
        let left: Vec<u8> = s.helpers.list.iter().map(|h| h.key).collect();
        assert_eq!(left, [0x68, 0x73]);
        assert_eq!(s.helpers.list[1].virtual_key(), Some(0x87));
    }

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

    #[test]
    fn a_data_folder_makes_the_program_portable() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-portable");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("device-hub.exe");
        assert_eq!(beside(&exe), None);
        // Файл із такою назвою - ще не папка даних.
        fs::write(folder.join("data"), "").unwrap();
        assert_eq!(beside(&exe), None);
        fs::remove_file(folder.join("data")).unwrap();
        fs::create_dir(folder.join("data")).unwrap();
        assert_eq!(beside(&exe), Some(folder.join("data")));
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

    /// Файл версії 0.1.1: три пристрої, згоди й порядок панелі. Нові моделі нічого з цього не чіпають.
    #[test]
    fn a_file_of_the_previous_version_keeps_everything() {
        let old = r#"{
            "schema": 2, "theme": "dark", "language": "en", "sideWidth": 222,
            "seen": ["keyboard/0C45:800A"],
            "consents": {
                "keyboard/0C45:800A": {"main": ["keyboardFn"], "dongle": ["keyboardLight"]},
                "mouse/1532:009C": {"main": ["mousePolling"], "dongle": []}
            },
            "popup": [
                {"device": "keyboard/0C45:800A", "shown": false, "data": ["lighting"], "buttons": []},
                {"device": "buds/063810", "shown": true, "data": ["noise"], "buttons": ["connect"]},
                {"device": "mouse/1532:009C", "shown": true, "data": [], "buttons": ["dpi"]}
            ]
        }"#;
        let s = store("previous");
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(s.folder.join(FILE), old).unwrap();
        let before = s.load();
        let mut now = before.clone();
        now.tidy();
        assert_eq!(now, before);
        assert_eq!(
            (now.popup.len(), &*now.theme, now.side_width),
            (3, "dark", 222)
        );
        assert_eq!(now.seen, [DeviceId::S75]);
        let keyboard = &now.consents[&DeviceId::S75];
        assert_eq!(keyboard.main, [WriteKind::KeyboardFn]);
        assert_eq!(keyboard.dongle, [WriteKind::KeyboardLight]);
        // Знайдена клавіатура стає в кінець і згод не успадковує.
        now.include(DeviceId::HUNTSMAN);
        now.include(DeviceId::HUNTSMAN);
        now.tidy();
        assert_eq!(now.popup[..3], before.popup[..]);
        assert_eq!(now.popup[3], PopupDevice::new(DeviceId::HUNTSMAN));
        assert_eq!((now.popup.len(), now.consents.len()), (4, 2));
        s.save(&now).unwrap();
        assert_eq!(s.load(), now);
    }

    /// Файл такої самої форми, як писала програма до схеми 2. Значення вигадані.
    #[test]
    fn an_older_file_moves_to_the_same_devices_and_stays_beside() {
        let old = r##"{
            "schema": 1, "theme": "dark", "lightTheme": "ice", "darkTheme": "night",
            "themes": [], "language": "en", "sideWidth": 222, "block": false, "blockOffset": 7,
            "lowBattery": false, "lowThresholds": [30, 15], "keyboardSeen": true,
            "consents": ["mousePolling", "budsNoise", "keyboardFn", "mouseButton"],
            "dongleConsents": ["keyboardLight"],
            "hotkeys": {"connect": {"modifiers": 5, "usage": 5}, "noise": null},
            "wheel": {"on": true, "turn": "volume", "press": "mute", "altTurn": "arrows",
                "ctrlTurn": "tracks", "shiftTurn": "nothing", "ctrlAltTurn": "nothing",
                "pauseFullscreen": false},
            "popup": [
                {"kind": "keyboard", "shown": false, "data": ["battery", "lighting"], "buttons": []},
                {"kind": "buds", "shown": true, "data": ["battery"], "buttons": ["connect"]},
                {"kind": "mouse", "shown": true, "data": ["dpi"], "buttons": ["polling"]}]
        }"##;
        let s = store("upgrade");
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(s.folder.join(FILE), old).unwrap();
        let popup = |device, shown, data: &[PopupData], buttons: &[PopupButtons]| PopupDevice {
            device,
            shown,
            data: data.to_vec(),
            buttons: buttons.to_vec(),
        };
        let consents = |main: &[WriteKind], dongle: &[WriteKind]| Consents {
            main: main.to_vec(),
            dongle: dongle.to_vec(),
        };
        use WriteKind::*;
        let expect = Settings {
            schema: SCHEMA,
            theme: "dark".into(),
            light_theme: "ice".into(),
            dark_theme: "night".into(),
            themes: vec![],
            language: Lang::En,
            side_width: 222,
            block: false,
            block_offset: Some(7),
            low_battery: false,
            low_thresholds: vec![30, 15],
            seen: vec![DeviceId::S75],
            consents: BTreeMap::from([
                (
                    DeviceId::DEATHADDER,
                    consents(&[MousePolling, MouseButton], &[]),
                ),
                (DeviceId::ENCO, consents(&[BudsNoise], &[])),
                (DeviceId::S75, consents(&[KeyboardFn], &[KeyboardLight])),
            ]),
            hotkeys: Hotkeys {
                connect: Some(Hotkey {
                    modifiers: 5,
                    usage: 5,
                }),
                noise: None,
            },
            helpers: Helpers::default(),
            live: Live::default(),
            wheel: Wheel {
                on: true,
                turn: TurnAction::Volume,
                press: PressAction::Mute,
                alt_turn: TurnAction::Arrows,
                ctrl_turn: TurnAction::Tracks,
                shift_turn: TurnAction::Nothing,
                ctrl_alt_turn: TurnAction::Nothing,
                pause_fullscreen: false,
            },
            popup: vec![
                popup(
                    DeviceId::S75,
                    false,
                    &[PopupData::Battery, PopupData::Lighting],
                    &[],
                ),
                popup(
                    DeviceId::ENCO,
                    true,
                    &[PopupData::Battery],
                    &[PopupButtons::Connect],
                ),
                popup(
                    DeviceId::DEATHADDER,
                    true,
                    &[PopupData::Dpi],
                    &[PopupButtons::Polling],
                ),
            ],
        };
        assert_eq!(s.load(), expect);
        let kept = || fs::read_to_string(s.folder.join("settings.v1.json")).unwrap();
        assert_eq!(kept(), old);
        // Після запису в новому вигляді стара копія лишається недоторканою, і програма її не бере.
        s.save(&expect).unwrap();
        assert_eq!((s.load(), kept()), (expect, old.to_owned()));
        // Резервна копія старої схеми теж читається.
        fs::write(s.folder.join(FILE), "{ oops").unwrap();
        assert_eq!(s.load().side_width, 222);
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
            device: DeviceId::S75,
            shown: false,
            data: vec![PopupData::Dpi, PopupData::Lighting, PopupData::Battery],
            buttons: vec![PopupButtons::Noise],
        };
        s.popup = vec![keyboard.clone(), keyboard];
        s.tidy();
        let order: Vec<_> = s.popup.iter().map(|d| d.device).collect();
        assert_eq!(order, [DeviceId::S75, DeviceId::DEATHADDER, DeviceId::ENCO]);
        assert_eq!(s.popup[0].data, [PopupData::Battery, PopupData::Lighting]);
        assert!(!s.popup[0].shown && s.popup[0].buttons.is_empty());
    }
}
