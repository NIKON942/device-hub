//! Рідна частина інтерфейсу: блок на панелі завдань, картка, меню, трей, сповіщення.
//! Один потік із чергою повідомлень Windows. Працює на подіях: таймери лише разові.

mod canvas;
mod palette;
mod taskbar;
mod tray;
mod views;

pub use palette::Palette;
pub use taskbar::apps_are_light;
pub use views::{Action, Page};

use crate::hub::{HotkeyAction, Hub, LiveState, Snapshot, WheelState};
use crate::live::{Plan, Runner};
use canvas::Canvas;
use hub_actions::Hook;
use hub_actions::play::{self, Player};
use hub_core::DeviceId;
use hub_core::battery::LowBattery;
use hub_core::i18n::{device_name, t, tf};
use hub_core::settings::{Helper, HelperAction, Hotkeys, Settings, Wheel};
use std::cell::{Cell, OnceCell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tray::Tray;
use views::Popup;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

/// Від цього номера йдуть гарячі клавіші дій миші, до нього - навушників. У молодшому байті клавіша,
/// вище - модифікатори.
const HELPER: i32 = 0x100;
/// Стан змінився: перемалювати.
const UPDATE: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
/// Готовий список кнопок панелі.
const BUTTONS: u32 = WM_APP + 3;
/// Друга копія програми просить показати вікно.
const SHOW: u32 = WM_APP + 4;
/// Кнопка миші не змогла запустити програму.
const LOST: u32 = WM_APP + 5;

/// Подій про пристрої приходить багато підряд: чекаємо, доки вщухнуть.
const REFRESH: usize = 1;
/// Повноекранна програма ще міняє розмір, коли приходить подія.
const SETTLE: usize = 2;
/// Пристроїв, яких ще немає, довго не чекаємо: раптом під'єднали саме їх. Решту перечитує `REFRESH`.
const ARRIVAL: usize = 3;
/// Острівці Smooth міняють ширину мовчки: подій про це немає, тож зрідка перечитуємо.
const ISLANDS: usize = 4;
const ISLANDS_PAUSE: u32 = 5000;
const ARRIVAL_PAUSE: u32 = 300;
const DEVICE_PAUSE: u32 = 2000;
/// Після сну USB і Bluetooth оживають не одразу.
const WAKE_PAUSE: u32 = 5000;
const SETTLE_PAUSE: u32 = 400;
/// Не частіше перечитувати кнопки панелі, коли змінюється активне вікно.
const BUTTONS_EVERY: Duration = Duration::from_secs(30);
const DBT_DEVNODES_CHANGED: usize = 7;

thread_local! {
    static SHELL: OnceCell<Shell> = const { OnceCell::new() };
}

/// Зв'язок із потоком з інших потоків.
#[derive(Clone, Default)]
pub struct Remote(Arc<Shared>);

#[derive(Default)]
struct Shared {
    window: AtomicIsize,
    low: Mutex<Vec<LowBattery>>,
    busy: Mutex<taskbar::Busy>,
    reading: AtomicBool,
}

impl Remote {
    fn post(&self, message: u32) {
        let window = self.0.window.load(Ordering::Acquire);
        if window != 0 {
            // SAFETY: лише повідомлення; якщо вікна вже немає, Windows поверне помилку.
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn update(&self) {
        self.post(UPDATE);
    }

    pub fn notify(&self, low: LowBattery) {
        self.0
            .low
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(low);
        self.update();
    }

    /// Зайняте на теперішній панелі. Прочитане з іншої вже не рахується.
    fn busy(&self) -> Option<taskbar::Busy> {
        let busy = &self.0.busy;
        let busy = busy.lock().unwrap_or_else(PoisonError::into_inner).clone();
        busy.is_current().then_some(busy)
    }

    /// Читання через UI Automation буває довгим, тому окремий потік і не більше одного водночас.
    fn read_buttons(&self) {
        if self.0.reading.swap(true, Ordering::AcqRel) {
            return;
        }
        let remote = self.clone();
        std::thread::spawn(move || {
            if let Ok(found) = taskbar::read_buttons() {
                let busy = &remote.0.busy;
                let mut busy = busy.lock().unwrap_or_else(PoisonError::into_inner);
                if *busy != found {
                    *busy = found;
                    drop(busy);
                    remote.post(BUTTONS);
                }
            }
            remote.0.reading.store(false, Ordering::Release);
        });
    }
}

struct Drag {
    from: i32,
    offset: i32,
    moved: bool,
    /// Це натискання закрило картку чи меню: відкривати їх знову не треба.
    closed: bool,
}

struct Open {
    kind: Popup,
    hover: Option<usize>,
}

/// Кольори вікна. Їх же мають картка й меню.
fn window_palette(settings: &Settings) -> Palette {
    settings.window_theme(taskbar::apps_are_light()).into()
}

/// Кольори написів просто на панелі завдань.
fn bar_palette(settings: &Settings) -> Palette {
    settings.bar_theme(taskbar::is_light()).into()
}

/// Картка такою, якою її намалює блок, у PNG.
pub fn preview(snapshot: &Snapshot, scale: f32) -> Vec<u8> {
    let palette = window_palette(&snapshot.settings);
    let canvas = views::popup(Popup::Card, snapshot, scale.clamp(1.0, 4.0), &palette, None);
    canvas.pixels.encode_png().unwrap_or_default()
}

struct Shell {
    hub: Arc<Hub>,
    act: Box<dyn Fn(Action)>,
    remote: Remote,
    block: HWND,
    popup: HWND,
    tray: RefCell<Tray>,
    taskbar_created: u32,
    /// Розмір і масштаб намальованого блока: ширина логічна.
    width: Cell<i32>,
    scale: Cell<f32>,
    hover: Cell<bool>,
    offset: Cell<i32>,
    drag: RefCell<Option<Drag>>,
    open: RefCell<Option<Open>>,
    /// Праве натискання на блок щойно закрило картку чи меню.
    right_closed: Cell<bool>,
    buttons_read: Cell<Option<Instant>>,
    /// Хук на рух самої панелі: прив'язаний до потоку Провідника, після його перезапуску новий.
    bar_hook: Cell<Option<HWINEVENTHOOK>>,
    /// Панель, за якою стежить хук: Smooth можуть запустити й закрити будь-коли.
    bar: Cell<Option<HWND>>,
    /// Блок стоїть острівцем на панелі Smooth: перетягнути його не можна.
    island: Cell<bool>,
    /// Комбінації, зареєстровані зараз.
    hotkeys: Cell<Hotkeys>,
    helpers: RefCell<Vec<Helper>>,
    player: RefCell<Option<Player>>,
    /// Програма завершується: нових дій не починаємо.
    leaving: Cell<bool>,
    /// Перехоплення коліщатка й налаштування, з якими воно діє. Без потреби його немає зовсім.
    wheel: RefCell<Option<(Wheel, Hook)>>,
    /// Жива підсвітка й план, з яким її запущено.
    live: RefCell<Option<(Plan, Runner)>>,
    /// Чи закривала панель повноекранна програма, коли блок востаннє ставили.
    covered: Cell<bool>,
    /// Чи була активною гра на весь екран, коли востаннє вирішували про коліщатко.
    gaming: Cell<bool>,
    locked: Cell<bool>,
    /// Монітор згас.
    unlit: Cell<bool>,
}

/// Просить уже запущену копію показати вікно.
pub fn wake_other(name: &str) {
    // SAFETY: повідомлення чужому потоку без вказівників.
    unsafe {
        if let Ok(window) = FindWindowW(&HSTRING::from(name), None) {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(window), SHOW, WPARAM(0), LPARAM(0));
        }
    }
}

/// Запускає потік блока. `act` викликається з нього.
pub fn spawn(name: &str, hub: Arc<Hub>, remote: Remote, act: impl Fn(Action) + Send + 'static) {
    let name = name.to_string();
    std::thread::spawn(move || {
        if let Err(error) = run(&name, hub, remote, Box::new(act)) {
            eprintln!("shell: {error}");
        }
    });
}

fn run(
    name: &str,
    hub: Arc<Hub>,
    remote: Remote,
    act: Box<dyn Fn(Action)>,
) -> windows::core::Result<()> {
    // SAFETY: звичайне створення вікон і цикл повідомлень; усі вікна належать цьому потоку.
    unsafe {
        let block = window(&HSTRING::from(name), WS_EX_NOACTIVATE)?;
        let popup = window(&HSTRING::from(format!("{name}Popup")), WINDOW_EX_STYLE(0))?;
        let shell = Shell {
            hub,
            act,
            remote: remote.clone(),
            block,
            popup,
            tray: RefCell::new(Tray::new(block, TRAY)),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            width: Cell::new(0),
            scale: Cell::new(1.0),
            hover: Cell::new(false),
            offset: Cell::new(0),
            drag: RefCell::new(None),
            open: RefCell::new(None),
            right_closed: Cell::new(false),
            buttons_read: Cell::new(None),
            bar_hook: Cell::new(None),
            bar: Cell::new(None),
            island: Cell::new(false),
            hotkeys: Cell::default(),
            helpers: RefCell::default(),
            player: RefCell::default(),
            leaving: Cell::default(),
            wheel: RefCell::new(None),
            live: RefCell::new(None),
            covered: Cell::default(),
            gaming: Cell::default(),
            locked: Cell::new(false),
            unlit: Cell::new(false),
        };
        SHELL.with(|s| drop(s.set(shell)));
        // Про блокування й монітор Windows каже лише тим вікнам, які попросили.
        let _ = WTSRegisterSessionNotification(block, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterPowerSettingNotification(
            HANDLE(block.0),
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        remote.0.window.store(block.0 as isize, Ordering::Release);
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_REORDER] {
            SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }
        with(|s| {
            s.watch_bar();
            // Сповіщення могли прийти ще до появи вікна.
            s.update();
        });
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn with<T>(f: impl FnOnce(&Shell) -> T) -> Option<T> {
    SHELL.with(|s| s.get().map(f))
}

/// # Safety
/// Викликати з потоку, який потім обробляє повідомлення вікна.
unsafe fn window(class: &HSTRING, extra: WINDOW_EX_STYLE) -> windows::core::Result<HWND> {
    // SAFETY: рядок класу живе до кінця виклику, процедура вікна - звичайна функція.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: PCWSTR(class.as_ptr()),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | extra;
        CreateWindowExW(
            style,
            class,
            w!("Device Hub"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

fn cursor() -> POINT {
    let mut point = POINT::default();
    // SAFETY: вказівник на місцеву змінну.
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}

/// Показує полотно у прозорому вікні й ставить його на місце.
fn present(hwnd: HWND, at: POINT, canvas: &Canvas) {
    let size = SIZE {
        cx: canvas.pixels.width() as i32,
        cy: canvas.pixels.height() as i32,
    };
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.cx,
            // Від'ємна висота: рядки згори вниз.
            biHeight: -size.cy,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let pixels = canvas.bgra();
    // SAFETY: DIB має рівно `size.cx * size.cy * 4` байтів, стільки ж і в полотні.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            let old = SelectObject(dc, bitmap.into());
            let origin = POINT::default();
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(dc),
                Some(&origin),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
    }
}

/// Меню й картка: біля точки, цілком у робочій області її монітора.
fn fit(at: POINT, size: SIZE, area: RECT) -> POINT {
    POINT {
        x: at.x.min(area.right - size.cx).max(area.left),
        y: at.y.min(area.bottom - size.cy).max(area.top),
    }
}

impl Shell {
    /// Ставить блок на місце, малює, показує або ховає.
    fn dock(&self) {
        if taskbar::handle() != self.bar.get() {
            self.watch_bar();
        }
        let bar = taskbar::find();
        self.island.set(bar.is_some_and(|b| b.smooth));
        if let Some(bar) = &bar {
            // Масштаб потрібен і меню трею, навіть коли блок схований.
            self.scale.set(bar.scale);
        }
        let bar = bar.filter(|b| b.smooth || !b.is_away());
        self.covered.set(taskbar::covered());
        let snapshot = self.hub.snapshot();
        let Some(bar) = bar.filter(|_| snapshot.settings.block && !self.covered.get()) else {
            return self.hide();
        };
        let canvas = views::block(
            &snapshot,
            bar.scale,
            &bar_palette(&snapshot.settings),
            self.hover.get(),
            bar.smooth,
        );
        let size = SIZE {
            cx: canvas.pixels.width() as i32,
            cy: canvas.pixels.height() as i32,
        };
        let busy = self.remote.busy();
        if bar.smooth {
            // Доки острівців не прочитано, невідомо, де вільно.
            let busy = busy.filter(|b| !b.places.is_empty());
            return match busy.and_then(|b| bar.beside(size, &b.places)) {
                Some(at) => self.show(at, &canvas, &snapshot),
                None => self.hide(),
            };
        }
        self.width
            .set((canvas.pixels.width() as f32 / bar.scale).ceil() as i32);
        let offset = match &*self.drag.borrow() {
            Some(drag) => {
                let moved = ((cursor().x - drag.from) as f32 / bar.scale).round() as i32;
                (drag.offset + moved).clamp(0, (bar.width() - self.width.get()).max(0))
            }
            None => {
                let busy = busy.unwrap_or_default();
                let wanted = snapshot.settings.block_offset;
                bar.place(wanted, self.width.get(), &busy.places)
            }
        };
        self.offset.set(offset);
        let at = POINT {
            x: bar.rect.left + (offset as f32 * bar.scale).round() as i32,
            y: bar.rect.top + (bar.rect.bottom - bar.rect.top - size.cy) / 2,
        };
        self.show(at, &canvas, &snapshot);
    }

    fn hide(&self) {
        // SAFETY: вікно наше.
        let _ = unsafe { ShowWindow(self.block, SW_HIDE) };
    }

    fn show(&self, at: POINT, canvas: &Canvas, snapshot: &Snapshot) {
        present(self.block, at, canvas);
        // SAFETY: вікно наше, рядок живе до кінця виклику.
        unsafe {
            let _ = SetWindowTextW(self.block, &HSTRING::from(views::summary(snapshot)));
            let _ = ShowWindow(self.block, SW_SHOWNOACTIVATE);
        }
        taskbar::raise_above(self.block);
    }

    /// Вікно стає повноекранним і перестає ним бути й без зміни активного вікна: відео, F11, гра на
    /// іншому робочому столі. Тоді змінюється лише порядок вікон.
    fn follow_cover(&self) {
        if taskbar::fullscreen_game() != self.gaming.get() {
            self.arm_wheel();
        }
        if taskbar::covered() == self.covered.get() && taskbar::handle() == self.bar.get() {
            taskbar::raise_above(self.block);
        } else {
            self.dock();
            self.after(SETTLE, SETTLE_PAUSE);
        }
    }

    fn refresh_tray(&self) {
        // SAFETY: без вказівників.
        let dpi =
            unsafe { taskbar::handle().map_or(GetDpiForSystem(), |bar| GetDpiForWindow(bar)) };
        let summary = views::summary(&self.hub.snapshot());
        // Поки Провідник відповідає, Windows може надіслати нам ще одне повідомлення.
        if let Ok(mut tray) = self.tray.try_borrow_mut() {
            tray.show(&summary, dpi, &bar_palette(&self.hub.settings()));
        }
    }

    /// Стежить за рухом панелі: автоприховування, зміна висоти чи роздільності.
    fn watch_bar(&self) {
        // SAFETY: знімаємо лише власний хук.
        unsafe {
            if let Some(old) = self.bar_hook.take() {
                let _ = UnhookWinEvent(old);
            }
            self.bar.set(taskbar::handle());
            let Some(bar) = self.bar.get() else { return };
            let mut process = 0;
            let thread = GetWindowThreadProcessId(bar, Some(&mut process));
            let event = EVENT_OBJECT_LOCATIONCHANGE;
            let hook = SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                process,
                thread,
                WINEVENT_OUTOFCONTEXT,
            );
            self.bar_hook.set(Some(hook));
        }
        self.look_for_buttons();
        if taskbar::on_smooth() {
            self.after(ISLANDS, ISLANDS_PAUSE);
        }
    }

    fn look_for_buttons(&self) {
        self.buttons_read.set(Some(Instant::now()));
        self.remote.read_buttons();
    }

    /// Гарячі клавіші належать цьому потоку, тому реєструє їх він.
    fn register_hotkeys(&self) {
        let wanted = self.hub.settings().hotkeys;
        if self.hotkeys.replace(wanted) == wanted {
            return;
        }
        let mut taken = Vec::new();
        for (action, key) in [
            (HotkeyAction::Connect, wanted.connect),
            (HotkeyAction::Noise, wanted.noise),
        ] {
            let id = action as i32 + 1;
            // SAFETY: вікно наше; зняти незареєстровану комбінацію безпечно.
            unsafe {
                let _ = UnregisterHotKey(Some(self.block), id);
                let Some((key, code)) = key.and_then(|k| Some((k, k.virtual_key()?))) else {
                    continue;
                };
                let mut flags = MOD_NOREPEAT;
                for (bit, flag) in [(1, MOD_CONTROL), (2, MOD_SHIFT), (4, MOD_ALT), (8, MOD_WIN)] {
                    if key.modifiers & bit != 0 {
                        flags |= flag;
                    }
                }
                if RegisterHotKey(Some(self.block), id, flags, code.into()).is_err() {
                    taken.push(action);
                }
            }
        }
        self.hub.set_hotkeys_taken(taken);
    }

    fn register_helpers(&self) {
        let wanted = self.hub.helpers_wanted();
        if *self.helpers.borrow() == wanted {
            return;
        }
        // Змінений чи прибраний макрос не має дограватися.
        self.player.take();
        let mut taken = Vec::new();
        for old in self.helpers.replace(wanted.clone()) {
            for held in 0..16 {
                let id = HELPER * (held + 1) + i32::from(old.key);
                // SAFETY: вікно наше, клавішу зареєстрували ми.
                let _ = unsafe { UnregisterHotKey(Some(self.block), id) };
            }
        }
        for helper in wanted {
            // З усіма модифікаторами: їх може тримати власник або сам макрос, який треба спинити.
            // Комбінації з Win частково зайняла сама Windows 11 (Win + F24), кнопці миші це не заважає.
            let mut done = true;
            for held in 0..16 {
                let id = HELPER * (held + 1) + i32::from(helper.key);
                let held = HOT_KEY_MODIFIERS(held as u32);
                // SAFETY: вікно наше.
                let ours = helper.virtual_key().is_some_and(|code| unsafe {
                    RegisterHotKey(Some(self.block), id, MOD_NOREPEAT | held, code.into()).is_ok()
                });
                done &= ours || held.contains(MOD_WIN);
            }
            if !done {
                taken.push(helper.key);
            }
        }
        self.hub.set_helpers_taken(taken);
    }

    /// Кнопка миші надіслала свою клавішу.
    fn help(&self, key: u8) {
        if self.leaving.get() {
            return;
        }
        let helpers = self.helpers.borrow();
        let Some(helper) = helpers.iter().find(|h| h.key == key) else {
            return;
        };
        match &helper.action {
            HelperAction::Macro { r#macro: played } => {
                // Попередній макрос спиняємо завжди, а повторне натискання лише це й робить.
                let last = self.player.take();
                let again = last.as_ref().is_some_and(|p| p.is_playing(key));
                drop(last);
                let paused =
                    self.hub.settings().helpers.pause_fullscreen && taskbar::fullscreen_game();
                if !again && !paused {
                    *self.player.borrow_mut() = Some(Player::start(key, played.clone()));
                }
            }
            HelperAction::Launch { path, args } => {
                self.hub.set_launch_failed(false);
                let (path, args) = (path.clone(), args.clone());
                let block = self.block.0 as isize;
                // Диск і оболонка можуть відповідати довго.
                std::thread::spawn(move || {
                    if !play::launch(&path, &args) {
                        // SAFETY: лише повідомлення; якщо вікна вже немає, воно не дійде.
                        let _ = unsafe {
                            PostMessageW(Some(HWND(block as _)), LOST, WPARAM(0), LPARAM(0))
                        };
                    }
                });
            }
        }
    }

    /// Вмикає, міняє або знімає перехоплення коліщатка.
    fn arm_wheel(&self) {
        self.gaming.set(taskbar::fullscreen_game());
        let state = match self.hub.wheel_wanted(self.gaming.get()) {
            Err(state) => {
                self.wheel.take();
                state
            }
            Ok(wanted) => {
                let mut now = self.wheel.borrow_mut();
                if now.as_ref().is_none_or(|(wheel, _)| *wheel != wanted) {
                    // Спершу зняти старе: два одночасно виконали б дію двічі.
                    now.take();
                    *now = Hook::start(wanted).map(|hook| (wanted, hook));
                }
                if now.is_some() {
                    WheelState::On
                } else {
                    WheelState::Failed
                }
            }
        };
        self.hub.set_wheel_state(state);
    }

    /// Запускає, міняє або зупиняє живу підсвітку.
    fn arm_live(&self) {
        let mut now = self.live.borrow_mut();
        let state = match self.hub.live_wanted(self.locked.get(), self.unlit.get()) {
            Err(state) => {
                now.take();
                state
            }
            Ok(plan) => {
                let alive = match now.as_mut() {
                    Some((old, runner)) if *old == plan => runner.set(plan),
                    Some((old, runner)) if runner.set(plan) => {
                        *old = plan;
                        true
                    }
                    // Нова спроба після невдачі: власник щось змінив.
                    _ => {
                        *now = Some((plan, Runner::start(Arc::downgrade(&self.hub), plan)));
                        true
                    }
                };
                match plan {
                    _ if !alive => LiveState::Failed,
                    Plan::Dark => LiveState::Dark,
                    Plan::Show(_) => LiveState::On,
                }
            }
        };
        drop(now);
        self.hub.set_live_state(state);
    }

    fn update(&self) {
        self.register_hotkeys();
        self.register_helpers();
        self.arm_wheel();
        self.arm_live();
        self.dock();
        self.refresh_tray();
        if self.open.borrow().is_some() {
            self.paint_popup(None);
        }
        let news = std::mem::take(
            &mut *self
                .remote
                .0
                .low
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let lang = self.hub.settings().language;
        for low in news {
            let all: Vec<_> = self
                .hub
                .snapshot()
                .devices
                .iter()
                .map(|d| d.device)
                .collect();
            let device = device_name(lang, low.device, &all);
            let args = [
                ("device", device.as_str()),
                ("percent", &*low.percent.to_string()),
            ];
            let body = tf(lang, "notify.low.body", &args);
            if let Ok(tray) = self.tray.try_borrow() {
                tray.notify(&t(lang, "notify.low.title"), &body);
            }
        }
    }

    fn after(&self, timer: usize, pause: u32) {
        // SAFETY: вікно наше; той самий номер лише переставляє таймер.
        unsafe { SetTimer(Some(self.block), timer, pause, None) };
    }

    fn show_popup(&self, kind: Popup, at: POINT) {
        *self.open.borrow_mut() = Some(Open { kind, hover: None });
        self.paint_popup(Some(at));
        // SAFETY: вікно наше; активне вікно потрібне, щоб помітити клік повз нього та клавіші.
        unsafe {
            let _ = ShowWindow(self.popup, SW_SHOW);
            let _ = SetForegroundWindow(self.popup);
        }
    }

    /// `at` - бажаний лівий нижній кут. Без нього вікно лишається на місці.
    fn paint_popup(&self, at: Option<POINT>) {
        let Some((kind, hover)) = self.open.borrow().as_ref().map(|o| (o.kind, o.hover)) else {
            return;
        };
        let canvas = views::popup(
            kind,
            &self.hub.snapshot(),
            self.scale.get(),
            &window_palette(&self.hub.settings()),
            hover,
        );
        let size = SIZE {
            cx: canvas.pixels.width() as i32,
            cy: canvas.pixels.height() as i32,
        };
        let place = match at {
            Some(at) => {
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                // SAFETY: розмір структури задано.
                let _ = unsafe {
                    GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut info)
                };
                // Панель зверху екрана: картка й меню тоді відкриваються вниз самі через межі області.
                fit(
                    POINT {
                        x: at.x,
                        y: at.y - size.cy,
                    },
                    size,
                    info.rcWork,
                )
            }
            None => {
                let mut rect = RECT::default();
                // SAFETY: вікно наше.
                let _ = unsafe { GetWindowRect(self.popup, &mut rect) };
                // Картка росте вгору: її низ стоїть над панеллю завдань.
                POINT {
                    x: rect.left,
                    y: rect.bottom - size.cy,
                }
            }
        };
        present(self.popup, place, &canvas);
    }

    /// `true`, якщо було що закривати.
    fn close_popup(&self) -> bool {
        let was_open = self.open.borrow_mut().take().is_some();
        if was_open {
            // SAFETY: вікно наше.
            let _ = unsafe { ShowWindow(self.popup, SW_HIDE) };
        }
        was_open
    }

    fn run_action(&self, action: Action) {
        if let Some((device, change)) = action.change(&self.hub.snapshot()) {
            // Картка лишається відкритою й показує, чим закінчилося. Питання - лише у вікні.
            if self.hub.apply(device, change, false).is_err() {
                self.close_popup();
                (self.act)(Action::Open(Page::Device(device)));
            }
            return;
        }
        self.close_popup();
        match action {
            Action::Refresh => self.hub.reread(),
            Action::Quit => {
                // Процес може скінчитися одразу, а натиснуті макросом клавіші треба відпустити.
                self.leaving.set(true);
                self.player.take();
                // Значок прибираємо першим, інакше він лишиться в треї привидом.
                self.tray.replace(Tray::new(HWND::default(), TRAY));
                (self.act)(Action::Quit);
            }
            open => (self.act)(open),
        }
    }

    fn on_block(&self, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match message {
            UPDATE => self.update(),
            BUTTONS => self.dock(),
            SHOW => (self.act)(Action::Open(Page::Devices)),
            // Програму видалили чи перенесли: показуємо, де це виправити.
            LOST => {
                self.hub.set_launch_failed(true);
                (self.act)(Action::Open(Page::Device(DeviceId::DEATHADDER)))
            }
            TRAY => match lp.0 as u32 {
                WM_LBUTTONUP => (self.act)(Action::Open(Page::Devices)),
                WM_RBUTTONUP | WM_CONTEXTMENU => self.show_popup(Popup::Menu, cursor()),
                _ => {}
            },
            // Windows завершує сеанс: пункт меню "Вийти" вже ніхто не натисне.
            WM_ENDSESSION if wp.0 != 0 => {
                self.leaving.set(true);
                self.player.take();
                self.hub.quiet()
            }
            WM_HOTKEY if wp.0 >= HELPER as usize => self.help(wp.0 as u8),
            WM_HOTKEY => {
                let action = match wp.0 {
                    1 => HotkeyAction::Connect,
                    _ => HotkeyAction::Noise,
                };
                if self.hub.hotkey(action).is_err() {
                    (self.act)(Action::Open(Page::Device(DeviceId::ENCO)));
                }
            }
            WM_TIMER => {
                // SAFETY: таймер наш і разовий.
                let _ = unsafe { KillTimer(Some(self.block), wp.0) };
                match wp.0 {
                    REFRESH => self.hub.refresh(),
                    ARRIVAL => self.hub.greet(),
                    ISLANDS if self.island.get() => {
                        if !(self.covered.get() || self.locked.get() || self.unlit.get()) {
                            self.look_for_buttons();
                        }
                        self.after(ISLANDS, ISLANDS_PAUSE);
                    }
                    ISLANDS => {}
                    _ => {
                        self.arm_wheel();
                        self.dock();
                        if self.island.get() {
                            self.look_for_buttons();
                        }
                    }
                }
            }
            WM_DEVICECHANGE if wp.0 == DBT_DEVNODES_CHANGED => {
                self.after(ARRIVAL, ARRIVAL_PAUSE);
                self.after(REFRESH, DEVICE_PAUSE)
            }
            WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC as usize => {
                // Windows мовчки знімає перехоплення, яке колись не встигло відповісти.
                self.wheel.take();
                self.arm_wheel();
                self.after(REFRESH, WAKE_PAUSE)
            }
            WM_WTSSESSION_CHANGE => {
                match wp.0 as u32 {
                    WTS_SESSION_LOCK => {
                        // Екран блокування клавіш від програм не приймає.
                        self.player.take();
                        self.locked.set(true)
                    }
                    WTS_SESSION_UNLOCK => self.locked.set(false),
                    _ => return None,
                }
                self.arm_live();
            }
            WM_POWERBROADCAST if wp.0 == PBT_POWERSETTINGCHANGE as usize => {
                // SAFETY: для цього повідомлення Windows дає вказівник на структуру.
                let setting = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
                if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                    // 0 - згас, 1 - світить, 2 - притемнено.
                    self.unlit.set(setting.Data[0] == 0);
                    self.arm_live();
                }
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                self.look_for_buttons();
                self.update();
            }
            WM_LBUTTONDOWN => {
                // SAFETY: вікно наше.
                unsafe { SetCapture(self.block) };
                // Блок не забирає активність, тому сама картка про клік по ньому не дізнається.
                let closed = self.close_popup();
                *self.drag.borrow_mut() = Some(Drag {
                    from: cursor().x,
                    offset: self.offset.get(),
                    moved: false,
                    closed,
                });
            }
            WM_RBUTTONDOWN => self.right_closed.set(self.close_popup()),
            WM_MOUSEMOVE => self.moved(),
            WM_LBUTTONUP => self.released(),
            WM_CAPTURECHANGED => {
                self.drag.borrow_mut().take();
            }
            WM_MOUSELEAVE => {
                self.hover.set(false);
                self.dock();
            }
            WM_RBUTTONUP if !self.right_closed.take() => {
                let at = cursor();
                self.show_popup(
                    Popup::Menu,
                    POINT {
                        y: self.block_top(),
                        ..at
                    },
                );
            }
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            m if m == self.taskbar_created => {
                self.watch_bar();
                self.update();
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn block_top(&self) -> i32 {
        let mut rect = RECT::default();
        // SAFETY: вікно наше.
        let _ = unsafe { GetWindowRect(self.block, &mut rect) };
        // Поле тіні вже дає проміжок, трохи його зменшуємо: разом лишається 12 px.
        rect.top + ((views::SHADOW - 12.0) * self.scale.get()) as i32
    }

    fn moved(&self) {
        let mut repaint = false;
        if let Some(drag) = self.drag.borrow_mut().as_mut() {
            // Дрібне тремтіння руки - ще не перетягування.
            drag.moved |= !self.island.get()
                && (cursor().x - drag.from).abs() > (4.0 * self.scale.get()) as i32;
            repaint = drag.moved;
        }
        if !self.hover.replace(true) {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.block,
                dwHoverTime: 0,
            };
            // SAFETY: структура заповнена.
            let _ = unsafe { TrackMouseEvent(&mut track) };
            repaint = true;
        }
        if repaint {
            self.dock();
        }
    }

    fn released(&self) {
        // Забираємо до ReleaseCapture: той одразу надсилає WM_CAPTURECHANGED.
        let drag = self.drag.borrow_mut().take();
        // SAFETY: захоплення наше.
        let _ = unsafe { ReleaseCapture() };
        match drag {
            Some(drag) if drag.moved => {
                self.hub.set_block_offset(self.offset.get());
                self.look_for_buttons();
                self.dock();
            }
            Some(drag) if !drag.closed => {
                let mut rect = RECT::default();
                // SAFETY: вікно наше.
                let _ = unsafe { GetWindowRect(self.block, &mut rect) };
                let left = rect.left - (views::SHADOW * self.scale.get()) as i32;
                self.show_popup(
                    Popup::Card,
                    POINT {
                        x: left,
                        y: self.block_top(),
                    },
                );
            }
            _ => {}
        }
    }

    fn on_popup(&self, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let kind = self.open.borrow().as_ref().map(|o| o.kind)?;
        let panel = views::panel(kind, &self.hub.snapshot());
        let hover = |to: Option<usize>| {
            let changed = self
                .open
                .borrow_mut()
                .as_mut()
                .is_some_and(|o| std::mem::replace(&mut o.hover, to) != to);
            if changed {
                self.paint_popup(None);
            }
        };
        let hit = || {
            let (x, y) = ((lp.0 & 0xFFFF) as i16, (lp.0 >> 16) as i16);
            panel.hit(
                f32::from(x) / self.scale.get(),
                f32::from(y) / self.scale.get(),
            )
        };
        let current = self.open.borrow().as_ref().and_then(|o| o.hover);
        let count = panel.items.len();
        match message {
            WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => {
                self.close_popup();
            }
            WM_MOUSEMOVE => hover(hit()),
            WM_LBUTTONUP => {
                if let Some(action) = hit().and_then(|i| panel.items[i].press()) {
                    self.run_action(action);
                }
            }
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => {
                    self.close_popup();
                }
                VK_DOWN | VK_RIGHT => hover(Some(current.map_or(0, |i| (i + 1) % count))),
                VK_UP | VK_LEFT => {
                    hover(Some(current.map_or(count - 1, |i| (i + count - 1) % count)))
                }
                VK_RETURN | VK_SPACE => {
                    if let Some(action) = current.and_then(|i| panel.items.get(i)?.press()) {
                        self.run_action(action);
                    }
                }
                _ => return None,
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn on_window_event(&self, event: u32, hwnd: HWND) {
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                self.arm_wheel();
                self.dock();
                self.after(SETTLE, SETTLE_PAUSE);
                if self
                    .buttons_read
                    .get()
                    .is_none_or(|at| at.elapsed() > BUTTONS_EVERY)
                {
                    self.look_for_buttons();
                }
            }
            // Порядок вікон верхнього рівня змінює сам робочий стіл.
            EVENT_OBJECT_REORDER if hwnd == unsafe { GetDesktopWindow() } => self.follow_cover(),
            EVENT_OBJECT_LOCATIONCHANGE if Some(hwnd) == taskbar::handle() => {
                // Smooth рухає вікно на кожен кадр анімації, а місця відомі лише після неї.
                if self.island.get() {
                    self.after(SETTLE, SETTLE_PAUSE);
                } else {
                    self.dock();
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn on_message(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let answer = with(|s| match hwnd {
        h if h == s.block => s.on_block(message, wp, lp),
        h if h == s.popup => s.on_popup(message, wp, lp),
        _ => None,
    });
    // SAFETY: ті самі параметри, які дала Windows.
    answer
        .flatten()
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wp, lp) })
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // Нуль - саме вікно, а не його рядки, курсор чи смуга прокручування.
    if object == OBJID_WINDOW.0 || event == EVENT_OBJECT_REORDER {
        with(|s| s.on_window_event(event, hwnd));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popups_stay_on_the_screen() {
        let area = RECT {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 700,
        };
        let size = SIZE { cx: 300, cy: 200 };
        let place = |x, y| {
            let p = fit(POINT { x, y }, size, area);
            (p.x, p.y)
        };
        assert_eq!(place(100, 100), (100, 100));
        assert_eq!(place(-50, -50), (0, 0));
        assert_eq!(place(900, 650), (700, 500));
    }
}
