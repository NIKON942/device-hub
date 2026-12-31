//! Навушники OPPO Enco Air2 Pro. Записи перелічено в `protocol::Write`, інших у крейті немає.

mod audio;
mod bluetooth;
mod device;
pub mod protocol;
mod sim;

pub use bluetooth::Watcher;
pub use device::{Buds, Port, Transport};

use hub_core::journal::Journal;
use hub_core::sim::SimHandle;
use std::time::Duration;

/// Справжні навушники або їхня імітація.
pub fn buds(journal: Journal, sim: Option<SimHandle>) -> Buds {
    match sim {
        Some(handle) => Buds::new(Box::new(sim::SimPort::new(handle)), journal, Duration::ZERO),
        None => Buds::new(
            Box::new(bluetooth::RfcommPort),
            journal,
            Duration::from_millis(300),
        ),
    }
}
