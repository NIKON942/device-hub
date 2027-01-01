// У release-збірці не відкривати зайве вікно консолі.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hub;
mod live;
mod shell;
mod system;
mod update;
mod window;

use hub::{Event, Hub, Snapshot};
use hub_core::sim::{Mode, Scenario};
use hub_core::{Change, Connection, DeviceId, KeyColor, library};
use shell::{Action, Page};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, RunEvent, State, WindowEvent};
use update::Progress;

type Hubs<'a> = State<'a, Arc<Hub>>;

#[tauri::command]
fn snapshot(hub: Hubs) -> Snapshot {
    hub.snapshot()
}

#[tauri::command]
fn refresh(hub: Hubs) {
    hub.refresh();
}

/// Помилки - коди з ключами `error.<код>`.
#[tauri::command]
fn change_settings(
    app: AppHandle,
    hub: Hubs,
    patch: serde_json::Map<String, serde_json::Value>,
) -> Result<(), &'static str> {
    hub.patch(patch)?;
    window::apply_theme(&app, &hub.settings());
    Ok(())
}

#[tauri::command]
fn set_autostart(hub: Hubs, on: bool) -> Result<(), &'static str> {
    hub.set_autostart(on)
}

/// Помилка означає, що до пристрою нічого не пішло. Код `consent` - спершу спитати власника.
#[tauri::command]
fn apply_change(
    hub: Hubs,
    device: DeviceId,
    change: Change,
    confirmed: bool,
    connection: Option<Connection>,
) -> Result<(), &'static str> {
    hub.apply_over(device, change, confirmed, connection)
}

#[tauri::command]
fn set_scenario(hub: Hubs, device: DeviceId, scenario: Scenario) {
    hub.set_scenario(device, scenario);
}

/// Поза головним потоком: чекає на пристрій.
#[tauri::command(async)]
fn colors_now(hub: Hubs, device: DeviceId) -> Result<Vec<KeyColor>, &'static str> {
    hub.colors_now(device)
}

#[tauri::command(async)]
fn library_list(hub: Hubs) -> Result<Vec<library::Item>, &'static str> {
    hub.library().list()
}

/// Тіло запиту: довжина опису (4 байти, молодший перший), опис у JSON, сам файл.
#[tauri::command(async)]
fn library_add(hub: Hubs, request: tauri::ipc::Request<'_>) -> Result<u64, &'static str> {
    const BAD: &str = "library";
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err(BAD);
    };
    let (length, rest) = body.split_first_chunk::<4>().ok_or(BAD)?;
    let length = u32::from_le_bytes(*length) as usize;
    let (entry, file) = rest.split_at_checked(length).ok_or(BAD)?;
    let entry = serde_json::from_slice(entry).map_err(|_| BAD)?;
    hub.library().add(entry, file)
}

#[tauri::command(async)]
fn library_file(hub: Hubs, id: u64) -> Result<tauri::ipc::Response, &'static str> {
    hub.library().read(id).map(tauri::ipc::Response::new)
}

#[tauri::command(async)]
fn library_remove(hub: Hubs, id: u64) -> Result<(), &'static str> {
    hub.library().remove(id)
}

/// Поза головним потоком: вікно вибору чекає на власника.
#[tauri::command(async)]
fn pick_program(window: tauri::WebviewWindow) -> Option<String> {
    system::pick_program(window.hwnd().ok()?)
}

/// Поза головним потоком: чекає на мережу.
#[tauri::command(async)]
fn check_update(hub: Hubs) -> Result<update::Update, &'static str> {
    update::check(!hub.is_sim() && update::can_install())
}

/// Завантажує й ставить версію, яку назвала перевірка. Успіх - це завершення програми: інсталятор
/// відкриє нову.
#[tauri::command(async)]
fn install_update(app: AppHandle, hub: Hubs, version: String) -> Result<(), &'static str> {
    static BUSY: Mutex<()> = Mutex::new(());
    let Ok(_one) = BUSY.try_lock() else {
        return Err("wait");
    };
    if hub.is_sim() || !update::can_install() {
        return Err("updateStart");
    }
    let tell = |progress| {
        let _ = app.emit("update", progress);
    };
    let ready = update::download(&version, &tell)?;
    hub.quiet();
    // Обірваний запис гірший за чекання. Картинка на екран пишеться хвилинами.
    while !hub.stop_writes() {
        tell(Progress::Waiting);
        std::thread::sleep(Duration::from_millis(300));
    }
    tell(Progress::Installing);
    ready.launch().inspect_err(|_| hub.allow_writes())?;
    app.exit(0);
    Ok(())
}

