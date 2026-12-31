//! Справжня клавіатура через hidapi. Відкривається лише на час одного читання чи запису.

use crate::device::{Answered, Cable, Port, Radio, Screen, Usb};
use crate::protocol::{Frame, Packet, is_chunk_saved, is_echo};
use crate::{BLUETOOTH_NAMES, CABLE, DONGLES};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use hub_core::bluetooth::{self, Nearby};
use hub_core::{DeviceKind, ErrorCode, conflicts};
use std::time::{Duration, Instant};

/// Інтерфейси, на яких клавіатура й донгл приймають команди. На прошивці 1.10 у Windows кабелем
/// відповідає лише інтерфейс 3, сторінка `FF13`.
const CABLE_INTERFACE: i32 = 3;
const CABLE_PAGE: u16 = 0xFF13;
const DONGLE_INTERFACE: i32 = 3;
const SCREEN_INTERFACE: i32 = 2;
const SCREEN_PAGE: u16 = 0xFF68;
/// Довше чекати не можна: за дві секунди тиші клавіатура сама кидає запис.
const SCREEN_WAIT: Duration = Duration::from_millis(1500);
const READ_WAIT: Duration = Duration::from_millis(300);
/// Перший кадр блоку ще й стирає сторінку пам'яті, тож чекаємо довше, як web-driver.
const WRITE_WAIT: Duration = Duration::from_secs(1);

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

    fn cable(&self) -> Result<Box<dyn Cable + Send>, ErrorCode> {
        let api = api()?;
        // Команди приймає та колекція, що має звіт на 64 байти. Перевіряємо читанням.
        api.device_list()
            .filter(|d| {
                id(d) == CABLE
                    && d.interface_number() == CABLE_INTERFACE
                    && d.usage_page() == CABLE_PAGE
            })
            .filter_map(|d| d.open_device(&api).ok())
            .map(Hid)
            .find_map(|mut hid| {
                hid.receive()
                    .is_ok()
                    .then(|| Box::new(hid) as Box<dyn Cable + Send>)
            })
            .ok_or(ErrorCode::Io)
    }

    fn screen(&self) -> Result<Box<dyn Screen>, ErrorCode> {
        let api = api()?;
        // Без пробного запису, яким канал шукає AULA Toolkit: сторінка FF68 одна (web-driver).
        api.device_list()
            .filter(|d| {
                id(d) == CABLE
                    && d.interface_number() == SCREEN_INTERFACE
                    && d.usage_page() == SCREEN_PAGE
            })
            .find_map(|d| d.open_device(&api).ok())
            .map(|hid| Box::new(Panel(hid)) as Box<dyn Screen>)
            .ok_or(ErrorCode::NotSupported)
    }

    fn radio(&self, request: &Frame) -> Result<Option<Answered>, ErrorCode> {
        let api = api()?;
        let mut all: Vec<&DeviceInfo> = api
            .device_list()
            .filter(|d| DONGLES.contains(&id(d)) && d.interface_number() == DONGLE_INTERFACE)
            .collect();
        // Спершу колекції виробника.
        all.sort_by_key(|d| d.usage_page() < 0xFF00);
        for info in all {
            let Ok(hid) = info.open_device(&api) else {
                continue;
            };
            // Колекція без такого звіту відхиляє його ще у Windows.
            if let Ok(Some(reply)) = transfer(&hid, request, READ_WAIT) {
                return Ok(Some((Box::new(Dongle(hid)), reply)));
            }
        }
        Ok(None)
    }

    fn bluetooth(&self) -> Option<Nearby> {
        bluetooth::find(&BLUETOOTH_NAMES)
    }
}

struct Panel(HidDevice);

impl Screen for Panel {
    fn send(&mut self, chunk: &[u8]) -> Result<Vec<u8>, ErrorCode> {
        let mut answer = [0; 65];
        // Старі відповіді, щоб не сплутати їх із новою.
        while matches!(self.0.read_timeout(&mut answer, 0), Ok(n) if n > 0) {}
        let mut report = vec![0; chunk.len() + 1];
        report[1..].copy_from_slice(chunk);
        if self.0.write(&report).map_err(|_| ErrorCode::Io)? < report.len() {
            return Err(ErrorCode::Io);
        }
        let end = Instant::now() + SCREEN_WAIT;
        loop {
            let left = end.saturating_duration_since(Instant::now()).as_millis() as i32;
            match self.0.read_timeout(&mut answer, left) {
                Ok(0) => return Err(ErrorCode::Timeout),
                Ok(n) if is_chunk_saved(&answer[..n]) => return Ok(answer[..n].to_vec()),
                // Чужий звіт: далі чекаємо свого.
                Ok(_) => {}
                Err(_) => return Err(ErrorCode::Io),
            }
        }
    }
}

struct Dongle(HidDevice);

impl Radio for Dongle {
    fn ask(&mut self, frame: &Frame) -> Result<Option<Frame>, ErrorCode> {
        transfer(&self.0, frame, WRITE_WAIT)
    }
}

fn transfer(hid: &HidDevice, frame: &Frame, wait: Duration) -> Result<Option<Frame>, ErrorCode> {
    let mut report = [0; 33];
    report[1..].copy_from_slice(frame);
    hid.write(&report).map_err(|_| ErrorCode::Io)?;
    Ok(answer(hid, frame, wait))
}

/// Перша відповідь саме на цю команду.
fn answer(hid: &HidDevice, frame: &Frame, wait: Duration) -> Option<Frame> {
    let end = Instant::now() + wait;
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
        let reply: Frame = body.try_into().ok()?;
        if is_echo(frame, &reply) {
            return Some(reply);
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
