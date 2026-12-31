//! Макрос клавіатури: кроки одного проходу й кількість повторів. Повтори програма розгортає в
//! самому записі, бо поле повторів у клавіатурі джерела описують по-різному.

use crate::change::FN_KEY;
use serde::{Deserialize, Serialize};

/// Стільки місць у таблиці клавіатури.
pub const MAX_MACROS: usize = 100;
/// Довжина таблиці, заголовка макросу й одного кроку в пам'яті клавіатури, байти.
pub const TABLE: usize = 400;
pub const HEAD: usize = 8;
pub const STEP: usize = 4;
/// Таблиця разом із макросами. Наступний пакет стер би в клавіатурі шар Fn.
pub const MACRO_MEMORY: usize = 3008;
/// Менших пауз прошивка не розрізняє (AULA Toolkit).
pub const MIN_PAUSE: u16 = 10;
pub const MAX_REPEAT: u16 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum MacroStep {
    /// HID usage клавіші. Модифікатор - теж звичайна клавіша, `E0`-`E7`.
    Down {
        key: u8,
    },
    Up {
        key: u8,
    },
    /// 1 - ліва, 2 - права, 4 - середня.
    Press {
        button: u8,
    },
    Release {
        button: u8,
    },
    Pause {
        ms: u16,
    },
    /// Крок, якого програма не розуміє: лише повертається на місце.
    Other {
        raw: [u8; 4],
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Macro {
    /// Назва живе лише в програмі, клавіатура її не зберігає.
    #[serde(default)]
    pub name: String,
    pub steps: Vec<MacroStep>,
    #[serde(default = "once")]
    pub repeat: u16,
}

fn once() -> u16 {
    1
}

impl Macro {
    /// Кроки так, як вони лягають у пам'ять. `None` - розгорнуте туди не вміститься.
    pub fn played(&self) -> Option<Vec<MacroStep>> {
        let all = self.steps.len().checked_mul(self.repeat.into())?;
        (all * STEP <= MACRO_MEMORY).then(|| self.steps.repeat(self.repeat.into()))
    }

    /// Чи можна його записати як новий: кожну клавішу, яку натиснуто, також і відпущено. Інакше вона
    /// лишилася б натиснутою, коли макрос скінчився.
    pub fn is_sound(&self) -> bool {
        let mut held: Vec<(bool, u8)> = vec![];
        for step in &self.steps {
            let (down, what) = match *step {
                MacroStep::Down { key } if key != 0 && key != FN_KEY => (true, (false, key)),
                MacroStep::Up { key } => (false, (false, key)),
                MacroStep::Press {
                    button: button @ (1 | 2 | 4),
                } => (true, (true, button)),
                MacroStep::Release { button } => (false, (true, button)),
                MacroStep::Pause { ms } if ms >= MIN_PAUSE => continue,
                _ => return false,
            };
            match (down, held.iter().position(|h| *h == what)) {
                (true, None) => held.push(what),
                (false, Some(at)) => drop(held.remove(at)),
                _ => return false,
            }
        }
        held.is_empty()
    }
}

/// Скільки пам'яті займуть макроси разом із таблицею. `None` - розгорнутий макрос завеликий сам.
pub fn macro_bytes(all: &[Macro]) -> Option<usize> {
    all.iter().try_fold(TABLE, |sum, m| {
        let steps = m.played()?.len();
        Some(sum + if steps == 0 { 0 } else { HEAD + steps * STEP })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(steps: &[MacroStep]) -> bool {
        let steps = steps.to_vec();
        Macro {
            name: String::new(),
            steps,
            repeat: 1,
        }
        .is_sound()
    }

    #[test]
    fn every_press_is_released() {
        use MacroStep::*;
        assert!(sound(&[]));
        assert!(sound(&[
            Down { key: 0xE0 },
            Down { key: 6 },
            Up { key: 6 },
            Up { key: 0xE0 },
            Pause { ms: 10 },
            Press { button: 4 },
            Release { button: 4 },
        ]));
        for bad in [
            &[Down { key: 6 }][..],
            &[Up { key: 6 }],
            &[Down { key: 6 }, Down { key: 6 }, Up { key: 6 }],
            &[Down { key: 6 }, Release { button: 6 }],
            &[Down { key: FN_KEY }, Up { key: FN_KEY }],
            &[Down { key: 0 }, Up { key: 0 }],
            &[Press { button: 3 }, Release { button: 3 }],
            &[Pause { ms: 9 }],
            &[Other { raw: [1; 4] }],
        ] {
            assert!(!sound(bad), "{bad:?}");
        }
    }

    #[test]
    fn repeats_take_memory() {
        let one = |repeat| Macro {
            name: String::new(),
            steps: vec![MacroStep::Pause { ms: 10 }; 10],
            repeat,
        };
        assert_eq!(macro_bytes(&[]), Some(400));
        assert_eq!(macro_bytes(&[one(1), one(3)]), Some(400 + 48 + 128));
        assert_eq!(macro_bytes(&[one(0)]), Some(400));
        assert_eq!(macro_bytes(&[one(60000)]), None);
    }
}
