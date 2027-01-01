//! Справжні навушники: спарені пристрої Windows, канал RFCOMM через Winsock, події під'єднання.

use crate::audio::{Audio, Paired};
use crate::device::{Port, Transport};
use hub_core::ErrorCode;
use std::sync::Once;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Networking::WinSock::*;
use windows::core::GUID;

/// Служби OPPO за порядком (docs/PROTOCOLS.md). Канал за ними знаходить сама Windows через SDP.
const SERVICES: [GUID; 2] = [
    GUID::from_u128(0x0000079A_D102_11E1_9B23_00025B00A5A5),
    GUID::from_u128(0x00001107_D102_11E1_9B23_00025B00A5A5),
];
const RECEIVE_MS: u32 = 50;
/// Після ввімкнення радіо драйверам потрібен час.
const RADIO_PAUSE: Duration = Duration::from_secs(2);
const CONNECT_TIME: Duration = Duration::from_secs(20);
const CONNECT_AGAIN: Duration = Duration::from_secs(6);
const DISCONNECT_TIME: Duration = Duration::from_secs(8);

pub struct RfcommPort;

impl Port for RfcommPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        if !radio_on() {
            return Err(ErrorCode::BluetoothOff);
        }
        // До непід'єднаних не стукаємо: спроба триває довго й будить радіо даремно.
        let address = enco(true).ok_or(ErrorCode::NotFound)?.address;
        let mut last = ErrorCode::Io;
        for service in SERVICES {
            match connect_to(address, service) {
                Ok(link) => return Ok(Box::new(link)),
                // Такої служби немає: пробуємо наступну.
                Err(WSAEADDRNOTAVAIL) => {}
                Err(WSAECONNREFUSED | WSAEADDRINUSE | WSAEACCES) => last = ErrorCode::ChannelBusy,
                Err(WSAETIMEDOUT | WSAEHOSTDOWN | WSAEHOSTUNREACH | WSAENETUNREACH) => {
                    // Windows ще вважає їх під'єднаними: це збій зв'язку, а не відсутність.
                    return Err(match enco(true) {
                        Some(_) => ErrorCode::Timeout,
                        None => ErrorCode::NotFound,
                    });
                }
                Err(_) => {}
            }
        }
        Err(last)
    }

    fn connect(&self) -> Result<(), ErrorCode> {
        if !radio_on() {
            turn_radio_on()?;
            sleep(RADIO_PAUSE);
        }
        let device = enco(false).ok_or(ErrorCode::NotFound)?;
        let audio = Audio::new().map_err(windows_error)?;
        let start = Instant::now();
        let mut asked: Option<Instant> = None;
        while !audio.is_connected(&device).map_err(windows_error)? {
            if start.elapsed() > CONNECT_TIME {
                return Err(ErrorCode::Timeout);
            }
            if asked.is_none_or(|at| at.elapsed() > CONNECT_AGAIN) {
                audio.request_connect(&device).map_err(windows_error)?;
                asked = Some(Instant::now());
            }
            sleep(Duration::from_millis(500));
        }
        // Windows зазвичай і сама перемикає вихід, тож невдача тут не скасовує під'єднання.
        let _ = audio.make_default(&device);
        Ok(())
    }

    /// Bluetooth лишається ввімкненим: ним можуть працювати інші пристрої.
    fn disconnect(&self) -> Result<(), ErrorCode> {
        let Some(device) = enco(true) else {
            return Ok(());
        };
        let audio = Audio::new().map_err(windows_error)?;
        audio.request_disconnect(&device).map_err(windows_error)?;
        let start = Instant::now();
        while audio.is_connected(&device).map_err(windows_error)? {
            if start.elapsed() > DISCONNECT_TIME {
                return Err(ErrorCode::Timeout);
            }
            sleep(Duration::from_millis(300));
        }
        Ok(())
    }

    fn has_sound(&self) -> Option<bool> {
        Audio::new().ok()?.is_default(&enco(true)?).ok()
    }

    fn lingers(&self) -> bool {
        enco(true).is_some_and(|device| {
            Audio::new().and_then(|audio| audio.is_connected(&device)) == Ok(false)
        })
    }

    fn take_sound(&self) -> Result<(), ErrorCode> {
        let device = enco(true).ok_or(ErrorCode::NotFound)?;
        let audio = Audio::new().map_err(windows_error)?;
        if audio.make_default(&device).map_err(windows_error)? {
            Ok(())
        } else {
            Err(ErrorCode::NotFound)
        }
    }
}

fn windows_error(_: windows::core::Error) -> ErrorCode {
    ErrorCode::Io
}

