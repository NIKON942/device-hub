//! Клавіатура AULA S75 Pro. Протокол перенесено з AULA Toolkit (`aula04.ts`, `aula04Driver.ts`).
//!
//! Записи налаштувань перелічено в `protocol::Write`, окремо є лише екран (`screen_header`). Записуємо
//! через кабель і донгл. Через Bluetooth клавіатура налаштувань не приймає, відомий лише заряд.

mod copy;
mod device;
mod hid;
pub mod live;
pub mod protocol;
mod sim;
#[cfg(test)]
mod tests;

pub use device::{Answered, Cable, Keyboard, Port, Radio, Screen, Usb};

use hub_core::DeviceId;
use hub_core::journal::Journal;
use hub_core::sim::SimHandle;
use std::path::Path;

/// VID, PID.
pub const CABLE: (u16, u16) = (0x0C45, 0x800A);
/// Донгл спільний для багатьох клавіатур. Другий ID - з AULA Toolkit (`s75pro.ts`).
pub const DONGLES: [(u16, u16); 2] = [(0x05AC, 0x024F), (0x0C45, 0xFEFE)];

/// Частина назви, під якою клавіатуру бачить Bluetooth (`s75pro.ts`).
pub const BLUETOOTH_NAMES: [&str; 1] = ["S75"];

/// Справжня клавіатура або її імітація. `seen` - цю клавіатуру вже бачили через кабель. У `folder`
/// лежить копія останнього записаного; без папки записувати не можна.
pub fn keyboard(
    journal: Journal,
    seen: bool,
    folder: Option<&Path>,
    sim: Option<SimHandle>,
) -> Keyboard {
    let (port, pace): (Box<dyn Port>, _) = match sim {
        Some(handle) => (Box::new(sim::SimPort::new(handle)), device::Pace::NONE),
        None => (Box::new(hid::HidPort), device::Pace::REAL),
    };
    Keyboard::new(
        port,
        journal,
        seen,
        copy::Copy::new(folder, DeviceId::S75),
        pace,
    )
}
