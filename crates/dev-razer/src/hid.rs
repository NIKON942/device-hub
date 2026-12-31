//! Справжня миша через hidapi. Відкривається лише на час одного читання.

use crate::device::{Port, Transport};
use crate::protocol::{REPORT_LEN, Report};
use crate::{BLUETOOTH_NAMES, PID, VID};
use hidapi::{HidApi, HidDevice};
use hub_core::ErrorCode;
use hub_core::bluetooth::{self, Nearby};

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
