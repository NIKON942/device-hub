//! Кодування команд S75 Pro. Лише байти, без введення-виведення.
//!
//! Кабель: пакети по 64 байти. Керівна команда - `04 <op>`, кількість пакетів даних у байтах 8-9,
//! дані закінчуються на `AA 55`. Донгл: кадри `команда, довжина, номер, 28 байтів, сума`, сеансу немає,
//! кожен кадр пишеться одразу.

use hub_core::change::FN_KEY;
use hub_core::{ErrorCode, KeyAction, KeyBind, KeyClick, KeyColor, Lighting, Paint};
use serde::Deserialize;
use std::sync::OnceLock;

pub type Packet = [u8; 64];
pub type Frame = [u8; 32];

/// Дані кольорів і призначень: 9 пакетів, по 4 байти на клавішу.
pub const BLOCK: usize = 9 * 64;

pub const BEGIN: u8 = 0x18;
pub const END: u8 = 0x02;
pub const APPLY: u8 = 0xF0;
pub const READ_COLORS: u8 = 0xF5;
/// Режим підсвітки, що показує власні кольори клавіш.
const PAINT_MODE: u8 = 0x80;
const BATTERY: u8 = 0x20;
const INFO: u8 = 0x02;
/// Дані одного кадру донгла.
const PART: usize = 28;

/// Усі команди запису, які вміє програма. Кожна пише у flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    Light = 0x13,
    Colors = 0x23,
    BaseKeys = 0x11,
    FnKeys = 0x27,
}

impl Write {
    pub const ALL: [Write; 4] = [Write::Light, Write::Colors, Write::BaseKeys, Write::FnKeys];

    /// Та сама команда через донгл.
    pub fn over_dongle(self) -> u8 {
        match self {
            Write::Light => 0x05,
            Write::BaseKeys => 0x10,
            Write::FnKeys => 0x12,
            Write::Colors => 0x14,
        }
    }
}

/// Що можна прочитати з пам'яті клавіатури через кабель. Команди взято з розбору прошивки 1.03
/// (`Aula_S75_Pro`, FIRMWARE_AUDIT, розділ 2.4), де вони лише читають. Інших кодів не надсилати.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Info = 0x05,
    BaseKeys = 0x10,
    Light = 0x12,
    Settings = 0x16,
    Colors = 0x22,
    FnKeys = 0x26,
}

impl Stored {
    pub const ALL: [Stored; 6] = [
        Stored::Info,
        Stored::Light,
        Stored::Settings,
        Stored::Colors,
        Stored::BaseKeys,
        Stored::FnKeys,
    ];

    /// Скільки пакетів по 64 байти займає.
    pub fn count(self) -> u8 {
        match self {
            Stored::Info | Stored::Light | Stored::Settings => 1,
            Stored::Colors | Stored::BaseKeys | Stored::FnKeys => 9,
        }
    }
}

/// Чи збігається прочитане із сумою байтів, яку клавіатура каже у відповіді на "кінець". Прошивка
/// додає до суми ще один пакет після потрібних: порожній або стертий, з самих `FF`.
pub fn is_whole(block: &[u8], end: &Packet) -> bool {
    let sum: u32 = block.iter().map(|b| u32::from(*b)).sum();
    let told = u32::from_le_bytes([end[4], end[5], end[6], end[7]]);
    (end[1], end[3]) == (END, 0x01) && (sum..=sum + 64 * 0xFF).contains(&told)
}

/// Прошивка з блоку `Stored::Info`. `None`, якщо це не AULA S75 Pro.
pub fn stored_firmware(block: &[u8]) -> Option<u16> {
    let known = block.starts_with(&[0x40, 0x30]) && block.get(4..8)? == [0x45, 0x0C, 0x0A, 0x80];
    known.then(|| u16::from_le_bytes([block[8], block[9]]))
}

/// Один запис: початок, команда, дані, кінець, застосувати.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub write: Write,
    pub data: Vec<Packet>,
}

impl Session {
    /// Усі пакети по порядку.
    pub fn packets(&self) -> Vec<Packet> {
        let mut all = vec![
            command(BEGIN, 0),
            command(self.write as u8, self.data.len() as u8),
        ];
        all.extend(&self.data);
        all.extend([command(END, 0), command(APPLY, 0)]);
        all
    }

