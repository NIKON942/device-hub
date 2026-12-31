//! Справжня клавіатура через hidapi. Відкривається лише на час одного читання чи запису.

use crate::device::{Cable, Port, Usb};
use crate::protocol::{Frame, Packet};
use crate::{CABLE, DONGLES};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use hub_core::{DeviceKind, ErrorCode, conflicts};
use std::time::{Duration, Instant};

/// Інтерфейси, на яких клавіатура й донгл приймають команди (`s75pro.ts`).
const CABLE_INTERFACE: i32 = 0;
const DONGLE_INTERFACE: i32 = 3;
const DONGLE_WAIT: Duration = Duration::from_millis(300);

pub struct HidPort;

fn id(d: &DeviceInfo) -> (u16, u16) {
    (d.vendor_id(), d.product_id())
}

fn api() -> Result<HidApi, ErrorCode> {
    HidApi::new().map_err(|_| ErrorCode::Io)
}

impl Port for HidPort {
    fn list(&self) -> Result<Vec<Usb>, ErrorCode> {
        let usb = |d: &DeviceInfo| Usb {
            id: id(d),
            release: d.release_number(),
        };
        Ok(api()?.device_list().map(usb).collect())
    }

    fn is_taken(&self) -> bool {
        conflicts::running()
            .iter()
            .any(|c| c.kind == DeviceKind::Keyboard)
    }

    fn cable(&self) -> Result<Box<dyn Cable>, ErrorCode> {
        let api = api()?;
        // Команди приймає та колекція, що має звіт на 64 байти. Перевіряємо читанням.
        api.device_list()
            .filter(|d| id(d) == CABLE && d.interface_number() == CABLE_INTERFACE)
            .filter_map(|d| d.open_device(&api).ok())
            .map(Hid)
            .find_map(|mut hid| {
                hid.receive()
                    .is_ok()
                    .then(|| Box::new(hid) as Box<dyn Cable>)
            })
            .ok_or(ErrorCode::Io)
    }

    fn ask_dongle(&self, frame: &Frame) -> Result<Option<Frame>, ErrorCode> {
        let api = api()?;
        let mut all: Vec<&DeviceInfo> = api
            .device_list()
            .filter(|d| DONGLES.contains(&id(d)) && d.interface_number() == DONGLE_INTERFACE)
            .collect();
        // Спершу колекції виробника.
        all.sort_by_key(|d| d.usage_page() < 0xFF00);
        let mut report = [0; 33];
        report[1..].copy_from_slice(frame);
        for info in all {
            // Колекція без такого звіту відхиляє його ще у Windows.
            let Ok(hid) = info.open_device(&api) else {
                continue;
            };
            if hid.write(&report).is_err() {
                continue;
            }
            if let Some(reply) = answer(&hid, frame) {
                return Ok(Some(reply));
            }
        }
        Ok(None)
    }
}

/// Перша відповідь саме на цю команду.
fn answer(hid: &HidDevice, frame: &Frame) -> Option<Frame> {
    let end = Instant::now() + DONGLE_WAIT;
    loop {
        let left = end.checked_duration_since(Instant::now())?;
        let mut buffer = [0; 33];
        let size = hid
            .read_timeout(&mut buffer, left.as_millis() as i32)
            .ok()?;
        let body = match size {
            32 => &buffer[..32],
            33 => &buffer[1..],
            _ => continue,
        };
        if body[..3] == frame[..3] {
            return body.try_into().ok();
        }
    }
}

struct Hid(HidDevice);

impl Cable for Hid {
    fn send(&mut self, packet: &Packet) -> Result<(), ErrorCode> {
        // Windows чекає номер звіту першим байтом.
        let mut buffer = [0; 65];
        buffer[1..].copy_from_slice(packet);
        self.0
            .send_feature_report(&buffer)
            .map_err(|_| ErrorCode::Io)
    }

    fn receive(&mut self) -> Result<Packet, ErrorCode> {
        let mut buffer = [0; 65];
        let size = self
            .0
            .get_feature_report(&mut buffer)
            .map_err(|_| ErrorCode::Io)?;
        if size < buffer.len() {
            return Err(ErrorCode::BadReply);
        }
        let mut packet = [0; 64];
        packet.copy_from_slice(&buffer[1..]);
        Ok(packet)
    }
}