#[tauri::command(async)]
fn open_release() -> Result<(), &'static str> {
    update::open_page()
}

/// Картка блока в PNG: у налаштуваннях видно саме те, що намалює програма.
#[tauri::command]
fn popup_picture(hub: Hubs, scale: f32) -> tauri::ipc::Response {
    tauri::ipc::Response::new(shell::preview(&hub.snapshot(), scale))
}

fn main() -> ExitCode {
    let mode = match Mode::from_env() {
        Ok(mode) => mode,
        Err(item) => {
            // Краще не стартувати, ніж через помилку в списку піти до справжніх пристроїв.
            eprintln!("HUB_SIM: {item}");
            return ExitCode::from(2);
        }
    };
    // Імітація може працювати поруч зі справжньою програмою.
    let name = if mode.is_sim() {
        "DeviceHubSim"
    } else {
        "DeviceHub"
    };
    if !system::first_instance(name) {
        shell::wake_other(name);
        return ExitCode::SUCCESS;
    }
    let hidden = std::env::args().any(|a| a == system::HIDDEN);
    let hub = Arc::new(Hub::new(mode.clone(), hub_core::settings::data_dir(&mode)));

    let app = tauri::Builder::default()
        .manage(hub.clone())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            refresh,
            change_settings,
            set_autostart,
            apply_change,
            set_scenario,
            popup_picture,
            pick_program,
            check_update,
            install_update,
            open_release,
            colors_now,
            library_list,
            library_add,
            library_file,
            library_remove
        ])
        .on_window_event({
            let hub = hub.clone();
            // Windows змінила тему: заголовок фарбуємо самі, решту робить CSS.
            move |window, event| {
                if let (WindowEvent::ThemeChanged(_), Some(w)) = (
                    event,
                    tauri::Manager::get_webview_window(window, window.label()),
                ) {
                    window::paint_caption(&w, &hub.settings());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build Device Hub");

    start(app.handle(), name, &hub);
    // Події Bluetooth потрібні лише справжнім навушникам.
    let watched = hub.clone();
    let watcher =
        (!mode.is_sim()).then(|| dev_oppo::Watcher::start(move || watched.refresh()).ok());
    if !hidden {
        open_window(app.handle(), &hub, Page::Devices);
    }
    app.run(|_, event| {
        // Закрите вікно не завершує програму: блок і трей працюють далі.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
    drop(watcher);
    ExitCode::SUCCESS
}

fn start(app: &AppHandle, name: &str, hub: &Arc<Hub>) {
    let remote = shell::Remote::default();
    let act = {
        let (app, hub) = (app.clone(), hub.clone());
        move |action| match action {
            Action::Open(page) => open_window(&app, &hub, page),
            Action::Quit => {
                hub.quiet();
                if !hub.is_drawing() {
                    return app.exit(0);
                }
                // Половина картинки гірша, ніж хвилина чекання. Перебіг видно у вікні.
                open_window(&app, &hub, Page::Device(hub_core::DeviceId::S75));
                let (app, hub) = (app.clone(), hub.clone());
                std::thread::spawn(move || {
                    while hub.is_drawing() {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                    app.exit(0);
                });
            }
            // Решту виконує сам потік блока.
            _ => {}
        }
    };
    shell::spawn(name, hub.clone(), remote.clone(), act);
    let app = app.clone();
    hub.start(Box::new(move |event| match event {
        Event::Changed => {
            remote.update();
            let _ = app.emit("changed", ());
        }
        Event::Low(low) => remote.notify(low),
    }));
}

/// Окремий потік: створення вікна чекає на головний, а викликають це з потоку блока або до його циклу.
fn open_window(app: &AppHandle, hub: &Arc<Hub>, page: Page) {
    let (app, hub) = (app.clone(), hub.clone());
    std::thread::spawn(move || {
        hub.check_conflicts();
        if let Err(error) = window::open(&app, &hub, page) {
            eprintln!("window: {error}");
        }
    });
}