fn turn_radio_on() -> Result<(), ErrorCode> {
    let allowed = Radio::RequestAccessAsync()
        .and_then(|wait| wait.join())
        .map_err(windows_error)?;
    if allowed != RadioAccessStatus::Allowed {
        return Err(ErrorCode::BluetoothOff);
    }
    let radios = Radio::GetRadiosAsync()
        .and_then(|wait| wait.join())
        .map_err(windows_error)?;
    let ours = radios
        .into_iter()
        .find(|r| r.Kind() == Ok(RadioKind::Bluetooth))
        .ok_or(ErrorCode::BluetoothOff)?;
    let done = ours
        .SetStateAsync(RadioState::On)
        .and_then(|wait| wait.join())
        .map_err(windows_error)?;
    if done == RadioAccessStatus::Allowed {
        Ok(())
    } else {
        Err(ErrorCode::BluetoothOff)
    }
}

fn radio_on() -> bool {
    let params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };
    let mut radio = HANDLE::default();
    // SAFETY: обидва дескриптори, які повернула Windows, закриваємо тут же.
    unsafe {
        let Ok(find) = BluetoothFindFirstRadio(&params, &mut radio) else {
            return false;
        };
        let _ = CloseHandle(radio);
        let _ = BluetoothFindRadioClose(find);
    }
    true
}

/// Спарені навушники Enco: під'єднані зараз або будь-які.
fn enco(connected: bool) -> Option<Paired> {
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnConnected: true.into(),
        fReturnRemembered: (!connected).into(),
        fReturnAuthenticated: (!connected).into(),
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut found = None;
    // SAFETY: розміри структур задано, пошук закриваємо.
    unsafe {
        let find = BluetoothFindFirstDevice(&params, &mut info).ok()?;
        loop {
            let end = info
                .szName
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szName.len());
            let name = String::from_utf16_lossy(&info.szName[..end]);
            if name.to_lowercase().contains("enco") && (info.fConnected.as_bool() || !connected) {
                found = Some(Paired {
                    address: info.Address.Anonymous.ullLong,
                    name,
                });
            }
            if found.is_some() || BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    found
}

struct Rfcomm(SOCKET);

impl Drop for Rfcomm {
    fn drop(&mut self) {
        // SAFETY: сокет наш і закривається один раз.
        unsafe { closesocket(self.0) };
    }
}

fn connect_to(address: u64, service: GUID) -> Result<Rfcomm, WSA_ERROR> {
    static START: Once = Once::new();
    START.call_once(|| {
        let mut data = WSADATA::default();
        // SAFETY: звичайна ініціалізація Winsock, один раз на процес.
        unsafe { WSAStartup(0x0202, &mut data) };
    });
    let target = SOCKADDR_BTH {
        addressFamily: AF_BTH,
        btAddr: address,
        serviceClassId: service,
        port: 0,
    };
    // SAFETY: адреса живе довше за виклик, розмір відповідає структурі.
    unsafe {
        let socket = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32)
            .map_err(|_| WSAGetLastError())?;
        let link = Rfcomm(socket);
        let size = size_of::<SOCKADDR_BTH>() as i32;
        if connect(socket, (&raw const target).cast(), size) != 0 {
            return Err(WSAGetLastError());
        }
        // Без цієї межі читання могло б чекати вічно й тримати канал.
        if setsockopt(
            socket,
            SOL_SOCKET,
            SO_RCVTIMEO,
            Some(&RECEIVE_MS.to_ne_bytes()),
        ) != 0
        {
            return Err(WSAGetLastError());
        }
        Ok(link)
    }
}

impl Transport for Rfcomm {
    fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
        // SAFETY: сокет відкритий, доки живе `self`.
        let sent = unsafe { send(self.0, bytes, SEND_RECV_FLAGS(0)) };
        if sent == bytes.len() as i32 {
            Ok(())
        } else {
            Err(ErrorCode::Io)
        }
    }

    fn receive(&mut self) -> Result<Vec<u8>, ErrorCode> {
        let mut buffer = [0; 1024];
        // SAFETY: сокет відкритий, доки живе `self`.
        let (size, error) = unsafe {
            (
                recv(self.0, &mut buffer, SEND_RECV_FLAGS(0)),
                WSAGetLastError(),
            )
        };
        match size {
            1.. => Ok(buffer[..size as usize].to_vec()),
            0 => Err(ErrorCode::Io),
            _ if error == WSAETIMEDOUT => Ok(vec![]),
            _ => Err(ErrorCode::Io),
        }
    }
}

/// Повідомляє, коли Bluetooth-пристрій під'єднався або від'єднався, зокрема після перезапуску радіо.
/// Працює, доки живе.
pub struct Watcher(DeviceWatcher);

impl Watcher {
    pub fn start(
        changed: impl Fn() + Send + Sync + Clone + 'static,
    ) -> windows::core::Result<Self> {
        let connected = BluetoothConnectionStatus::Connected;
        let selector = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(connected)?;
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
        let on = changed.clone();
        watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            move |_, _| {
                on();
                Ok(())
            },
        ))?;
        let on = changed;
        watcher.Removed(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, _| {
                on();
                Ok(())
            }),
        )?;
        watcher.Updated(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, _| Ok(())),
        )?;
        watcher.Start()?;
        Ok(Self(watcher))
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}
