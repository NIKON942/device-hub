//! Власний ID пристрою: ним підписано стан, згоди, копії й кожну зміну.

use crate::DeviceKind;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Модель у своїй родині.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Model {
    /// VID і PID.
    Usb(u16, u16),
    /// Product id, який називають самі навушники.
    Product(u32),
    /// Назва, якою пристрій відповідає сам: USB ID цієї моделі в джерелах немає.
    Named(&'static str),
}

/// Моделі, відомі лише за назвою.
const NAMED: [&str; 1] = ["K235"];

/// Текстом - `mouse/1532:009C`. Друга така сама миша - `mouse/1532:009C#2`: мітка лише відрізняє
/// однакові пристрої й нічого не каже про серійний номер.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DeviceId {
    pub kind: DeviceKind,
    pub model: Model,
    /// 1 - перший або єдиний.
    pub number: u8,
}

impl DeviceId {
    pub const DEATHADDER: DeviceId = DeviceId::new(DeviceKind::Mouse, Model::Usb(0x1532, 0x009C));
    pub const ENCO: DeviceId = DeviceId::new(DeviceKind::Buds, Model::Product(0x0006_3810));
    pub const S75: DeviceId = DeviceId::new(DeviceKind::Keyboard, Model::Usb(0x0C45, 0x800A));
    pub const HUNTSMAN: DeviceId = DeviceId::new(DeviceKind::Keyboard, Model::Usb(0x1532, 0x0257));
    /// Та сама клавіатура з японською розкладкою.
    pub const HUNTSMAN_JP: DeviceId =
        DeviceId::new(DeviceKind::Keyboard, Model::Usb(0x1532, 0x0269));
    pub const K235: DeviceId = DeviceId::new(DeviceKind::Keyboard, Model::Named("K235"));

    pub const fn new(kind: DeviceKind, model: Model) -> Self {
        Self {
            kind,
            model,
            number: 1,
        }
    }

    /// Частина назви файла.
    pub fn file_name(self) -> String {
        self.to_string()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/", self.kind.id())?;
        match self.model {
            Model::Usb(vid, pid) => write!(f, "{vid:04X}:{pid:04X}")?,
            Model::Product(id) => write!(f, "{id:06X}")?,
            Model::Named(name) => f.write_str(name)?,
        }
        if self.number > 1 {
            write!(f, "#{}", self.number)?;
        }
        Ok(())
    }
}

impl FromStr for DeviceId {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let parse = || {
            let (kind, rest) = text.split_once('/')?;
            let (model, number) = match rest.split_once('#') {
                Some((model, number)) => (model, number.parse().ok()?),
                None => (rest, 1),
            };
            let model = match model.split_once(':') {
                Some((vid, pid)) => Model::Usb(
                    u16::from_str_radix(vid, 16).ok()?,
                    u16::from_str_radix(pid, 16).ok()?,
                ),
                None => match NAMED.into_iter().find(|n| *n == model) {
                    Some(name) => Model::Named(name),
                    None => Model::Product(u32::from_str_radix(model, 16).ok()?),
                },
            };
            let kind = DeviceKind::from_id(kind)?;
            let id = DeviceId {
                kind,
                model,
                number,
            };
            // Один пристрій - один запис: інакше згоди розійшлися б за двома ключами.
            (id.to_string() == text).then_some(id)
        };
        parse().ok_or_else(|| format!("bad device id: {text}"))
    }
}

impl TryFrom<String> for DeviceId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<DeviceId> for String {
    fn from(id: DeviceId) -> String {
        id.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_read_back_and_have_one_spelling() {
        let twin = DeviceId {
            number: 2,
            ..DeviceId::DEATHADDER
        };
        let all = [
            DeviceId::DEATHADDER,
            DeviceId::ENCO,
            DeviceId::S75,
            DeviceId::HUNTSMAN,
            DeviceId::K235,
            twin,
        ];
        let texts: Vec<String> = all.iter().map(ToString::to_string).collect();
        assert_eq!(
            texts,
            [
                "mouse/1532:009C",
                "buds/063810",
                "keyboard/0C45:800A",
                "keyboard/1532:0257",
                "keyboard/K235",
                "mouse/1532:009C#2"
            ]
        );
        for (id, text) in all.iter().zip(&texts) {
            assert_eq!(text.parse(), Ok(*id));
        }
        assert_eq!(twin.file_name(), "mouse-1532-009C-2");
        for bad in [
            "mouse",
            "mouse/1532:009c",
            "mouse/1532:009C#1",
            "mouse/1532:009C#0",
            "hat/1532:009C",
            "mouse/",
            "keyboard/K230",
        ] {
            assert!(bad.parse::<DeviceId>().is_err(), "{bad}");
        }
    }
}
