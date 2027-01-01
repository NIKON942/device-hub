//! Клавіатури Logitech через HID++: лише назва, прошивка й заряд. Записів у крейті немає зовсім, як
//! немає і команд з'єднання з приймачем. K235 впізнаємо за назвою, яку вона дала приймачу: її ID у
//! джерелах не знайшлося.

mod device;
mod hid;
pub mod protocol;
mod sim;

pub use device::{Found, Keyboard, Link, Port};

use hub_core::DeviceId;
use hub_core::journal::Journal;
use hub_core::sim::SimHandle;

fn port(sim: Option<SimHandle>) -> Box<dyn Port> {
    match sim {
        Some(handle) => Box::new(sim::SimPort(handle)),
        None => Box::new(hid::HidPort),
    }
}

pub fn keyboard(journal: Journal, sim: Option<SimHandle>) -> Keyboard {
    Keyboard::new(port(sim), journal)
}

/// Які знайомі клавіатури зараз є. Сонну теж видно: назву пам'ятає приймач. `None` - приймач мовчить
/// або зайнятий, тож невідомо.
pub fn find(journal: &Journal) -> Option<Vec<DeviceId>> {
    let (all, whole) = device::paired(&*port(None), journal);
    if all.iter().any(|k| device::is_k235(&k.name)) {
        return Some(vec![DeviceId::K235]);
    }
    whole.then(Vec::new)
}

/// Для другої програми, яка може читати водночас із Device Hub: відповіді не мають сплутатися.
pub fn as_second_program() {
    protocol::set_second();
}

/// Усі клавіатури Logitech, знайомі й ні: назва та ID, без серійних номерів.
pub fn keyboards(journal: &Journal, sim: Option<SimHandle>) -> Vec<Found> {
    let port = port(sim);
    let (mut all, _) = device::paired(&*port, journal);
    all.extend(port.direct());
    all
}
