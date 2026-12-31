//! Клавіатура AULA S75 Pro. Поки лише пошук у списку USB: клавіатурі не надсилається нічого.

use hidapi::HidApi;
use hub_core::sim::{Scenario, SimHandle};
use hub_core::worker::Device;
use hub_core::{Connection, Details, DeviceKind, ErrorCode, KeyboardDetails, Reading};

/// VID, PID.
const CABLE: (u16, u16) = (0x0C45, 0x800A);
/// Донгл спільний для багатьох клавіатур. Другий ID - з AULA Toolkit (`s75pro.ts`).
const DONGLES: [(u16, u16); 2] = [(0x05AC, 0x024F), (0x0C45, 0xFEFE)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usb {
    pub id: (u16, u16),
    /// REV із Windows, двійково-десяткове: `0x0110` - прошивка 1.10.
    pub release: u16,
}

pub type Scan = Box<dyn Fn() -> Result<Vec<Usb>, ErrorCode> + Send>;

pub struct Keyboard {
    scan: Scan,
    /// Цю клавіатуру вже бачили через кабель.
    seen: bool,
}

pub fn keyboard(seen: bool, sim: Option<SimHandle>) -> Keyboard {
    let scan: Scan = match sim {
        Some(handle) => Box::new(move || simulated(handle.get())),
        None => Box::new(usb_devices),
    };
    Keyboard { scan, seen }
}

fn usb_devices() -> Result<Vec<Usb>, ErrorCode> {
    let api = HidApi::new().map_err(|_| ErrorCode::Io)?;
    let usb = |d: &hidapi::DeviceInfo| Usb {
        id: (d.vendor_id(), d.product_id()),
        release: d.release_number(),
    };
    Ok(api.device_list().map(usb).collect())
}

fn simulated(scenario: Scenario) -> Result<Vec<Usb>, ErrorCode> {
    match scenario {
        Scenario::Absent => Ok(vec![]),
        Scenario::Asleep => Err(ErrorCode::Asleep),
        Scenario::Busy => Err(ErrorCode::Conflict),
        Scenario::Ready | Scenario::Low | Scenario::Refusing => Ok(vec![Usb {
            id: CABLE,
            release: 0x0110,
        }]),
    }
}

fn firmware(release: u16) -> String {
    format!("{:x}.{:02x}", release >> 8, release & 0xFF)
}

impl Device for Keyboard {
    fn kind(&self) -> DeviceKind {
        DeviceKind::Keyboard
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        let all = (self.scan)()?;
        let cable = all.iter().find(|d| d.id == CABLE);
        let dongle = || all.iter().find(|d| DONGLES.contains(&d.id));
        let (found, connection) = match cable {
            Some(d) => (d, Connection::Cable),
            None => (dongle().ok_or(ErrorCode::NotFound)?, Connection::Dongle),
        };
        self.seen |= connection == Connection::Cable;
        Ok(Reading {
            connection,
            model: "AULA S75 Pro".into(),
            id: format!("{:04X}:{:04X}", found.id.0, found.id.1),
            // REV донгла - це прошивка донгла, а не клавіатури.
            firmware: (connection == Connection::Cable).then(|| firmware(found.release)),
            battery: vec![],
            details: Details::Keyboard(KeyboardDetails {
                confirmed: self.seen,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(devices: Vec<Usb>, seen: bool) -> Keyboard {
        Keyboard {
            scan: Box::new(move || Ok(devices.clone())),
            seen,
        }
    }

    fn confirmed(r: &Reading) -> bool {
        matches!(&r.details, Details::Keyboard(k) if k.confirmed)
    }

    const OTHER: Usb = Usb {
        id: (0x1532, 0x009C),
        release: 0x0200,
    };
    const DONGLE: Usb = Usb {
        id: DONGLES[0],
        release: 0x0101,
    };

    #[test]
    fn cable_wins_and_gives_the_firmware() {
        let cable = Usb {
            id: CABLE,
            release: 0x0110,
        };
        let r = with(vec![OTHER, DONGLE, cable], false).read().unwrap();
        assert_eq!(
            (r.connection, r.firmware.as_deref()),
            (Connection::Cable, Some("1.10"))
        );
        assert_eq!(r.id, "0C45:800A");
        assert!(confirmed(&r));
    }

    #[test]
    fn a_shared_dongle_is_not_trusted_until_the_cable_was_seen() {
        let r = with(vec![DONGLE], false).read().unwrap();
        assert_eq!(
            (r.connection, r.firmware.as_deref()),
            (Connection::Dongle, None)
        );
        assert!(!confirmed(&r));
        assert!(confirmed(&with(vec![DONGLE], true).read().unwrap()));
    }

    #[test]
    fn nothing_found() {
        assert_eq!(with(vec![OTHER], true).read(), Err(ErrorCode::NotFound));
        assert_eq!(
            keyboard(true, Some(SimHandle::new(Scenario::Absent))).read(),
            Err(ErrorCode::NotFound)
        );
    }
}
