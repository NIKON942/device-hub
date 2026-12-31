//! Миша Razer DeathAdder V2 X HyperSpeed. Поки лише читання: інших команд у крейті немає.

mod device;
mod hid;
pub mod protocol;
mod sim;

pub use device::{Mouse, Port, Transport};

use hub_core::journal::Journal;
use hub_core::sim::SimHandle;

pub const VID: u16 = 0x1532;
pub const PID: u16 = 0x009C;

/// Справжня миша або її імітація.
pub fn mouse(journal: Journal, sim: Option<SimHandle>) -> Mouse {
    match sim {
        Some(handle) => Mouse::new(
            Box::new(sim::SimPort(handle)),
            journal,
            std::time::Duration::ZERO,
        ),
        None => Mouse::new(Box::new(hid::HidPort), journal, protocol::REPLY_DELAY),
    }
}
