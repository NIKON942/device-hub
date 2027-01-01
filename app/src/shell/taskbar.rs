//! Панель завдань: де вона, що на ній зайнято, чи не закрив її повноекранний застосунок.
//! Перенесено з Enco Widget власника.

use crate::system::registry_number;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

const ADVANCED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
const PERSONALIZE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
/// Місце під погоду Windows 11, коли вона ввімкнена.
const WEATHER_WIDTH: i32 = 190;
/// Проміжок між блоком і кнопками панелі.
const GAP: i32 = 4;
/// Сама Windows: робочий стіл, панель, перемикач вікон, а також "Пуск", пошук і екран блокування
/// (`CoreWindow`; повноекранні програми з Microsoft Store мають інший клас).
const SHELL: [&str; 5] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
];

/// Браузери та плеєри: на весь екран це майже завжди відео, а не гра.
const PLAYERS: [&str; 17] = [
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "arc",
    "zen",
    "vlc",
    "mpv",
    "mpvnet",
    "mpc-hc",
    "mpc-hc64",
    "mpc-be64",
    "potplayermini64",
    "wmplayer",
    "microsoft.media.player",
];

#[derive(Clone, Copy)]
pub struct Taskbar {
    pub rect: RECT,
    pub scale: f32,
    /// Лівий край області годинника.
    tray_left: Option<i32>,
}

impl Taskbar {
    /// Відступ у логічних пікселях від лівого краю панелі.
    pub fn logical(&self, x: i32) -> f32 {
        (x - self.rect.left) as f32 / self.scale
    }

    pub fn width(&self) -> i32 {
        self.logical(self.rect.right).round() as i32
    }

    /// Зліва, якщо там вільно, інакше біля годинника.
    fn default_offset(&self, width: i32) -> i32 {
        let on = |name| registry_number(ADVANCED, name).unwrap_or(1) == 1;
        let tray = self
            .tray_left
            .map_or(self.width() - 200, |x| self.logical(x).round() as i32);
        pick_offset(on(w!("TaskbarAl")), on(w!("TaskbarDa")), tray, width)
    }

    /// Де стати блоку: бажане місце, зсунуте з кнопок. `busy` - у фізичних пікселях екрана.
    pub fn place(&self, wanted: Option<i32>, width: i32, busy: &[(i32, i32)]) -> i32 {
        let wanted = wanted.unwrap_or_else(|| self.default_offset(width));
        let edge = |x: i32, up: bool| {
            let x = self.logical(x);
            if up {
                x.ceil() as i32 + GAP
            } else {
                x.floor() as i32 - GAP
            }
        };
        let busy: Vec<_> = busy
            .iter()
            .map(|(l, r)| (edge(*l, false), edge(*r, true)))
            .collect();
        nearest_free(wanted, width, self.width(), &busy)
    }

    /// Панель з автоприховуванням зараз за краєм екрана.
    pub fn is_away(&self) -> bool {
        // SAFETY: без вказівників.
        let screen = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let seen = self.rect.bottom.min(screen) - self.rect.top.max(0);
        seen * 2 < self.rect.bottom - self.rect.top
    }
}

fn pick_offset(centered: bool, weather: bool, tray_left: i32, width: i32) -> i32 {
    match (centered, weather) {
        (true, true) => WEATHER_WIDTH,
        (true, false) => 8,
        (false, _) => (tray_left - width - 8).max(0),
    }
}

/// Найближчий до `offset` відступ, на якому блок не накриває жодної кнопки.
fn nearest_free(offset: i32, width: i32, bar_width: i32, busy: &[(i32, i32)]) -> i32 {
    let free = |x: &i32| {
        let inside = (0..=bar_width - width).contains(x);
        inside
            && busy
                .iter()
                .all(|(left, right)| x + width <= *left || x >= right)
    };
    std::iter::once(offset)
        .chain(busy.iter().map(|(left, _)| left - width))
        .chain(busy.iter().map(|(_, right)| *right))
        .filter(free)
        .min_by_key(|x| (x - offset).abs())
        // Вільного місця немає зовсім: лишаємо, де просили, але в межах панелі.
        .unwrap_or(offset.min(bar_width - width).max(0))
}

