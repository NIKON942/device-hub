//! Підсвітка клавіатур Razer: те, що описано в openrazer для `razer_chroma_extended_matrix_*`.

use crate::{Glow, KeyColor};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChromaMode {
    Off,
    Static,
    Breathing,
    Spectrum,
    Wave,
    Reactive,
    Starlight,
}

impl ChromaMode {
    pub const ALL: [ChromaMode; 7] = [
        ChromaMode::Off,
        ChromaMode::Static,
        ChromaMode::Breathing,
        ChromaMode::Spectrum,
        ChromaMode::Wave,
        ChromaMode::Reactive,
        ChromaMode::Starlight,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ChromaMode::Off => "off",
            ChromaMode::Static => "static",
            ChromaMode::Breathing => "breathing",
            ChromaMode::Spectrum => "spectrum",
            ChromaMode::Wave => "wave",
            ChromaMode::Reactive => "reactive",
            ChromaMode::Starlight => "starlight",
        }
    }

    /// Скільки власних кольорів приймає ефект. Нуль там, де можна й більше, - випадкові.
    fn colors(self) -> RangeInclusive<usize> {
        match self {
            ChromaMode::Off | ChromaMode::Spectrum | ChromaMode::Wave => 0..=0,
            ChromaMode::Static | ChromaMode::Reactive => 1..=1,
            ChromaMode::Breathing | ChromaMode::Starlight => 0..=2,
        }
    }

    fn speeds(self) -> RangeInclusive<u8> {
        match self {
            ChromaMode::Reactive => 1..=4,
            ChromaMode::Starlight => 1..=3,
            _ => 0..=0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChromaEffect {
    pub mode: ChromaMode,
    pub colors: Vec<[u8; 3]>,
    /// Лише для `reactive` і `starlight`, в інших нуль.
    pub speed: u8,
    /// Лише для хвилі: 0 або 1.
    pub direction: u8,
}

impl ChromaEffect {
    pub fn is_good(&self) -> bool {
        let last = u8::from(self.mode == ChromaMode::Wave);
        self.mode.colors().contains(&self.colors.len())
            && self.mode.speeds().contains(&self.speed)
            && self.direction <= last
    }
}

/// Яскравість і режим гри клавіатура віддає сама. Ефекту й кольорів прочитати не можна, тож там лише
/// останнє, що записала програма: на клавіатурі їх могли змінити клавішами Fn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChromaDetails {
    pub brightness: Option<u8>,
    pub game_mode: Option<bool>,
    pub effect: Option<ChromaEffect>,
    pub paint: Option<Vec<KeyColor>>,
    /// Що з двох записано останнім. `None` - нічого або запис обірвався.
    pub glow: Option<Glow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_take_only_what_they_use() {
        let effect = |mode, colors: usize, speed, direction| ChromaEffect {
            mode,
            colors: vec![[1, 2, 3]; colors],
            speed,
            direction,
        };
        for good in [
            effect(ChromaMode::Off, 0, 0, 0),
            effect(ChromaMode::Static, 1, 0, 0),
            effect(ChromaMode::Breathing, 2, 0, 0),
            effect(ChromaMode::Wave, 0, 0, 1),
            effect(ChromaMode::Reactive, 1, 4, 0),
            effect(ChromaMode::Starlight, 0, 3, 0),
        ] {
            assert!(good.is_good(), "{good:?}");
        }
        for bad in [
            effect(ChromaMode::Off, 1, 0, 0),
            effect(ChromaMode::Static, 0, 0, 0),
            effect(ChromaMode::Breathing, 3, 0, 0),
            effect(ChromaMode::Wave, 0, 0, 2),
            effect(ChromaMode::Spectrum, 0, 1, 0),
            effect(ChromaMode::Reactive, 1, 0, 0),
            effect(ChromaMode::Starlight, 1, 4, 0),
        ] {
            assert!(!bad.is_good(), "{bad:?}");
        }
    }
}
