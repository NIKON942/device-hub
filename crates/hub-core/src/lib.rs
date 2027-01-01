//! Спільне ядро: модель пристроїв, журнал обміну, потоки пристроїв, налаштування, переклади.
//! Про конкретні протоколи тут нічого немає, вони у крейтах `dev-*`.

pub mod battery;
pub mod bluetooth;
pub mod catalog;
pub mod change;
pub mod chroma;
pub mod conflicts;
#[cfg(windows)]
pub mod hid;
pub mod i18n;
pub mod id;
pub mod journal;
pub mod library;
pub mod live;
pub mod macros;
pub mod model;
pub mod originals;
pub mod screen;
pub mod settings;
pub mod sim;
pub mod themes;
pub mod worker;

pub use change::{Change, WriteKind};
pub use chroma::{ChromaDetails, ChromaEffect, ChromaMode};
pub use id::{DeviceId, Model};
pub use macros::{Macro, MacroStep};
pub use model::*;
pub use screen::Picture;

/// Секунди від початку епохи Unix.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