/// Тема панелі завдань, вона може відрізнятися від теми програм.
pub fn is_light() -> bool {
    registry_number(PERSONALIZE, w!("SystemUsesLightTheme")) == Some(1)
}

pub fn apps_are_light() -> bool {
    registry_number(PERSONALIZE, w!("AppsUseLightTheme")) != Some(0)
}

pub fn handle() -> Option<HWND> {
    // SAFETY: без вказівників, крім сталих рядків.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
}

fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: вказівник на місцеву змінну; для неіснуючого вікна API поверне помилку.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(rect)
}

/// Головна панель завдань. Вертикальну не підтримуємо.
pub fn find() -> Option<Taskbar> {
    let hwnd = handle()?;
    let rect = rect_of(hwnd).filter(|r| r.right - r.left > r.bottom - r.top)?;
    // SAFETY: дескриптор щойно знайдено, без нього API повертає помилку або 0.
    let (tray, dpi) = unsafe {
        (
            FindWindowExW(Some(hwnd), None, w!("TrayNotifyWnd"), None).ok(),
            GetDpiForWindow(hwnd),
        )
    };
    let tray_left = tray.and_then(rect_of).map(|r| r.left);
    Some(Taskbar {
        rect,
        scale: dpi.max(96) as f32 / 96.0,
        tray_left,
    })
}

/// Чи займає активне вікно весь головний екран (відео, гра).
pub fn fullscreen_app() -> bool {
    // SAFETY: без вказівників.
    fills_screen(unsafe { GetForegroundWindow() })
}

/// Чи закрита панель завдань повноекранною програмою: тоді блок ховається. Вирішує порядок вікон, а
/// не активне вікно: гра на щойно відкритому робочому столі ще неактивна, а відео після виходу з
/// повного екрана якусь мить має старий розмір, хоча панель уже над ним.
pub fn covered() -> bool {
    // SAFETY: без вказівників.
    let active = unsafe { GetForegroundWindow() };
    let mut above = handle();
    while let Some(window) = above {
        // SAFETY: лише обхід порядку вікон, зникле вікно дає помилку й кінець обходу.
        above = unsafe { GetWindow(window, GW_HWNDPREV).ok() };
        if above.is_some_and(|w| (w == active || is_program(w)) && fills_screen(w)) {
            return true;
        }
    }
    false
}

/// Видиме вікно програми, а не прозорий шар поверх екрана, як в ігрових оверлеїв.
fn is_program(hwnd: HWND) -> bool {
    // SAFETY: вказівник на місцеву змінну з її справжнім розміром, решта без вказівників.
    unsafe {
        let style = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        if !IsWindowVisible(hwnd).as_bool() || is_overlay(style) {
            return false;
        }
        // Вікна з інших робочих столів лишаються видимими, але приховані від показу.
        let mut cloaked = 0u32;
        let size = size_of::<u32>() as u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size);
        cloaked == 0
    }
}

fn is_overlay(style: WINDOW_EX_STYLE) -> bool {
    let marks = WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    (style & marks).0 != 0
}

fn fills_screen(hwnd: HWND) -> bool {
    let Some(rect) = rect_of(hwnd) else {
        return false;
    };
    // SAFETY: буфер назви належить нам, його довжину API знає зі зрізу.
    unsafe {
        let mut name = [0u16; 64];
        let size = GetClassNameW(hwnd, &mut name).max(0) as usize;
        !SHELL.contains(&String::from_utf16_lossy(&name[..size]).as_str())
            && rect.left <= 0
            && rect.top <= 0
            && rect.right >= GetSystemMetrics(SM_CXSCREEN)
            && rect.bottom >= GetSystemMetrics(SM_CYSCREEN)
    }
}

/// Чи може на весь екран бути гра: усе, крім відомих браузерів і плеєрів.
pub fn fullscreen_game() -> bool {
    fullscreen_app() && !active_program().is_some_and(|path| is_player(&path))
}

