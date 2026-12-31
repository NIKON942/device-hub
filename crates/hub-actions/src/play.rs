//! Дії, які виконує сама програма: макрос і запуск. Працюють, лише доки вона запущена.

use crate::hook::{OURS, send};
use hub_core::macros::{Macro, MacroStep};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Макрос, що відтворюється зараз. Коли значення зникає, відтворення спиняється.
pub struct Player {
    key: u8,
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl Player {
    pub fn start(key: u8, played: Macro) -> Self {
        let (stop, stopped) = channel();
        let join = std::thread::spawn(move || {
            run(&played, &stopped, |step| {
                if let Some(input) = input(step) {
                    send(&[input]);
                }
            });
        });
        Self {
            key,
            stop: Some(stop),
            join: Some(join),
        }
    }

    /// Чи ще триває саме цей макрос: повторне натискання його спиняє.
    pub fn is_playing(&self, key: u8) -> bool {
        self.key == key && self.join.as_ref().is_some_and(|j| !j.is_finished())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Зникнення відправника перериває й паузу.
        self.stop.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Після зупинки посередині відпускає все, що макрос устиг натиснути.
fn run(played: &Macro, stop: &Receiver<()>, mut act: impl FnMut(MacroStep)) {
    let mut held = vec![];
    'all: for _ in 0..played.repeat {
        for step in &played.steps {
            let wait = match *step {
                MacroStep::Pause { ms } => ms.into(),
                _ => 0,
            };
            if stop.recv_timeout(Duration::from_millis(wait)) != Err(RecvTimeoutError::Timeout) {
                break 'all;
            }
            match *step {
                MacroStep::Down { key } => held.push(MacroStep::Up { key }),
                MacroStep::Press { button } => held.push(MacroStep::Release { button }),
                up => held.retain(|h| *h != up),
            }
            act(*step);
        }
    }
    for up in held.into_iter().rev() {
        act(up);
    }
}

fn input(step: MacroStep) -> Option<INPUT> {
    Some(match step {
        MacroStep::Down { key } => keyboard(key, true)?,
        MacroStep::Up { key } => keyboard(key, false)?,
        MacroStep::Press { button } => mouse(button, true)?,
        MacroStep::Release { button } => mouse(button, false)?,
        MacroStep::Pause { .. } | MacroStep::Other { .. } => return None,
    })
}

fn keyboard(usage: u8, down: bool) -> Option<INPUT> {
    // Pause має особливий код із трьох байтів, тому її натискаємо за назвою.
    let (scan, extended) = if usage == 0x48 {
        (0, false)
    } else {
        scan_code(usage)?
    };
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if scan != 0 {
        flags |= KEYEVENTF_SCANCODE;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    Some(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: if scan == 0 { VK_PAUSE } else { VIRTUAL_KEY(0) },
                wScan: scan,
                dwFlags: flags,
                dwExtraInfo: OURS,
                ..Default::default()
            },
        },
    })
}

fn mouse(button: u8, down: bool) -> Option<INPUT> {
    let flags = match (button, down) {
        (1, true) => MOUSEEVENTF_LEFTDOWN,
        (1, false) => MOUSEEVENTF_LEFTUP,
        (2, true) => MOUSEEVENTF_RIGHTDOWN,
        (2, false) => MOUSEEVENTF_RIGHTUP,
        (4, true) => MOUSEEVENTF_MIDDLEDOWN,
        (4, false) => MOUSEEVENTF_MIDDLEUP,
        _ => return None,
    };
    Some(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                dwExtraInfo: OURS,
                ..Default::default()
            },
        },
    })
}

/// Код фізичної клавіші (набір 1) за HID usage і чи він розширений. Літера залежить від розкладки,
/// як і на справжній клавіатурі. F13-F24 немає навмисне: макрос запускав би сам себе.
fn scan_code(usage: u8) -> Option<(u16, bool)> {
    #[rustfmt::skip]
    const PLAIN: [u8; 54] = [
        0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, // A-M
        0x31, 0x18, 0x19, 0x10, 0x13, 0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C, // N-Z
        0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, // 1-0
        0x1C, 0x01, 0x0E, 0x0F, 0x39, 0x0C, 0x0D, 0x1A, 0x1B, 0x2B, 0x2B, // Enter - \
        0x27, 0x28, 0x29, 0x33, 0x34, 0x35, 0x3A, // ; - Caps Lock
    ];
    /// Num Lock, / * - + Enter, 1-9, 0, крапка.
    #[rustfmt::skip]
    const PAD: [u8; 17] = [
        0x45, 0x35, 0x37, 0x4A, 0x4E, 0x1C, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49,
        0x52, 0x53,
    ];
    /// Insert, Home, Page Up, Delete, End, Page Down, праворуч, ліворуч, униз, угору.
    const MOVE: [u8; 10] = [0x52, 0x47, 0x49, 0x53, 0x4F, 0x51, 0x4D, 0x4B, 0x50, 0x48];
    /// Ctrl, Shift, Alt, Win: ліві, потім праві.
    const HELD: [(u8, bool); 8] = [
        (0x1D, false),
        (0x2A, false),
        (0x38, false),
        (0x5B, true),
        (0x1D, true),
        (0x36, false),
        (0x38, true),
        (0x5C, true),
    ];
    let at = |from: u8| usize::from(usage - from);
    let (code, extended) = match usage {
        0x04..=0x39 => (PLAIN[at(0x04)], false),
        0x3A..=0x43 => (0x3B + usage - 0x3A, false),
        0x44 => (0x57, false),
        0x45 => (0x58, false),
        0x46 => (0x37, true),
        0x47 => (0x46, false),
        0x49..=0x52 => (MOVE[at(0x49)], true),
        0x54 | 0x58 => (PAD[at(0x53)], true),
        0x53..=0x63 => (PAD[at(0x53)], false),
        0x64 => (0x56, false),
        0x65 => (0x5D, true),
        0xE0..=0xE7 => HELD[at(0xE0)],
        _ => return None,
    };
    Some((code.into(), extended))
}

