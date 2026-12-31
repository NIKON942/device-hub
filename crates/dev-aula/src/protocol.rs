//! Кодування команд S75 Pro. Лише байти, без введення-виведення.
//!
//! Кабель: пакети по 64 байти. Керівна команда - `04 <op>`, кількість пакетів даних у байтах 8-9,
//! дані закінчуються на `AA 55`. Донгл: кадри по 32 байти, останній - сума попередніх.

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

pub fn battery_request() -> Frame {
    let mut f = [0; 32];
    (f[0], f[1]) = (BATTERY, 0x01);
    f[31] = f[..31].iter().fold(0, |sum: u8, b| sum.wrapping_add(*b));
    f
}

/// Відсотки з відповіді донгла. `None`, якщо це відповідь на інше або заряд ще невідомий.
pub fn battery(reply: &Frame) -> Option<u8> {
    let known = reply[..3] == battery_request()[..3] && reply[3] != 0;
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
