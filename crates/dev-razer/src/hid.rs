//! Справжні пристрої через hidapi. Відкриваються лише на час однієї розмови.

use crate::device::{Port, Transport};
use crate::protocol::{REPORT_LEN, Report};
use crate::{BLUETOOTH_NAMES, PID, VID};
use hidapi::{HidApi, HidDevice};
use hub_core::bluetooth::{self, Nearby};
use hub_core::{DeviceId, ErrorCode};

pub struct HidPort;

impl Port for HidPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        let api = HidApi::new().map_err(|_| ErrorCode::Io)?;
        // Донгл має кілька колекцій, команди приймає лише ця.
        let info = api
            .device_list()
            .find(|d| {
                (d.vendor_id(), d.product_id()) == (VID, PID)
                    && d.interface_number() == 0
                    && (d.usage_page(), d.usage()) == (1, 2)
            })
            .ok_or(ErrorCode::NotFound)?;
        Ok(Box::new(Hid(info
            .open_device(&api)
            .map_err(|_| ErrorCode::Io)?)))
    }

    fn bluetooth(&self) -> Option<Nearby> {
        bluetooth::find(&BLUETOOTH_NAMES)
    }
}

/// Клавіатура. Які її колекції чекають звіт на 90 байтів, каже Windows: так робить і openrazer-win.
pub struct KeyboardPort(pub DeviceId);

/// Інтерфейс, який openrazer називає для Huntsman Mini.
const KEYBOARD_INTERFACE: i32 = 2;

impl Port for KeyboardPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        let api = HidApi::new().map_err(|_| ErrorCode::Io)?;
        let wanted = crate::usb(self.0);
        let all = || {
            api.device_list()
                .filter(|d| Some((d.vendor_id(), d.product_id())) == wanted)
        };
        if all().next().is_none() {
            return Err(ErrorCode::NotFound);
        }
        let takes = |d: &&hidapi::DeviceInfo| {
            let lengths = d.path().to_str().ok().and_then(hub_core::hid::lengths);
            lengths.is_some_and(|l| usize::from(l.feature) == REPORT_LEN + 1)
        };
        let info = all()
            .filter(takes)
            .min_by_key(|d| (d.interface_number() != KEYBOARD_INTERFACE, d.path()))
            .ok_or(ErrorCode::Io)?;
        Ok(Box::new(Hid(info
            .open_device(&api)
            .map_err(|_| ErrorCode::Io)?)))
    }
}

pub fn present(known: &[DeviceId]) -> Option<Vec<DeviceId>> {
    let api = HidApi::new().ok()?;
    let is_here = |id: &&DeviceId| {
        api.device_list()
            .any(|d| Some((d.vendor_id(), d.product_id())) == crate::usb(**id))
    };
    Some(known.iter().filter(is_here).copied().collect())
}

struct Hid(HidDevice);

impl Transport for Hid {
    fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
        // Windows чекає номер звіту першим байтом.
        let mut buffer = [0; REPORT_LEN + 1];
        buffer[1..].copy_from_slice(report);
        self.0
            .send_feature_report(&buffer)
            .map_err(|_| ErrorCode::Io)
    }

    fn receive(&mut self) -> Result<Report, ErrorCode> {
        let mut buffer = [0; REPORT_LEN + 1];
        let size = self
            .0
            .get_feature_report(&mut buffer)
            .map_err(|_| ErrorCode::Io)?;
        if size < buffer.len() {
            return Err(ErrorCode::BadReply);
        }
        let mut report = [0; REPORT_LEN];
        report.copy_from_slice(&buffer[1..]);
        Ok(report)
    }
}
