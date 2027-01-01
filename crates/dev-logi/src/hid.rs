//! Справжні приймачі через hidapi. Відкриваються лише на час однієї розмови.

use crate::device::{Found, Link, Port};
use crate::protocol::{LONG_LEN, SHORT_LEN};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use hub_core::ErrorCode;

const LOGITECH: u16 = 0x046D;
/// Приймачі з `vendor/solaar/lib/logitech_receiver/base_usb.py`: ID, інтерфейс HID++, місць.
/// Решту, зокрема Bolt і Lightspeed, не чіпаємо.
const RECEIVERS: [(u16, i32, u8); 15] = [
    (0xC52B, 2, 6),
    (0xC532, 2, 6),
    (0xC52F, 1, 1),
    (0xC518, 1, 1),
    (0xC51A, 1, 1),
    (0xC51B, 1, 1),
    (0xC521, 1, 1),
    (0xC525, 1, 1),
    (0xC526, 1, 1),
    (0xC52E, 1, 1),
    (0xC531, 1, 1),
    (0xC534, 1, 2),
    (0xC535, 1, 1),
    (0xC537, 1, 1),
    (0xC542, 1, 1),
];
/// Сторінки виробника: на них HID++.
const VENDOR_PAGE: u16 = 0xFF00;
/// Скільки чекати на звіт з однієї колекції, мс.
const TURN: i32 = 5;

pub struct HidPort;

impl Port for HidPort {
    fn receivers(&self) -> Result<Vec<Box<dyn Link>>, ErrorCode> {
        let api = HidApi::new().map_err(|_| ErrorCode::Io)?;
        type Opened = Result<Box<dyn Link>, ErrorCode>;
        let open = |&(product, interface, slots): &(u16, i32, u8)| -> Option<Opened> {
            let mine = |length: usize| {
                api.device_list().find(|d| {
                    d.vendor_id() == LOGITECH
                        && d.product_id() == product
                        && d.interface_number() == interface
                        && d.usage_page() >= VENDOR_PAGE
                        && carries(d, length)
                })
            };
            // Короткі й довгі звіти Windows розводить по різних колекціях.
            let (short, long) = (mine(SHORT_LEN)?, mine(LONG_LEN)?);
            let opened = (short.open_device(&api), long.open_device(&api));
            Some(match opened {
                (Ok(short), Ok(long)) => Ok(Box::new(Hid { slots, short, long })),
                _ => Err(ErrorCode::Io),
            })
        };
        RECEIVERS.iter().filter_map(open).collect()
    }

    fn direct(&self) -> Vec<Found> {
        let Ok(api) = HidApi::new() else {
            return vec![];
        };
        let mut all: Vec<Found> = api
            .device_list()
            .filter(|d| {
                d.vendor_id() == LOGITECH
                    && (d.usage_page(), d.usage()) == (1, 6)
                    && !RECEIVERS.iter().any(|r| r.0 == d.product_id())
            })
            .map(|d| Found {
                name: d.product_string().unwrap_or_default().trim().to_string(),
                id: format!("{LOGITECH:04X}:{:04X}", d.product_id()),
            })
            .collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all.dedup();
        all
    }
}

fn carries(d: &DeviceInfo, length: usize) -> bool {
    let lengths = d.path().to_str().ok().and_then(hub_core::hid::lengths);
    lengths.is_some_and(|l| usize::from(l.input) == length && usize::from(l.output) == length)
}

struct Hid {
    slots: u8,
    short: HidDevice,
    long: HidDevice,
}

impl Link for Hid {
    fn slots(&self) -> u8 {
        self.slots
    }

    fn send(&mut self, report: &[u8]) -> Result<(), ErrorCode> {
        self.short.write(report).map_err(|_| ErrorCode::Io)?;
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, ErrorCode> {
        for device in [&self.short, &self.long] {
            let mut buffer = [0; LONG_LEN];
            let size = device
                .read_timeout(&mut buffer, TURN)
                .map_err(|_| ErrorCode::Io)?;
            if size > 0 {
                return Ok(Some(buffer[..size].to_vec()));
            }
        }
        Ok(None)
    }
}
