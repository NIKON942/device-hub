//! Які звіти приймає HID-колекція. Питаємо Windows, самому пристрою при цьому нічого не йде: так
//! команду не отримає колекція, яка її не чекає.

use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::core::HSTRING;

/// Довжини звітів разом із байтом номера. Нуль - таких звітів немає.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lengths {
    pub input: u16,
    pub output: u16,
    pub feature: u16,
}

pub fn lengths(path: &str) -> Option<Lengths> {
    let mut caps = HIDP_CAPS::default();
    // SAFETY: рядок живе до кінця виклику, дескриптор і опис закриваємо тут самі. Без прав на читання
    // й запис Windows відкриває навіть клавіатуру, якою зараз користується.
    let good = unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let flags = FILE_FLAGS_AND_ATTRIBUTES(0);
        let path = HSTRING::from(path);
        let file = CreateFileW(&path, 0, share, None, OPEN_EXISTING, flags, None).ok()?;
        let mut data = PHIDP_PREPARSED_DATA::default();
        let read = HidD_GetPreparsedData(file, &mut data);
        let good = read && HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        if read {
            HidD_FreePreparsedData(data);
        }
        let _ = CloseHandle(file);
        good
    };
    good.then_some(Lengths {
        input: caps.InputReportByteLength,
        output: caps.OutputReportByteLength,
        feature: caps.FeatureReportByteLength,
    })
}