/// Відкриває файл так, як подвійне клацання, без прав адміністратора понад ті, що має програма.
pub fn launch(path: &str, args: &str) -> bool {
    let file = Path::new(path);
    if !file.is_absolute() || !file.is_file() {
        return false;
    }
    let folder = file.parent().map(HSTRING::from).unwrap_or_default();
    let (file, args) = (HSTRING::from(file), HSTRING::from(args));
    // SAFETY: рядки живуть до кінця виклику. COM потрібен розширенням оболонки, потік лише для цього.
    let result = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(
            None,
            w!("open"),
            &file,
            PCWSTR(args.as_ptr()),
            &folder,
            SW_SHOWNORMAL,
        )
    };
    // Так ця функція повідомляє про успіх.
    result.0 as usize > 32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn typed(repeat: u16) -> Macro {
        use MacroStep::*;
        Macro {
            name: String::new(),
            steps: vec![
                Down { key: 0xE1 },
                Down { key: 4 },
                Pause { ms: 10 },
                Up { key: 4 },
                Up { key: 0xE1 },
            ],
            repeat,
        }
    }

    #[test]
    fn a_macro_repeats_and_leaves_nothing_pressed() {
        let (_stop, stopped) = channel();
        let mut all = vec![];
        run(&typed(3), &stopped, |s| all.push(s));
        assert_eq!(all, typed(1).steps.repeat(3));
    }

    /// Зупинка посередині відпускає натиснуте, у зворотному порядку.
    #[test]
    fn stopping_releases_what_was_pressed() {
        let (stop, stopped) = channel();
        let mut stop = Some(stop);
        let mut all = vec![];
        let start = Instant::now();
        let mut long = typed(200);
        long.steps[2] = MacroStep::Pause { ms: 60_000 };
        run(&long, &stopped, |s| {
            all.push(s);
            if all.len() == 2 {
                stop.take();
            }
        });
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(
            all[2..],
            [MacroStep::Up { key: 4 }, MacroStep::Up { key: 0xE1 }]
        );
    }

    /// Коди звіряємо з самою Windows: вона знає, яка клавіша за яким кодом.
    #[test]
    fn scan_codes_match_windows() {
        let virtual_key = |usage| {
            let (scan, extended) = scan_code(usage).unwrap();
            let code = u32::from(scan) | if extended { 0xE000 } else { 0 };
            // SAFETY: функція без вказівників.
            unsafe { MapVirtualKeyW(code, MAPVK_VSC_TO_VK_EX) as u16 }
        };
        for (usage, key) in [
            (0x28, VK_RETURN),
            (0x29, VK_ESCAPE),
            (0x2A, VK_BACK),
            (0x2B, VK_TAB),
            (0x2C, VK_SPACE),
            (0x39, VK_CAPITAL),
            (0x3A, VK_F1),
            (0x43, VK_F10),
            (0x44, VK_F11),
            (0x45, VK_F12),
            (0x46, VK_SNAPSHOT),
            (0x47, VK_SCROLL),
            (0x49, VK_INSERT),
            (0x4A, VK_HOME),
            (0x4B, VK_PRIOR),
            (0x4C, VK_DELETE),
            (0x4D, VK_END),
            (0x4E, VK_NEXT),
            (0x4F, VK_RIGHT),
            (0x50, VK_LEFT),
            (0x51, VK_DOWN),
            (0x52, VK_UP),
            (0x53, VK_NUMLOCK),
            (0x54, VK_DIVIDE),
            (0x55, VK_MULTIPLY),
            (0x56, VK_SUBTRACT),
            (0x57, VK_ADD),
            (0x58, VK_RETURN),
            (0x65, VK_APPS),
            (0xE0, VK_LCONTROL),
            (0xE1, VK_LSHIFT),
            (0xE2, VK_LMENU),
            (0xE3, VK_LWIN),
            (0xE4, VK_RCONTROL),
            (0xE5, VK_RSHIFT),
            (0xE6, VK_RMENU),
            (0xE7, VK_RWIN),
        ] {
            assert_eq!(virtual_key(usage), key.0, "{usage:02X}");
        }
        for i in 0..9 {
            assert_eq!(virtual_key(0x1E + i), 0x31 + u16::from(i));
        }
        // Літери - за американською розкладкою, у текстовому полі їх визначить поточна.
        let us = "QWERTYUIOP"
            .bytes()
            .zip(0x10..)
            .chain("ASDFGHJKL".bytes().zip(0x1E..));
        for (letter, scan) in us.chain("ZXCVBNM".bytes().zip(0x2C..)) {
            assert_eq!(scan_code(letter - b'A' + 4), Some((scan, false)));
        }
        assert!((0x68..=0x73).all(|f| scan_code(f).is_none()));
    }

    #[test]
    fn only_an_existing_file_is_launched() {
        assert!(!launch("notepad.exe", ""));
        assert!(!launch(r"C:\no\such\file.exe", ""));
        assert!(!launch("https://example.com", ""));
    }
}
