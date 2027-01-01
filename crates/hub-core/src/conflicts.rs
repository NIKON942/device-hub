//! Програми, що говорять із тими самими пристроями. Лише попереджаємо, ніколи не закриваємо.

use crate::catalog::Family;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conflict {
    /// Родина пристроїв, до яких звертається програма.
    pub family: Family,
    pub name: &'static str,
}

/// Початок назви процесу малими літерами, назва для людини, родина.
/// Вебсторінки (web-driver, open-aula) за процесом не впізнати: про них каже довідка.
const KNOWN: [(&str, &str, Family); 16] = [
    ("razer synapse", "Razer Synapse", Family::Razer),
    ("razerappengine", "Razer Synapse", Family::Razer),
    ("open-rzr", "open-rzr", Family::Razer),
    ("aula toolkit", "AULA Toolkit", Family::Aula),
    ("aula hub", "Aula Hub", Family::Aula),
    ("auladriver", "AULA Driver", Family::Aula),
    ("aula driver", "AULA Driver", Family::Aula),
    ("devicedriver", "AULA Driver", Family::Aula),
    ("oemdrv", "AULA Driver", Family::Aula),
    ("keyboarddriver", "AULA Driver", Family::Aula),
    ("enco-widget", "Enco Widget", Family::Oppo),
    ("logioptionsplus", "Logi Options+", Family::Logitech),
    ("lghub", "Logitech G HUB", Family::Logitech),
    ("setpoint", "Logitech SetPoint", Family::Logitech),
    ("solaar", "Solaar", Family::Logitech),
    ("quickbuds", "QuickBuds", Family::Oppo),
];

pub fn find<'a>(processes: impl IntoIterator<Item = &'a str>) -> Vec<Conflict> {
    let mut found: Vec<Conflict> = Vec::new();
    for process in processes {
        let process = process.to_lowercase();
        for (start, name, family) in KNOWN {
            if process.starts_with(start) && !found.iter().any(|c| c.name == name) {
                found.push(Conflict { family, name });
            }
        }
    }
    found.sort_by_key(|c| (c.family, c.name));
    found
}

/// Конфліктні програми, запущені зараз.
#[cfg(windows)]
pub fn running() -> Vec<Conflict> {
    let names = process_names();
    find(names.iter().map(String::as_str))
}

/// Чи запущено AutoHotkey. Пристроїв він не чіпає, але його скрипт може ловити те саме коліщатко.
#[cfg(windows)]
pub fn autohotkey() -> bool {
    process_names().iter().any(|name| is_autohotkey(name))
}

fn is_autohotkey(process: &str) -> bool {
    process.to_lowercase().starts_with("autohotkey")
}

#[cfg(windows)]
fn process_names() -> Vec<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut names = Vec::new();
    // SAFETY: знімок процесів закриваємо самі, розмір структури задано, як вимагає API.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let end = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            names.push(String::from_utf16_lossy(&entry.szExeFile[..end]));
            next = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_each_program_once() {
        let list = [
            "explorer.exe",
            "Razer Synapse 3.exe",
            "RazerAppEngine.exe",
            "AULA Toolkit.exe",
        ];
        let names: Vec<_> = find(list).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Razer Synapse", "AULA Toolkit"]);
        let logi = find(["lghub_agent.exe", "logioptionsplus_agent.exe"]);
        assert!(logi.len() == 2 && logi.iter().all(|c| c.family == Family::Logitech));
        assert!(find(["device-hub.exe", "Discord.exe", "AutoHotkey64.exe"]).is_empty());
        assert!(is_autohotkey("AutoHotkey64.exe") && !is_autohotkey("Discord.exe"));
    }
}