    /// Те саме кадрами донгла. Номер кадру задає місце в пам'яті, а меж прошивка не перевіряє: більший
    /// за 20 стер би сусідні дані. Тому блок завжди рівно один, 21 кадр.
    pub fn frames(&self) -> Vec<Frame> {
        let command = self.write.over_dongle();
        let all = self.data.concat();
        if self.write == Write::Light {
            let mut part = [0; 16];
            part[..14].copy_from_slice(&all[..14]);
            part[14..].copy_from_slice(&[0xAA, 0x55]);
            return vec![frame(command, 0, &part)];
        }
        assert_eq!(all.len(), BLOCK);
        let parts = all.chunks(PART).enumerate();
        parts.map(|(i, p)| frame(command, i as u8, p)).collect()
    }
}

pub fn command(op: u8, count: u8) -> Packet {
    let mut p = [0; 64];
    (p[0], p[1], p[8]) = (0x04, op, count);
    p
}

fn light(l: &Lighting) -> Session {
    let mut p = [0; 64];
    let [r, g, b] = l.color;
    p[..4].copy_from_slice(&[l.mode, r, g, b]);
    p[8..12].copy_from_slice(&[u8::from(l.colorful), l.brightness, l.speed, l.direction]);
    p[62..].copy_from_slice(&[0xAA, 0x55]);
    Session {
        write: Write::Light,
        data: vec![p],
    }
}

pub fn effect(l: &Lighting) -> Vec<Session> {
    vec![light(l)]
}

/// Спершу режим власних кольорів, потім самі кольори, як у драйвера AULA.
pub fn paint(p: &Paint) -> Result<Vec<Session>, ErrorCode> {
    let mode = Lighting {
        mode: PAINT_MODE,
        color: [255; 3],
        colorful: false,
        brightness: p.brightness,
        speed: 0,
        direction: 0,
    };
    let mut cells = Vec::new();
    for c in &p.colors {
        let index = index(c.key).ok_or(ErrorCode::Invalid)?;
        cells.push((index, [index, c.color[0], c.color[1], c.color[2]]));
    }
    Ok(vec![light(&mode), block(Write::Colors, &cells)])
}

pub fn keys(write: Write, binds: &[KeyBind]) -> Result<Vec<Session>, ErrorCode> {
    let mut cells = Vec::new();
    for b in binds {
        let index = index(b.key)
            .filter(|_| b.key != FN_KEY)
            .ok_or(ErrorCode::Invalid)?;
        cells.push((index, action(b.action)));
    }
    Ok(vec![block(write, &cells)])
}

fn block(write: Write, cells: &[(u8, [u8; 4])]) -> Session {
    let mut all = [0; BLOCK];
    for (index, bytes) in cells {
        let at = usize::from(*index) * 4;
        all[at..at + 4].copy_from_slice(bytes);
    }
    all[BLOCK - 2..].copy_from_slice(&[0xAA, 0x55]);
    let (packets, _) = all.as_chunks::<64>();
    Session {
        write,
        data: packets.to_vec(),
    }
}

fn action(a: KeyAction) -> [u8; 4] {
    match a {
        KeyAction::Disabled => [0x05, 0x03, 0, 0],
        // Модифікатор як клавіша - це його біт.
        KeyAction::Key { modifiers, usage } if (0xE0..=0xE7).contains(&usage) => {
            [0x02, modifiers | 1 << (usage - 0xE0), 0, 0]
        }
        KeyAction::Key { modifiers, usage } => [0x02, modifiers, usage, 0],
        KeyAction::Media { usage } => {
            let [low, high] = usage.to_le_bytes();
            [0x03, low, high, 0]
        }
        KeyAction::Mouse { click } => {
            let [a, b] = match click {
                KeyClick::Left => [0x01, 0x01],
                KeyClick::Right => [0x01, 0x02],
                KeyClick::Middle => [0x01, 0x04],
                KeyClick::Double => [0x01, 0x03],
                KeyClick::ScrollUp => [0x03, 0x01],
                KeyClick::ScrollDown => [0x03, 0xFF],
                KeyClick::Back => [0x01, 0x08],
                KeyClick::Forward => [0x01, 0x10],
            };
            [0x01, a, b, 0]
        }
    }
}

/// Кольори всіх клавіш із прочитаного блоку. `None`, якщо хоч одна клавіша не на своєму місці.
/// Клавіша без кольору може прийти й без номера: самі нулі, як у нашому записі.
pub fn colors(block: &[u8; BLOCK]) -> Option<Vec<KeyColor>> {
    let mut signed = false;
    let one = |&(key, index): &(u8, u8)| {
        let at = usize::from(index) * 4;
        let quad = &block[at..at + 4];
        signed |= index != 0 && quad[0] == index;
        (quad[0] == index || quad == [0; 4]).then(|| KeyColor {
            key,
            color: [quad[1], quad[2], quad[3]],
        })
    };
    let all = layout().iter().map(one).collect();
    if signed { all } else { None }
}

