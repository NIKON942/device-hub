//! Дрібні звернення до Windows: реєстр, автозапуск, місцевий час, одна копія програми.

use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_NAME: PCWSTR = w!("Device Hub");
/// З цим ключем програма стартує в треї, без вікна.
pub const HIDDEN: &str = "--hidden";

/// Число з гілки поточного користувача.
pub fn registry_number(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    // SAFETY: буфер на 4 байти, RRF_RT_REG_DWORD не дає записати більше.
    let code = unsafe {
        let target = Some((&raw mut value).cast());
        RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            name,
            RRF_RT_REG_DWORD,
            None,
            target,
            Some(&mut size),
        )
    };
    code.is_ok().then_some(value)
}

fn run_command() -> windows::core::Result<String> {
    let exe = std::env::current_exe().map_err(|_| windows::core::Error::from(E_FAIL))?;
    Ok(format!("\"{}\" {HIDDEN}", exe.display()))
}

/// Увімкнено лише тоді, коли записано саме цю копію програми.
pub fn autostart() -> bool {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: розмір буфера передано в байтах.
    let code = unsafe {
        let target = Some(buffer.as_mut_ptr().cast());
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            RUN_NAME,
            RRF_RT_REG_SZ,
            None,
            target,
            Some(&mut size),
        )
    };
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    code.is_ok() && run_command().is_ok_and(|c| c == String::from_utf16_lossy(&buffer[..end]))
}

pub fn set_autostart(on: bool) -> windows::core::Result<()> {
    // SAFETY: рядок живе до кінця виклику, розмір у байтах разом із нулем у кінці.
    unsafe {
        if on {
            let text: Vec<u16> = run_command()?.encode_utf16().chain([0]).collect();
            let size = size_of_val(text.as_slice()) as u32;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                RUN_NAME,
                REG_SZ.0,
                Some(text.as_ptr().cast()),
                size,
            )
            .ok()
        } else {
            match RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME) {
                ERROR_FILE_NOT_FOUND => Ok(()),
                code => code.ok(),
            }
        }
    }
}

/// Години й хвилини місцевого часу.
pub fn local_time(unix: u64) -> Option<String> {
    // FILETIME рахує по 100 нс від 1601 року.
    let ticks = (unix + 11_644_473_600) * 10_000_000;
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut local, mut time) = (FILETIME::default(), SYSTEMTIME::default());
    // SAFETY: усі вказівники на місцеві змінні.
    unsafe {
        FileTimeToLocalFileTime(&utc, &mut local).ok()?;
        FileTimeToSystemTime(&local, &mut time).ok()?;
    }
    Some(format!("{:02}:{:02}", time.wHour, time.wMinute))
}

/// `false`, якщо така копія вже працює. М'ютекс живе до кінця процесу.
pub fn first_instance(name: &str) -> bool {
    // SAFETY: дескриптор навмисно не закриваємо: він і є ознакою запущеної програми.
    unsafe {
        let mutex = CreateMutexW(None, false, &HSTRING::from(format!(r"Local\{name}")));
        mutex.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Просить Windows не засинати самій, доки цей потік не скаже інакше. Налаштувань не змінює.
pub fn stay_awake(on: bool) {
    use windows::Win32::System::Power::*;
    let wanted = if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: виклик без вказівників.
    unsafe { SetThreadExecutionState(wanted) };
}

/// Стандартне вікно вибору файлу. `None` - власник передумав.
pub fn pick_program(owner: HWND) -> Option<String> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut path = [0u16; 1024];
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("*.exe; *.lnk; *.bat; *.cmd\0*.exe;*.lnk;*.bat;*.cmd\0*.*\0*.*\0"),
        lpstrFile: windows::core::PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        // Інакше вікно змінило б поточну папку програми, а від ярлика лишилася б ціль без параметрів.
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_NODEREFERENCELINKS,
        ..Default::default()
    };
    // SAFETY: буфер і рядки живуть до кінця виклику, довжину вказано.
    let picked = unsafe { GetOpenFileNameW(&mut ask) }.as_bool();
    let end = path.iter().position(|c| *c == 0)?;
    picked.then(|| String::from_utf16_lossy(&path[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_is_a_shifted_clock() {
        // Зсув поясу невідомий, але хвилини кратні 15 хвилинам зсуву.
        let text = local_time(0).unwrap();
        let minutes: u32 = text[3..].parse().unwrap();
        assert!(text.len() == 5 && minutes.is_multiple_of(15));
    }

    #[test]
    fn a_second_instance_is_noticed() {
        let name = format!("DeviceHubTest{}", std::process::id());
        assert!(first_instance(&name));
        assert!(!first_instance(&name));
    }
}