fn is_player(path: &str) -> bool {
    let name = path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    PLAYERS.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

/// Шлях до програми активного вікна. `None`, якщо Windows його не віддає.
fn active_program() -> Option<String> {
    // SAFETY: буфер і його довжина належать нам, дескриптор процесу закриваємо самі.
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        let read = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        read.ok()?;
        Some(String::from_utf16_lossy(&path[..size as usize]))
    }
}

/// Повертає блок над панель, якщо та піднялася. Меню та інші вікна не перекриває.
pub fn raise_above(hwnd: HWND) {
    // SAFETY: лише обхід порядку вікон, зниклі вікна дають помилку й кінець обходу.
    unsafe {
        let mut current = handle();
        if current.is_none() || !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        while let Some(window) = current {
            current = GetWindow(window, GW_HWNDPREV).ok();
            if current == Some(hwnd) {
                return;
            }
        }
        let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    }
}

/// Ліві та праві краї кнопок панелі. Може тривати довго, тому викликати в окремому потоці.
pub fn read_buttons() -> windows::core::Result<Vec<(i32, i32)>> {
    let Some(bar) = handle() else {
        return Ok(vec![]);
    };
    // SAFETY: COM запущено в цьому ж потоці й закрито після останнього звернення.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let found = buttons_of(bar);
        CoUninitialize();
        found
    }
}

/// # Safety
/// COM має бути запущений у цьому потоці.
unsafe fn buttons_of(bar: HWND) -> windows::core::Result<Vec<(i32, i32)>> {
    // SAFETY: умову про COM виконує той, хто викликає.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
        let root = automation.ElementFromHandle(bar)?;
        let kind = VARIANT::from(UIA_ButtonControlTypeId.0);
        let is_button = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)?;
        let found = root.FindAll(TreeScope_Descendants, &is_button)?;
        let mut buttons = Vec::new();
        for i in 0..found.Length()? {
            let rect = found.GetElement(i)?.CurrentBoundingRectangle()?;
            if rect.right > rect.left {
                buttons.push((rect.left, rect.right));
            }
        }
        Ok(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays_do_not_cover_the_bar() {
        assert!(is_overlay(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST
        ));
        assert!(is_overlay(WS_EX_NOACTIVATE));
        assert!(!is_overlay(WS_EX_TOPMOST | WS_EX_APPWINDOW));
        assert!(!is_overlay(WINDOW_EX_STYLE(0)));
    }

    #[test]
    fn a_video_is_not_a_game() {
        assert!(is_player(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe"
        ));
        assert!(is_player(r"D:\VLC\VLC.EXE"));
        assert!(!is_player(r"C:\Games\chrome\game.exe"));
    }

    /// Справжня панель 1920 px з масштабом 125%: "Пуск" зі значками та область годинника.
    const BUSY: [(i32, i32); 3] = [(653, 751), (746, 883), (1172, 1540)];

    #[test]
    fn default_place() {
        assert_eq!(pick_offset(true, true, 1600, 142), WEATHER_WIDTH);
        assert_eq!(pick_offset(true, false, 1600, 142), 8);
        assert_eq!(pick_offset(false, true, 1600, 142), 1450);
    }

    #[test]
    fn jumps_to_the_nearest_free_place() {
        assert_eq!(nearest_free(13, 142, 1536, &BUSY), 13);
        assert_eq!(nearest_free(640, 142, 1536, &BUSY), 653 - 142);
        assert_eq!(nearest_free(800, 142, 1536, &BUSY), 883);
        assert_eq!(nearest_free(1390, 142, 1536, &BUSY), 1172 - 142);
        assert_eq!(nearest_free(300, 142, 1536, &[(0, 1536)]), 300);
        assert_eq!(nearest_free(5000, 142, 1536, &[(0, 1536)]), 1536 - 142);
    }

    #[test]
    fn scale_is_taken_into_account() {
        let rect = RECT {
            left: 0,
            top: 1020,
            right: 1920,
            bottom: 1080,
        };
        let bar = Taskbar {
            rect,
            scale: 1.25,
            tray_left: None,
        };
        assert_eq!(bar.width(), 1536);
        // Кнопка 250..500 фізичних - це 200..400 логічних.
        assert_eq!(bar.place(Some(220), 100, &[(250, 500)]), 200 - GAP - 100);
    }
}