fn frame(command: u8, number: u8, part: &[u8]) -> Frame {
    let mut f = [0; 32];
    (f[0], f[1], f[2]) = (command, part.len() as u8, number);
    f[3..3 + part.len()].copy_from_slice(part);
    f[31] = f[..31].iter().fold(0, |sum: u8, b| sum.wrapping_add(*b));
    f
}

pub fn battery_request() -> Frame {
    frame(BATTERY, 0, &[0])
}

/// Хто на зв'язку з донглом (`Aula_S75_Pro`, `read_device_info`).
pub fn info_request() -> Frame {
    frame(INFO, 0, &[])
}

/// Прошивка клавіатури, якщо це саме S75 Pro. `None` - інша клавіатура або незрозуміла відповідь.
pub fn info(reply: &Frame) -> Option<u16> {
    let word = |at: usize| u16::from_le_bytes([reply[at], reply[at + 1]]);
    (is_echo(&info_request(), reply) && (word(7), word(9)) == crate::CABLE).then(|| word(11))
}

/// Клавіатура підтверджує кадр, повертаючи його команду, довжину й номер.
pub fn is_echo(sent: &Frame, reply: &Frame) -> bool {
    sent[..3] == reply[..3]
}

/// Відсотки з відповіді донгла. `None`, якщо це відповідь на інше або заряд ще невідомий.
pub fn battery(reply: &Frame) -> Option<u8> {
    let known = is_echo(&battery_request(), reply) && reply[3] != 0;
    known.then(|| reply[3].min(100))
}

fn index(key: u8) -> Option<u8> {
    layout().iter().find(|(k, _)| *k == key).map(|(_, i)| *i)
}

