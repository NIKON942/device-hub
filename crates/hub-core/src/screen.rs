//! Картинка або гіфка для екрана клавіатури, вже обрізана до його розміру.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::sync::Arc;

pub const WIDTH: usize = 135;
pub const HEIGHT: usize = 240;
/// Один кадр: по два байти на точку, RGB565, молодший першим.
pub const FRAME: usize = WIDTH * HEIGHT * 2;
/// 141 кадр, який дозволяють офіційні програми, зайшов би на заводські картинки (розбір 1.03).
pub const MAX_FRAMES: usize = 140;
/// Мілісекунди. Коротшу затримку прошивка сама замінює на 50, довша не вміщується в байт.
pub const DELAYS: std::ops::RangeInclusive<u16> = 32..=510;

#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    /// Затримка кожного кадру.
    pub delays: Vec<u16>,
    /// Усі кадри поспіль. В інтерфейсі - base64.
    #[serde(deserialize_with = "decode")]
    pub pixels: Arc<Vec<u8>>,
}

fn decode<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<Vec<u8>>, D::Error> {
    let text = String::deserialize(from)?;
    let bytes = BASE64_STANDARD.decode(text);
    bytes.map(Arc::new).map_err(serde::de::Error::custom)
}

/// Дев'ять мегабайтів точок у журналі нікому не потрібні.
impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Picture({} frames)", self.delays.len())
    }
}

impl Picture {
    pub fn is_good(&self) -> bool {
        (1..=MAX_FRAMES).contains(&self.delays.len())
            && self.delays.iter().all(|d| DELAYS.contains(d))
            && self.pixels.len() == self.delays.len() * FRAME
    }
}

/// Що програма записала на екран. Прочитати його клавіатура не дає.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub frames: u8,
    /// Секунди Unix.
    pub at: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_picture_is_good() {
        let picture = |frames: usize, delay, bytes| Picture {
            delays: vec![delay; frames],
            pixels: Arc::new(vec![0; bytes]),
        };
        assert!(picture(1, 32, FRAME).is_good());
        assert!(picture(140, 510, 140 * FRAME).is_good());
        for bad in [
            picture(0, 50, 0),
            picture(141, 50, 141 * FRAME),
            picture(1, 31, FRAME),
            picture(1, 511, FRAME),
            picture(2, 50, FRAME),
        ] {
            assert!(!bad.is_good(), "{bad:?}");
        }
        let sent: Picture = serde_json::from_str(r#"{"delays":[40],"pixels":"AQID"}"#).unwrap();
        assert_eq!(*sent.pixels, [1, 2, 3]);
    }
}
