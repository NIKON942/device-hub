//! Пристрої Razer: миша DeathAdder V2 X HyperSpeed і клавіатура Huntsman Mini. Записи перелічено в
//! `protocol::Write` і `chroma::Write`, інших у крейті немає.

pub mod chroma;
mod copy;
mod device;
mod hid;
mod keyboard;
pub mod protocol;
mod sim;

pub use device::{Mouse, Port, Transport};
pub use keyboard::Keyboard;

use hub_core::journal::Journal;
use hub_core::sim::SimHandle;
use hub_core::{DeviceId, id::Model};
use std::path::Path;

pub const VID: u16 = 0x1532;
pub const PID: u16 = 0x009C;
/// Частини назви в Bluetooth. Здогад за назвою моделі: у джерелах її немає, перевірити на миші.
pub const BLUETOOTH_NAMES: [&str; 2] = ["DeathAdder V2 X", "DA V2 X"];

/// Справжня миша або її імітація.
pub fn mouse(journal: Journal, sim: Option<SimHandle>) -> Mouse {
    match sim {
        Some(handle) => Mouse::new(
            Box::new(sim::SimPort::new(handle)),
            journal,
            std::time::Duration::ZERO,
        ),
        None => Mouse::new(Box::new(hid::HidPort), journal, protocol::REPLY_DELAY),
    }
}

/// Клавіатури Razer, які програма вміє читати. Mini Analog (`0282`) має інші команди.
pub const KEYBOARDS: [DeviceId; 2] = [DeviceId::HUNTSMAN, DeviceId::HUNTSMAN_JP];

/// Які з них зараз під'єднано. Питаємо Windows, самим пристроям нічого не йде. `None` - не
/// вдалося спитати.
pub fn find() -> Option<Vec<DeviceId>> {
    hid::present(&KEYBOARDS)
}

/// `folder` - де лежить копія останнього записаного: підсвітки клавіатура не віддає. Без папки
/// записати її не можна.
pub fn keyboard(
    device: DeviceId,
    journal: Journal,
    folder: Option<&Path>,
    sim: Option<SimHandle>,
) -> Keyboard {
    let (port, delay): (Box<dyn Port>, _) = match sim {
        Some(handle) => (
            Box::new(sim::KeyboardPort::new(handle)),
            std::time::Duration::ZERO,
        ),
        None => (Box::new(hid::KeyboardPort(device)), chroma::REPLY_DELAY),
    };
    Keyboard::new(
        device,
        port,
        journal,
        copy::Copy::new(folder, device),
        delay,
    )
}

/// `1532:0257` - ідентифікатор, який показує вікно.
fn usb(device: DeviceId) -> Option<(u16, u16)> {
    match device.model {
        Model::Usb(vendor, product) => Some((vendor, product)),
        _ => None,
    }
}