/// HID usage клавіші та її місце в блоках. Для кольорів і призначень воно на S75 Pro однакове.
fn layout() -> &'static [(u8, u8)] {
    #[derive(Deserialize)]
    struct File {
        keys: Vec<Key>,
    }
    #[derive(Deserialize)]
    struct Key {
        code: u8,
        index: u8,
    }
    static LAYOUT: OnceLock<Vec<(u8, u8)>> = OnceLock::new();
    LAYOUT.get_or_init(|| {
        let file: File = serde_json::from_str(include_str!("../../../layouts/aula-s75-pro.json"))
            .expect("built-in layout");
        file.keys.iter().map(|k| (k.code, k.index)).collect()
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    pub fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Записано драйвером AULA Toolkit: `scripts/aula-fixtures.mjs`.
    pub fn toolkit() -> Value {
        serde_json::from_str(include_str!("../tests/toolkit.json")).unwrap()
    }

    /// Приклад і пакети, які для нього надсилає AULA Toolkit.
    pub fn cases<T: DeserializeOwned>(name: &str) -> Vec<(T, Vec<String>)> {
        let all = toolkit()[name].as_array().unwrap().clone();
        assert!(!all.is_empty());
        all.into_iter()
            .map(|c| {
                (
                    serde_json::from_value(c["input"].clone()).unwrap(),
                    serde_json::from_value(c["packets"].clone()).unwrap(),
                )
            })
            .collect()
    }

    fn sent(sessions: &[Session]) -> Vec<String> {
        sessions
            .iter()
            .flat_map(Session::packets)
            .map(|p| hex(&p))
            .collect()
    }

    #[test]
    fn effects_match_the_toolkit() {
        for (l, packets) in cases::<Lighting>("effects") {
            assert_eq!(sent(&effect(&l)), packets, "{l:?}");
        }
    }

    #[test]
    fn colors_match_the_toolkit() {
        for (p, packets) in cases::<Paint>("paints") {
            assert_eq!(sent(&paint(&p).unwrap()), packets, "{p:?}");
        }
    }

    #[test]
    fn keymaps_match_the_toolkit() {
        for (name, write) in [("base", Write::BaseKeys), ("fn", Write::FnKeys)] {
            for (binds, packets) in cases::<Vec<KeyBind>>(name) {
                assert_eq!(sent(&keys(write, &binds).unwrap()), packets, "{binds:?}");
            }
        }
    }

    /// Кадри донгла для тих самих прикладів.
    fn over_dongle<T: DeserializeOwned>(name: &str) -> Vec<(T, Vec<String>)> {
        let all = toolkit()[name].as_array().unwrap().clone();
        let get = |c: &Value| {
            (
                serde_json::from_value(c["input"].clone()).unwrap(),
                serde_json::from_value(c["frames"].clone()).unwrap(),
            )
        };
        all.iter().map(get).collect()
    }

    fn framed(sessions: &[Session]) -> Vec<String> {
        let frames = sessions.iter().flat_map(Session::frames);
        frames.map(|f| hex(&f)).collect()
    }

    #[test]
    fn dongle_frames_match_the_toolkit() {
        for (l, frames) in over_dongle::<Lighting>("effects") {
            assert_eq!(framed(&effect(&l)), frames, "{l:?}");
        }
        for (p, frames) in over_dongle::<Paint>("paints") {
            assert_eq!(framed(&paint(&p).unwrap()), frames, "{p:?}");
        }
        for (name, write) in [("base", Write::BaseKeys), ("fn", Write::FnKeys)] {
            for (binds, frames) in over_dongle::<Vec<KeyBind>>(name) {
                assert_eq!(framed(&keys(write, &binds).unwrap()), frames, "{binds:?}");
            }
        }
    }

    /// Номер понад 20 стер би в клавіатурі чужу сторінку пам'яті.
    #[test]
    fn dongle_frames_stay_inside_their_page() {
        for write in [Write::Colors, Write::BaseKeys, Write::FnKeys] {
            let frames = block(write, &[(143 - 1, [9; 4])]).frames();
            let numbers: Vec<u8> = frames.iter().map(|f| f[2]).collect();
            assert_eq!(numbers, (0..=20).collect::<Vec<u8>>());
            assert_eq!(
                (frames[20][1], &frames[20][15..19]),
                (16, &[0, 0, 0xAA, 0x55][..])
            );
        }
    }

    #[test]
    fn only_this_keyboard_is_recognised() {
        let mut reply = info_request();
        assert_eq!(
            (hex(&reply), info(&reply)),
            (format!("02{}02", "00".repeat(30)), None)
        );
        // Мітка, VID, PID, прошивка: `PROTOCOL.md`, команда 02.
        reply[3..13].copy_from_slice(&[0x40, 0x30, 0, 0, 0x45, 0x0C, 0x0A, 0x80, 0x10, 0x01]);
        assert_eq!(info(&reply), Some(0x0110));
        reply[9] = 0x0B;
        assert_eq!(info(&reply), None);
    }

    #[test]
    fn reads_match_the_toolkit() {
        let toolkit = toolkit();
        assert_eq!(hex(&command(READ_COLORS, 9)), toolkit["readColors"]);
        assert_eq!(hex(&command(END, 0)), toolkit["end"]);
        assert_eq!(hex(&battery_request()), toolkit["battery"]);
    }

    #[test]
    fn layout_matches_the_toolkit() {
        let theirs: Vec<[u8; 3]> = serde_json::from_value(toolkit()["layout"].clone()).unwrap();
        let ours: Vec<[u8; 3]> = layout().iter().map(|&(k, i)| [k, i, i]).collect();
        assert_eq!(ours, theirs);
        assert_eq!(ours.len(), 80);
    }

    #[test]
    fn fn_and_unknown_keys_are_never_written() {
        let bind = |key| KeyBind {
            key,
            action: KeyAction::Disabled,
        };
        for key in [FN_KEY, 0x00, 0x46] {
            assert_eq!(
                keys(Write::FnKeys, &[bind(4), bind(key)]),
                Err(ErrorCode::Invalid)
            );
        }
    }

    #[test]
    fn colors_come_back_from_a_block() {
        let (p, _) = cases::<Paint>("paints").pop().unwrap();
        let sessions = paint(&p).unwrap();
        let mut block: [u8; BLOCK] = sessions[1].data.concat().try_into().unwrap();
        assert_eq!(colors(&block), Some(p.colors));
        assert_eq!(colors(&[0; BLOCK]), None);
        // Частина клавіш без кольору й без номера.
        let mut partial = [0; BLOCK];
        let (key, index) = layout()[1];
        let at = usize::from(index) * 4;
        partial[at..at + 4].copy_from_slice(&[index, 1, 2, 3]);
        let read = colors(&partial).unwrap();
        let lit: Vec<_> = read.iter().filter(|c| c.color != [0; 3]).collect();
        assert_eq!((read.len(), lit.len(), lit[0].key), (80, 1, key));
        block.rotate_right(4);
        assert_eq!(colors(&block), None);
    }

    #[test]
    fn battery_from_a_reply() {
        let mut reply = battery_request();
        assert_eq!(battery(&reply), None);
        reply[3] = 73;
        assert_eq!(battery(&reply), Some(73));
        reply[3] = 130;
        assert_eq!(battery(&reply), Some(100));
        reply[0] = 0x05;
        assert_eq!(battery(&reply), None);
    }
}
