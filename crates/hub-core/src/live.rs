//! Жива підсвітка: кадри малює програма, у пам'ять клавіатури нічого не пишеться.

use crate::KeyColor;
use serde::{Deserialize, Serialize};

/// Скільки смуг звуку розрізняємо: стільки й стовпчиків на клавіатурі.
pub const BANDS: usize = 16;

/// Колір кожної клавіші.
pub type Frame = Vec<KeyColor>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveMode {
    /// Світить те, що збережено в клавіатурі.
    Off,
    Music,
    Animation,
}

/// Кольори стовпчиків під музику.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Traffic,
    Rainbow,
    Gradient,
    Cycle,
    Color([u8; 3]),
    /// Уся клавіатура дихає в такт гучності.
    Pulse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SchemeName {
    Traffic,
    Rainbow,
    Gradient,
    Cycle,
    Color,
    Pulse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Animation {
    Wave,
    Breathe,
    Ripple,
    Rain,
    Stars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Live {
    pub mode: LiveMode,
    pub scheme: SchemeName,
    pub animation: Animation,
    /// Для одноколірних стовпчиків та анімацій.
    pub color: [u8; 3],
    /// Від 1 до 5.
    pub brightness: u8,
    pub speed: u8,
    pub sensitivity: u8,
    /// Гасити клавіші, поки комп'ютер заблоковано.
    pub dark_locked: bool,
    /// Гасити клавіші разом із монітором.
    pub dark_display: bool,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            mode: LiveMode::Off,
            scheme: SchemeName::Rainbow,
            animation: Animation::Wave,
            color: [0, 160, 255],
            brightness: 5,
            speed: 3,
            sensitivity: 3,
            dark_locked: false,
            dark_display: false,
        }
    }
}

impl Live {
    pub fn tidy(&mut self) {
        for v in [&mut self.brightness, &mut self.speed, &mut self.sensitivity] {
            *v = (*v).clamp(1, 5);
        }
    }

    pub fn scheme(&self) -> Scheme {
        match self.scheme {
            SchemeName::Traffic => Scheme::Traffic,
            SchemeName::Rainbow => Scheme::Rainbow,
            SchemeName::Gradient => Scheme::Gradient,
            SchemeName::Cycle => Scheme::Cycle,
            SchemeName::Color => Scheme::Color(self.color),
            SchemeName::Pulse => Scheme::Pulse,
        }
    }
}
