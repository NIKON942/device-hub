//! Стан усієї програми: пристрої, налаштування, сповіщення. Про вікна тут нічого немає.

use crate::live::Plan;
use crate::system;
use hub_core::battery::{LowBattery, LowBatteryWatch};
use hub_core::catalog::Family;
use hub_core::conflicts::{self, Conflict};
use hub_core::journal::Journal;
use hub_core::library::Library;
use hub_core::live::{Frame, LiveMode};
use hub_core::settings::{Settings, Store, Wheel};
use hub_core::sim::{Mode, Scenario};
use hub_core::worker::{Pace, Worker};
use hub_core::{
    ButtonAction, Change, Connection, Details, DeviceId, DeviceKind, DeviceState, ErrorCode,
    KeyColor, KeyboardDetails, Link, NoiseMode, WriteKind, catalog, originals,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Навушники, які вміють гучний звук пошуку. Його стан і спроби вимкнути ведемо лише для них.
const SOUNDING: DeviceId = DeviceId::ENCO;
/// Гучний звук пошуку не має лишитися ввімкненим, якщо про нього забули.
const FIND_TIME: Duration = Duration::from_secs(20);
/// Скільки разів програма сама вимикає звук: перша спроба й два повтори (CLAUDE.md, правило 5).
const STOP_TRIES: u8 = 3;
/// Скільки після цього ще перепитувати навушники, що не відповідають.
const FIND_WATCH: Duration = Duration::from_secs(60);
/// Як часто під час пошуку перевіряти, чи не вдягнули навушник.
const FIND_CHECK: Duration = Duration::from_secs(3);
/// Скільки чекати на вимкнення звуку перед виходом: у черзі може бути ціле читання.
const QUIET_TIME: Duration = Duration::from_secs(30);
/// Коли шукати нові пристрої вдруге: Windows показує не всі їхні частини одразу.
const SECOND_LOOK: Duration = Duration::from_secs(4);
/// Коди, яких немає серед `ErrorCode`: чому програма не почала запис.
const CONSENT: &str = "consent";
const OTHER_BUTTON: &str = "otherButton";
const NOT_SAVED: &str = "notSaved";
const WAIT: &str = "wait";

/// Що змінилося. Слухач лише перемальовує, стан бере зі `snapshot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Changed,
    Low(LowBattery),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WriteState {
    Pending,
    Applied,
    Failed,
}

/// Як закінчилася остання зміна пристрою.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteStatus {
    pub state: WriteState,
    pub error: Option<ErrorCode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HotkeyAction {
    Connect,
    Noise,
}

/// Чи діють зараз дії коліщатка.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WheelState {
    #[default]
    Off,
    On,
    /// Клавіатури немає: клавіші гучності ноутбука не чіпаємо.
    NoKeyboard,
    /// Програма на весь екран.
    Paused,
    /// Windows не дозволила перехоплення.
    Failed,
    /// Імітація справжніх клавіш не перехоплює.
    Simulated,
}

/// Чи йдуть зараз кадри живої підсвітки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveState {
    #[default]
    Off,
    On,
    /// Клавіші погашено.
    Dark,
    /// Власник ще не бачив, чи клавіатура приймає кадри.
    Unchecked,
    /// Клавіатури немає або вона не на кабелі.
    NoCable,
    /// З клавіатурою говорить інша програма.
    Taken,
    /// Останній запис обірвався: клавіатура може ще чекати на його дані.
    Unfinished,
    /// Клавіатура перестала приймати кадри.
    Failed,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub devices: Vec<DeviceState>,
    pub settings: Settings,
    pub autostart: bool,
    pub conflicts: Vec<Conflict>,
    /// Сценарії імітації. `None` - пристрої справжні.
    pub sim: Option<BTreeMap<DeviceId, Scenario>>,
    pub writes: BTreeMap<DeviceId, WriteStatus>,
    /// Комбінації, які вже тримає інша програма.
    pub hotkeys_taken: Vec<HotkeyAction>,
    /// Клавіші дій миші, які вже тримає інша програма.
    pub helpers_taken: Vec<u8>,
    /// Кнопка миші не змогла запустити програму: файлу немає або Windows відмовила.
    pub launch_failed: bool,
    pub wheel_state: WheelState,
    /// Запущено AutoHotkey: коліщатко може спрацьовувати двічі.
    pub autohotkey: bool,
    /// Навушники, мабуть, дзвонять. Самі вони цього не кажуть.
    pub ringing: bool,
    /// Скільки відсотків картинки вже на екрані клавіатури.
    pub progress: BTreeMap<DeviceId, u8>,
    pub live_state: LiveState,
    pub version: &'static str,
    /// Налаштування лежать поряд із програмою.
    pub portable: bool,
}

struct Inner {
    devices: BTreeMap<DeviceId, DeviceState>,
    settings: Settings,
    conflicts: Vec<Conflict>,
    low: LowBatteryWatch,
    /// Автозапуск в імітації: справжній реєстр не чіпаємо.
    sim_autostart: bool,
    writes: BTreeMap<DeviceId, WriteStatus>,
    /// Скільки змін пристрою ще не завершено.
    waiting: BTreeMap<DeviceId, usize>,
    /// Програма завершується, нових змін не приймає.
    closing: bool,
    hotkeys_taken: Vec<HotkeyAction>,
    helpers_taken: Vec<u8>,
    launch_failed: bool,
    wheel_state: WheelState,
    autohotkey: bool,
    /// Скільки прохань увімкнути звук ще в черзі.
    find_queued: u32,
    /// Команда ввімкнення могла дійти, а вимкнення ще не підтверджено.
    sounding: bool,
    /// Скільки спроб вимкнути звук лишилося. Кожне прохання власника дає їх наново.
    stops_left: u8,
    /// Власник просить відключити, але спершу має стихнути звук.
    leaving: bool,
    progress: BTreeMap<DeviceId, u8>,
    live_state: LiveState,
}

impl Inner {
    fn ringing(&self) -> bool {
        self.sounding || self.find_queued > 0
    }
}

type Listener = Box<dyn Fn(Event) + Send + Sync>;

pub struct Hub {
    pub mode: Mode,
    store: Store,
    inner: Mutex<Inner>,
    workers: Mutex<BTreeMap<DeviceId, Arc<Worker>>>,
    journal: Journal,
    /// Картинки для екрана клавіатури. Замок, щоб два збереження не зіпсували списку.
    library: Mutex<Library>,
    /// Скільки прохань пошукати нові пристрої ще не виконано.
    scans: AtomicU32,
    listener: OnceLock<Listener>,
}

impl Hub {
    pub fn new(mode: Mode, folder: PathBuf) -> Self {
        let store = Store::new(folder);
        let library = Library::new(store.folder().join("library"));
        let mut settings = store.load();
        settings.tidy();
        let inner = Inner {
            devices: catalog::always()
                .map(|id| (id, DeviceState::new(id)))
                .collect(),
            settings,
            conflicts: Vec::new(),
            low: LowBatteryWatch::default(),
            sim_autostart: false,
            writes: BTreeMap::new(),
            waiting: BTreeMap::new(),
            closing: false,
            hotkeys_taken: Vec::new(),
            helpers_taken: Vec::new(),
            launch_failed: false,
            wheel_state: WheelState::default(),
            autohotkey: false,
            find_queued: 0,
            sounding: false,
            stops_left: 0,
            leaving: false,
            progress: BTreeMap::new(),
            live_state: LiveState::default(),
        };
        Self {
            mode,
            store,
            inner: Mutex::new(inner),
            workers: Mutex::default(),
            journal: Journal::default(),
            library: Mutex::new(library),
            scans: AtomicU32::new(0),
            listener: OnceLock::new(),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, event: Event) {
        if let Some(listener) = self.listener.get() {
            listener(event);
        }
    }

    /// Запускає потоки пристроїв. Викликати один раз.
    pub fn start(self: &Arc<Self>, listener: Listener) {
        let _ = self.listener.set(listener);
        self.check_conflicts();
        // Ті, що видно завжди, не чекають на пошук решти.
        self.show(&catalog::always().collect::<Vec<_>>());
        self.scan();
    }

    fn workers(&self) -> MutexGuard<'_, BTreeMap<DeviceId, Arc<Worker>>> {
        self.workers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn worker(&self, id: DeviceId) -> Option<Arc<Worker>> {
        self.workers().get(&id).cloned()
    }

    /// Шукає пристрої, яких не видно завжди. Справжні - в окремому потоці: приймач може мовчати.
    fn scan(self: &Arc<Self>) {
        if self.mode.is_sim() {
            return self.show(&self.look());
        }
        if self.scans.fetch_add(1, Ordering::SeqCst) > 0 {
            return;
        }
        let hub = Arc::downgrade(self);
        std::thread::spawn(move || {
            loop {
                let Some(now) = hub.upgrade() else { return };
                let asked = now.scans.load(Ordering::SeqCst);
                now.show(&now.look());
                drop(now);
                std::thread::sleep(SECOND_LOOK);
                let Some(now) = hub.upgrade() else { return };
                now.show(&now.look());
                // Поки шукали, могли попросити ще раз.
                let scans = &now.scans;
                let done = scans.compare_exchange(asked, 0, Ordering::SeqCst, Ordering::SeqCst);
                if done.is_ok() {
                    return;
                }
            }
        });
    }

    fn look(&self) -> Vec<DeviceId> {
        let now: Vec<_> = self.workers().keys().copied().collect();
        hub_devices::find(&self.mode, &now, &self.journal)
    }

    /// Додає знайдені пристрої та прибирає зниклі. Ті, що видно завжди, лишаються.
    fn show(self: &Arc<Self>, found: &[DeviceId]) {
        // Замок потоків тримаємо весь час, щоб два пошуки не завели один пристрій двічі.
        let mut workers = self.workers();
        let mut changed = false;
        let gone: Vec<DeviceId> = {
            let mut inner = self.inner();
            let busy = |id: &DeviceId| inner.waiting.get(id).is_some_and(|n| *n > 0);
            let gone: Vec<_> = workers
                .keys()
                .filter(|id| !found.contains(id) && !busy(id))
                .filter(|id| !catalog::always().any(|a| a == **id))
                .copied()
                .collect();
            for id in &gone {
                inner.devices.remove(id);
                inner.writes.remove(id);
                inner.waiting.remove(id);
            }
            gone
        };
        for id in gone {
            workers.remove(&id);
            changed = true;
        }
        for id in found {
            if workers.contains_key(id) {
                continue;
            }
            let Some(worker) = self.spawn(*id) else {
                continue;
            };
            workers.insert(*id, Arc::new(worker));
            changed = true;
        }
        drop(workers);
        if changed {
            let _ = self.change(|_| {});
            self.emit(Event::Changed);
        }
    }

    fn spawn(self: &Arc<Self>, id: DeviceId) -> Option<Worker> {
        let hub = Arc::downgrade(self);
        let told = move |percent| {
            if let Some(hub) = hub.upgrade() {
                hub.progressed(id, percent);
            }
        };
        let context = hub_devices::Context {
            journal: self.journal.clone(),
            mode: self.mode.clone(),
            folder: Some(self.store.folder().to_path_buf()),
            seen: self.settings().seen.contains(&id),
            progress: Some(Box::new(told)),
            quiet: false,
        };
        let device = hub_devices::open(id, context)?;
        // Стан має бути ще до першого звіту потоку.
        let fresh = || DeviceState::new(id);
        self.inner().devices.entry(id).or_insert_with(fresh);
        let hub = Arc::downgrade(self);
        let report = move |state| {
            if let Some(hub) = hub.upgrade() {
                hub.received(state);
            }
        };
        Some(Worker::spawn(device, Pace::of(id.kind), report))
    }

    /// Чи записується зараз картинка: обривати її не варто.
    pub fn is_sim(&self) -> bool {
        self.mode.is_sim()
    }

    /// Перед оновленням: `true`, якщо жодна зміна не йде, і відтепер нових не буде. Одним замком, щоб
    /// між перевіркою й забороною нічого не проскочило.
    pub fn stop_writes(&self) -> bool {
        let mut inner = self.inner();
        let busy = inner.waiting.values().any(|n| *n > 0) || !inner.progress.is_empty();
        inner.closing = !busy;
        !busy
    }

    pub fn allow_writes(&self) {
        self.inner().closing = false;
    }

    pub fn is_drawing(&self) -> bool {
        !self.inner().progress.is_empty()
    }

    fn progressed(&self, id: DeviceId, percent: Option<u8>) {
        // Сон посередині обірвав би запис. Прохання діє для цього потоку, тож він сам його й знімає.
        if matches!(percent, None | Some(0)) {
            system::stay_awake(percent.is_some());
        }
        {
            let all = &mut self.inner().progress;
            match percent {
                Some(percent) => all.insert(id, percent),
                None => all.remove(&id),
            };
        }
        self.emit(Event::Changed);
    }

    fn received(&self, state: DeviceState) {
        // Те, що було до першого запису, має лежати у файлі ще до нього.
        let _ = self.keep_original(&state);
        let id = state.device;
        let recognised = matches!(&state.details, Some(Details::Keyboard(k)) if k.confirmed);
        let low = {
            let mut inner = self.inner();
            let Inner {
                settings,
                low,
                devices,
                ..
            } = &mut *inner;
            let alert = low
                .update(&state, &settings.low_thresholds)
                .filter(|_| settings.low_battery);
            // Пристрій могли вже прибрати, поки його потік дочитував.
            if let Some(known) = devices.get_mut(&id) {
                *known = state;
            }
            alert
        };
        if recognised && !self.settings().seen.contains(&id) {
            let _ = self.change(|s| s.seen.push(id));
        }
        self.emit(Event::Changed);
        self.check_conflicts();
        if let Some(low) = low {
            self.emit(Event::Low(low));
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let autostart = self.autostart();
        let sim = self.mode.scenarios();
        let inner = self.inner();
        Snapshot {
            devices: inner.devices.values().cloned().collect(),
            settings: inner.settings.clone(),
            autostart,
            conflicts: inner.conflicts.clone(),
            sim,
            writes: inner.writes.clone(),
            hotkeys_taken: inner.hotkeys_taken.clone(),
            helpers_taken: inner.helpers_taken.clone(),
            launch_failed: inner.launch_failed,
            wheel_state: inner.wheel_state,
            autohotkey: inner.autohotkey,
            ringing: inner.ringing(),
            progress: inner.progress.clone(),
            live_state: inner.live_state,
            version: crate::update::VERSION,
            portable: hub_core::settings::is_portable(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.inner().settings.clone()
    }

    /// Перечитати всі пристрої: подія Windows, вихід зі сну.
    pub fn refresh(self: &Arc<Self>) {
        self.ask_all(Worker::refresh);
    }

    /// Щось під'єднали: питаємо лише ті пристрої, яких ще немає на зв'язку. Про навушники скаже
    /// Bluetooth.
    pub fn greet(&self) {
        let away: Vec<DeviceId> = {
            let inner = self.inner();
            let states = inner.devices.iter();
            states
                .filter(|(id, s)| s.link != Link::Ready && id.kind != DeviceKind::Buds)
                .map(|(id, _)| *id)
                .collect()
        };
        for worker in away.into_iter().filter_map(|id| self.worker(id)) {
            worker.refresh();
        }
    }

    /// Власник натиснув "Оновити": пам'ять клавіатури теж читаємо наново.
    pub fn reread(self: &Arc<Self>) {
        self.ask_all(Worker::reread);
    }

    fn ask_all(self: &Arc<Self>, ask: fn(&Worker)) {
        self.check_conflicts();
        // Спершу копія: потік пристрою може саме чекати на цей замок.
        let workers: Vec<_> = self.workers().values().cloned().collect();
        for worker in workers {
            ask(&worker);
        }
        self.scan();
    }

    /// Чи не запущено програми, що звертаються до тих самих пристроїв. Вони можуть з'явитися будь-коли.
    pub fn check_conflicts(&self) {
        if self.mode.is_sim() {
            return;
        }
        let (found, autohotkey) = (conflicts::running(), conflicts::autohotkey());
        let mut inner = self.inner();
        let changed = inner.conflicts != found || inner.autohotkey != autohotkey;
        inner.conflicts = found;
        inner.autohotkey = autohotkey;
        drop(inner);
        if changed {
            self.emit(Event::Changed);
        }
    }

    fn change(&self, edit: impl FnOnce(&mut Settings)) -> Result<(), &'static str> {
        {
            let mut inner = self.inner();
            let mut next = inner.settings.clone();
            edit(&mut next);
            next.tidy();
            // Знайдені пристрої теж мають свій рядок у спливній панелі.
            inner.devices.keys().for_each(|id| next.include(*id));
            if next == inner.settings {
                return Ok(());
            }
            // Під замком, щоб два записи не переплуталися. Не збереглося - не застосовуємо.
            self.store.save(&next).map_err(|_| "settings")?;
            inner.settings = next;
        }
        self.emit(Event::Changed);
        Ok(())
    }

    /// Змінює лише передані поля, решту лишає як є.
    pub fn patch(
        &self,
        patch: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), &'static str> {
        let mut value = serde_json::to_value(self.settings()).map_err(|_| "settings")?;
        if patch.contains_key("helpers") {
            self.set_launch_failed(false);
        }
        for (key, new) in patch {
            // Службові поля інтерфейс не змінює, незнайомі - помилка.
            match value.get_mut(&key) {
                Some(old) if !["schema", "seen", "consents"].contains(&key.as_str()) => {
                    *old = new;
                }
                _ => return Err("settings"),
            }
        }
        let mut next: Settings = serde_json::from_value(value).map_err(|_| "settings")?;
        // Зіпсоване відкидаємо цілим: мовчки прибраний макрос лишив би кнопку миші без дії.
        if !next.accept_themes(&self.settings()) || !next.helpers.is_good() {
            return Err("settings");
        }
        self.change(|s| {
            *s = Settings {
                seen: std::mem::take(&mut s.seen),
                consents: std::mem::take(&mut s.consents),
                ..next
            }
        })
    }

    pub fn set_block_offset(&self, offset: i32) {
        let _ = self.change(|s| s.block_offset = Some(offset));
    }

    fn autostart(&self) -> bool {
        if self.mode.is_sim() {
            self.inner().sim_autostart
        } else {
            system::autostart()
        }
    }

    pub fn set_autostart(&self, on: bool) -> Result<(), &'static str> {
        if self.mode.is_sim() {
            self.inner().sim_autostart = on;
        } else {
            system::set_autostart(on).map_err(|_| "autostart")?;
        }
        self.emit(Event::Changed);
        Ok(())
    }

    fn keep_original(&self, state: &DeviceState) -> Result<(), ()> {
        let (Link::Ready, Some(id), Some(details)) = (state.link, &state.id, &state.details) else {
            return Ok(());
        };
        // Через Bluetooth миша не віддає нічого, що можна зберегти.
        if state.kind == DeviceKind::Mouse && state.connection == Some(Connection::Bluetooth) {
            return Ok(());
        }
        // Від клавіатури сюди йде лише прочитане: копію записаного веде сам `dev-aula`.
        let read;
        let details = match details {
            Details::Keyboard(k) if k.shown.is_empty() && !k.recalled => return Ok(()),
            // Після обірваного запису копія вже не те, що було спочатку.
            Details::Keyboard(k) if k.unsure.iter().any(|w| *w != WriteKind::KeyboardScreen) => {
                return Ok(());
            }
            Details::Keyboard(k) => {
                let known = if k.recalled {
                    k.clone()
                } else {
                    KeyboardDetails::default()
                };
                read = Details::Keyboard(KeyboardDetails {
                    confirmed: false,
                    shown: k.shown.clone(),
                    elsewhere: false,
                    ..known
                });
                &read
            }
            // Змінити там нічого не можна, тож і зберігати нічого.
            Details::Basic => return Ok(()),
            other => other,
        };
        originals::keep(self.store.folder(), state.device, id, details).map_err(|_| ())
    }

    /// Ставить зміну в чергу пристрою. `confirmed` - власник щойно погодився саме на неї.
    /// Помилка тут означає, що до пристрою нічого не пішло; як закінчився запис, видно у `writes`.
    pub fn apply(
        self: &Arc<Self>,
        device: DeviceId,
        change: Change,
        confirmed: bool,
    ) -> Result<(), &'static str> {
        let now = self.inner().devices.get(&device).and_then(|d| d.connection);
        self.apply_over(device, change, confirmed, now)
    }

    /// `over` - з'єднання, яке бачив власник, коли натискав. Через інше не пишемо.
    pub fn apply_over(
        self: &Arc<Self>,
        device: DeviceId,
        mut change: Change,
        confirmed: bool,
        over: Option<Connection>,
    ) -> Result<(), &'static str> {
        if device.kind != change.family() {
            return Err(ErrorCode::Invalid.code());
        }
        if !self.inner().devices.contains_key(&device) {
            return Err(ErrorCode::NotFound.code());
        }
        let mut only = None;
        if change == (Change::Find { on: false }) {
            self.inner().stops_left = STOP_TRIES;
        }
        match (&change, change.write_kind()) {
            // Гучний звук вимикаємо за будь-яких умов.
            (Change::Find { on: false }, _) | (_, None) => {}
            (_, Some(write)) => {
                self.allow(device, &mut change, write, confirmed, over)?;
                only = over;
            }
        }
        if change == Change::Disconnect && self.is_ringing() {
            // Саме відключення поставить у чергу `finished`.
            self.inner().leaving = true;
            return self.apply(device, Change::Find { on: false }, false);
        }
        self.enqueue(device, change, only)
    }

    /// Без умов: їх перевіряє `apply`.
    fn enqueue(
        self: &Arc<Self>,
        device: DeviceId,
        change: Change,
        over: Option<Connection>,
    ) -> Result<(), &'static str> {
        change.check(device).map_err(ErrorCode::code)?;
        let worker = self.worker(device).ok_or(ErrorCode::Io.code())?;
        let seen = {
            let mut inner = self.inner();
            if inner.closing {
                return Err(WAIT);
            }
            let known = inner.devices.get(&device);
            let seen = known.ok_or(ErrorCode::NotFound.code())?.details.clone();
            let waiting = inner.waiting.entry(device).or_default();
            // Друге натискання не має писати в ту саму пам'ять ще раз.
            if device.kind == DeviceKind::Keyboard && *waiting > 0 {
                return Err(WAIT);
            }
            *waiting += 1;
            if *waiting == 1 {
                let status = WriteStatus {
                    state: WriteState::Pending,
                    error: None,
                };
                inner.writes.insert(device, status);
            }
            inner.find_queued += u32::from(change == Change::Find { on: true });
            seen
        };
        self.emit(Event::Changed);
        let hub = Arc::downgrade(self);
        worker.change(change.clone(), over, seen, move |result| {
            if let Some(hub) = hub.upgrade() {
                hub.finished(device, &change, over, result);
            }
        });
        Ok(())
    }

    /// Усі умови, без яких команда запису не йде до пристрою (CLAUDE.md, правила безпеки).
    fn allow(
        &self,
        device: DeviceId,
        change: &mut Change,
        write: WriteKind,
        confirmed: bool,
        over: Option<Connection>,
    ) -> Result<(), &'static str> {
        let kind = device.kind;
        self.check_conflicts();
        let (state, conflict, known) = {
            let inner = self.inner();
            let state = inner.devices.get(&device).cloned();
            let state = state.ok_or(ErrorCode::NotFound.code())?;
            let known = inner.settings.consents.get(&device);
            let known = known.is_some_and(|c| c.over(device, state.connection).contains(&write));
            let family = catalog::of(device).map(|s| s.family);
            let conflict = inner.conflicts.iter().any(|c| Some(c.family) == family);
            (state, conflict, known)
        };
        if conflict {
            return Err(ErrorCode::Conflict.code());
        }
        if state.connection != over {
            return Err(ErrorCode::Moved.code());
        }
        match (state.connection, &state.details) {
            (Some(Connection::Bluetooth), _) if kind != DeviceKind::Buds => {
                return Err(ErrorCode::OverBluetooth.code());
            }
            (Some(Connection::Dongle), Some(Details::Keyboard(k))) if !k.confirmed => {
                return Err(ErrorCode::NeedCable.code());
            }
            _ => {}
        }
        let (Some(id), Some(details)) = (&state.id, &state.details) else {
            return Err(ErrorCode::NotFound.code());
        };
        self.keep_original(&state).map_err(|()| NOT_SAVED)?;
        // Там, де запис обірвався, початкового вже немає: можна лише записати те саме знову.
        let broken =
            matches!(details, Details::Keyboard(k) if k.confirmed && k.unsure.contains(&write));
        let original = match originals::load(self.store.folder(), device, id) {
            Some(original) => original,
            None if broken => details.clone(),
            None if kind == DeviceKind::Keyboard => return Err(ErrorCode::NeedRead.code()),
            None => return Err(NOT_SAVED),
        };
        if let (Change::RestoreButtons { saved }, Details::Mouse(m)) = (&mut *change, &original) {
            saved.clone_from(&m.buttons);
        }
        if !broken && !change.is_saved_in(&original) {
            return Err(match kind {
                DeviceKind::Keyboard => ErrorCode::NeedRead.code(),
                _ => NOT_SAVED,
            });
        }
        // Відновлення торкнулося б і кнопки муту.
        if matches!(change, Change::RestoreButtons { .. }) && !known {
            return Err(OTHER_BUTTON);
        }
        // Кнопка зі своєю дією, як-от мут у Discord, не може бути першою, на якій пробують запис.
        if let (Change::Button { button, .. }, Details::Mouse(m), false) =
            (&*change, details, known)
        {
            let plain = matches!(
                m.button(*button).map(|b| b.action),
                Some(
                    ButtonAction::Click { .. }
                        | ButtonAction::DpiUp
                        | ButtonAction::DpiDown
                        | ButtonAction::DpiCycle
                )
            );
            if !plain {
                return Err(OTHER_BUTTON);
            }
        }
        // Про гучний звук і скидання попереджаємо щоразу, про решту - перед першим записом такого типу.
        let ask = match change {
            Change::Find { on } => *on,
            Change::ResetKeyboard => true,
            _ => !known,
        };
        if ask && !confirmed {
            return Err(CONSENT);
        }
        Ok(())
    }

    fn finished(
        self: &Arc<Self>,
        device: DeviceId,
        change: &Change,
        over: Option<Connection>,
        result: Result<bool, ErrorCode>,
    ) {
        // Без справжнього запису команда лишається неперевіреною.
        if let (Ok(true), Some(write)) = (result, change.write_kind()) {
            let _ = self.change(|s| {
                s.consents
                    .entry(device)
                    .or_default()
                    .add(device, over, write);
            });
        }
        let mut next = None;
        {
            let mut inner = self.inner();
            let waiting = inner.waiting.entry(device).or_default();
            *waiting = waiting.saturating_sub(1);
            let last = *waiting == 0;
            match result {
                Err(error) => {
                    let status = WriteStatus {
                        state: WriteState::Failed,
                        error: Some(error),
                    };
                    inner.writes.insert(device, status);
                }
                // Під'єднання видно зі стану самого пристрою.
                Ok(_) if last && change.write_kind().is_none() => {
                    inner.writes.remove(&device);
                }
                Ok(_) if last => {
                    if let Some(status) = inner.writes.get_mut(&device)
                        && status.state == WriteState::Pending
                    {
                        status.state = WriteState::Applied;
                    }
                }
                Ok(_) => {}
            }
            // Команди завершуються в тому самому порядку, в якому стояли в черзі. Відключення звук
            // не доводить: якщо вимкнути не вдалося, повторимо після повернення навушників.
            match (change, result) {
                (Change::Find { on: true }, _) => {
                    inner.find_queued = inner.find_queued.saturating_sub(1);
                    if matches!(result, Ok(_) | Err(ErrorCode::Timeout | ErrorCode::Io)) {
                        inner.sounding = true;
                        inner.stops_left = STOP_TRIES;
                    }
                }
                (Change::Find { on: false }, Ok(_)) => inner.sounding = false,
                // Навушників немає: команда не пішла, спроба не рахується.
                (Change::Find { on: false }, Err(ErrorCode::NotFound)) => {}
                (Change::Find { on: false }, Err(_)) => {
                    inner.stops_left = inner.stops_left.saturating_sub(1);
                }
                _ => {}
            }
            if inner.leaving && *change == (Change::Find { on: false }) {
                let again = !matches!(result, Ok(_) | Err(ErrorCode::NotFound));
                next = if again && inner.stops_left > 0 {
                    Some(Change::Find { on: false })
                } else {
                    inner.leaving = false;
                    Some(Change::Disconnect)
                };
            }
        }
        if let Some(next) = next {
            let _ = self.enqueue(device, next, None);
        }
        self.emit(Event::Changed);
        if *change == (Change::Find { on: true }) && self.is_ringing() {
            let hub = Arc::downgrade(self);
            std::thread::spawn(move || {
                let start = Instant::now();
                loop {
                    std::thread::sleep(FIND_CHECK);
                    match hub.upgrade().filter(|h| h.is_ringing()) {
                        Some(hub) => hub.watch_sound(start.elapsed()),
                        None => return,
                    }
                }
            });
        }
    }

    /// Вимикає звук, коли вийшов час, навушник вдягли або попередня спроба не вдалася. Пробує, лише
    /// коли навушники на зв'язку, тож спроби не витрачаються, поки їх немає.
    fn watch_sound(self: &Arc<Self>, elapsed: Duration) {
        let buds = SOUNDING;
        let (link, busy, left) = {
            let inner = self.inner();
            let busy = inner.waiting.get(&buds).is_some_and(|n| *n > 0);
            (inner.devices[&buds].link, busy, inner.stops_left)
        };
        if busy || left == 0 {
            return;
        }
        let due = elapsed >= FIND_TIME || left < STOP_TRIES || self.is_worn();
        if link == Link::Ready && due {
            let _ = self.enqueue(buds, Change::Find { on: false }, None);
        } else if link != Link::Absent
            && elapsed < FIND_WATCH
            && let Some(worker) = self.worker(buds)
        {
            worker.refresh();
        }
    }

    fn is_ringing(&self) -> bool {
        self.inner().ringing()
    }

    fn is_worn(&self) -> bool {
        matches!(
            &self.inner().devices[&SOUNDING].details,
            Some(Details::Buds(b)) if b.worn == Some(true)
        )
    }

    /// Перед виходом: без програми звук пошуку вже ніхто не вимкне.
    pub fn quiet(self: &Arc<Self>) {
        let Some(worker) = self.worker(SOUNDING) else {
            return;
        };
        let start = Instant::now();
        for _ in 0..STOP_TRIES {
            let left = QUIET_TIME.saturating_sub(start.elapsed());
            if !self.is_ringing() || left.is_zero() {
                return;
            }
            let (done, wait) = channel();
            let hub = self.clone();
            let off = Change::Find { on: false };
            worker.change(off.clone(), None, None, move |result| {
                hub.finished(SOUNDING, &off, None, result);
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(left);
        }
    }

    pub fn hotkey(self: &Arc<Self>, action: HotkeyAction) -> Result<(), &'static str> {
        let device = DeviceId::ENCO;
        let state = self.inner().devices[&device].clone();
        let change = match (action, &state.details) {
            (HotkeyAction::Connect, _) if state.link == Link::Ready => Change::Disconnect,
            (HotkeyAction::Connect, _) => Change::Connect,
            (HotkeyAction::Noise, Some(Details::Buds(b))) => Change::Noise {
                mode: next_noise(b.noise, b.hold_cycle.as_deref()),
            },
            (HotkeyAction::Noise, _) => return Err(ErrorCode::NotFound.code()),
        };
        self.apply(device, change, false)
    }

    pub fn set_hotkeys_taken(&self, taken: Vec<HotkeyAction>) {
        let changed = std::mem::replace(&mut self.inner().hotkeys_taken, taken.clone()) != taken;
        if changed {
            self.emit(Event::Changed);
        }
    }

    pub fn set_helpers_taken(&self, taken: Vec<u8>) {
        let changed = std::mem::replace(&mut self.inner().helpers_taken, taken.clone()) != taken;
        if changed {
            self.emit(Event::Changed);
        }
    }

    pub fn set_launch_failed(&self, failed: bool) {
        if std::mem::replace(&mut self.inner().launch_failed, failed) != failed {
            self.emit(Event::Changed);
        }
    }

    /// Дії кнопок миші, які треба виконувати. Імітація справжніх клавіш не чіпає.
    pub fn helpers_wanted(&self) -> Vec<hub_core::settings::Helper> {
        if self.mode.is_sim() {
            return vec![];
        }
        self.settings().helpers.list
    }

    /// Чи мають дії коліщатка працювати зараз. `fullscreen` - активна програма займає весь екран.
    pub fn wheel_wanted(&self, fullscreen: bool) -> Result<Wheel, WheelState> {
        let inner = self.inner();
        let wheel = inner.settings.wheel;
        // Коліщатко є лише в S75 Pro.
        let keyboard = inner.devices.get(&DeviceId::S75);
        let present = keyboard.is_some_and(|d| !matches!(d.link, Link::Absent | Link::Unknown));
        if !wheel.on {
            Err(WheelState::Off)
        } else if !present {
            Err(WheelState::NoKeyboard)
        } else if self.mode.is_sim() {
            Err(WheelState::Simulated)
        } else if wheel.pause_fullscreen && fullscreen {
            Err(WheelState::Paused)
        } else {
            Ok(wheel)
        }
    }

    /// Що зараз має показувати жива підсвітка. `locked` - комп'ютер заблоковано, `unlit` - монітор
    /// згас.
    pub fn live_wanted(&self, locked: bool, unlit: bool) -> Result<Plan, LiveState> {
        const KEYBOARD: DeviceId = DeviceId::S75;
        let inner = self.inner();
        let live = inner.settings.live;
        let plan = if (locked && live.dark_locked) || (unlit && live.dark_display) {
            Plan::Dark
        } else if live.mode != LiveMode::Off {
            Plan::Show(live)
        } else {
            return Err(LiveState::Off);
        };
        let state = &inner.devices[&KEYBOARD];
        let consents = inner.settings.consents.get(&KEYBOARD);
        if !consents.is_some_and(|c| c.main.contains(&WriteKind::KeyboardLive)) {
            Err(LiveState::Unchecked)
        } else if (state.link, state.connection) != (Link::Ready, Some(Connection::Cable)) {
            Err(LiveState::NoCable)
        } else if inner.conflicts.iter().any(|c| c.family == Family::Aula) {
            Err(LiveState::Taken)
        } else if matches!(&state.details, Some(Details::Keyboard(k)) if k.unsure.iter().any(|w| *w != WriteKind::KeyboardScreen))
        {
            Err(LiveState::Unfinished)
        } else {
            Ok(plan)
        }
    }

    pub fn library(&self) -> MutexGuard<'_, Library> {
        self.library.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Якими кольорами клавіатура світить цієї миті. Лише читання.
    pub fn colors_now(&self, device: DeviceId) -> Result<Vec<KeyColor>, &'static str> {
        const PATIENCE: Duration = Duration::from_secs(2);
        {
            let inner = self.inner();
            // Запис на екран триває хвилинами: прохання лише зібралися б у черзі.
            if inner.closing || inner.waiting.get(&device).is_some_and(|n| *n > 0) {
                return Err(WAIT);
            }
            let family = catalog::of(device).map(|s| s.family);
            if inner.conflicts.iter().any(|c| Some(c.family) == family) {
                return Err(ErrorCode::Conflict.code());
            }
        }
        let worker = self.worker(device).ok_or(ErrorCode::NotFound.code())?;
        worker.glance(PATIENCE).map_err(ErrorCode::code)
    }

    /// Починає спочатку: старі невдачі вже не рахуються.
    pub fn live_anew(&self) {
        if let Some(w) = self.worker(DeviceId::S75) {
            w.live_anew();
        }
    }

    /// Повертає, скільки кадрів поспіль не вийшло.
    pub fn live_frame(&self, frame: Frame) -> u32 {
        let worker = self.worker(DeviceId::S75);
        worker.map_or(0, |w| w.live(frame))
    }

    pub fn set_live_state(&self, state: LiveState) {
        if std::mem::replace(&mut self.inner().live_state, state) != state {
            self.emit(Event::Changed);
        }
    }

    pub fn set_wheel_state(&self, state: WheelState) {
        if std::mem::replace(&mut self.inner().wheel_state, state) != state {
            self.emit(Event::Changed);
        }
    }

    /// Змінює сценарій імітації. Для справжніх пристроїв нічого не робить.
    pub fn set_scenario(self: &Arc<Self>, device: DeviceId, scenario: Scenario) {
        let Some(handle) = self.mode.sim(device) else {
            return;
        };
        handle.set(scenario);
        if let Some(worker) = self.worker(device) {
            worker.refresh();
        }
        self.scan();
        self.emit(Event::Changed);
    }
}

/// Наступний режим серед тих, які перемикає й утримання на навушнику.
fn next_noise(now: Option<NoiseMode>, cycle: Option<&[NoiseMode]>) -> NoiseMode {
    // Прозорість із голосом програма не вмикає.
    let mut modes = cycle.unwrap_or_default().to_vec();
    modes.retain(|m| *m != NoiseMode::TransparencyVoice);
    if modes.len() < 2 {
        modes = vec![NoiseMode::Cancelling, NoiseMode::Transparency];
    }
    let at = modes.iter().position(|m| Some(*m) == now);
    modes[at.map_or(0, |i| (i + 1) % modes.len())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::settings::PressAction;
    use hub_core::{Click, MouseButton, MouseDetails};
    use hub_core::{KeyAction, KeyBind, Layer};
    use serde_json::json;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    fn hub(name: &str, sim: &str) -> (Arc<Hub>, Receiver<Event>) {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-hub")
            .join(name);
        let _ = std::fs::remove_dir_all(&folder);
        let hub = Arc::new(Hub::new(Mode::parse(sim).unwrap(), folder));
        let (tx, rx) = channel();
        hub.start(Box::new(move |e| {
            let _ = tx.send(e);
        }));
        (hub, rx)
    }

    fn wait(hub: &Hub, what: &str, ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let start = Instant::now();
        loop {
            let s = hub.snapshot();
            if ready(&s) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn link(s: &Snapshot, device: DeviceId) -> Link {
        s.devices.iter().find(|d| d.device == device).unwrap().link
    }

    /// Прочитано цілком: мишу видно ще до того, як відомі її налаштування.
    fn known(s: &Snapshot, device: DeviceId) -> bool {
        let d = s.devices.iter().find(|d| d.device == device).unwrap();
        d.link == Link::Ready && d.details.is_some()
    }

    #[test]
    fn the_wheel_waits_for_the_owner_and_the_keyboard() {
        const KEYBOARD: DeviceId = DeviceId::S75;
        let (hub, _rx) = hub("wheel", "keyboard");
        wait(&hub, "ready", |s| link(s, KEYBOARD) == Link::Ready);
        assert_eq!(hub.wheel_wanted(false), Err(WheelState::Off));
        let patch = json!({"wheel": {"on": true, "press": "mute"}});
        hub.patch(patch.as_object().unwrap().clone()).unwrap();
        let wheel = hub.settings().wheel;
        assert_eq!(
            (wheel.press, wheel.pause_fullscreen),
            (PressAction::Mute, true)
        );
        // Імітація справжніх клавіш не чіпає.
        assert_eq!(hub.wheel_wanted(false), Err(WheelState::Simulated));
        hub.set_scenario(KEYBOARD, Scenario::Absent);
        wait(&hub, "absent", |s| link(s, KEYBOARD) == Link::Absent);
        assert_eq!(hub.wheel_wanted(false), Err(WheelState::NoKeyboard));
    }

    /// Дві клавіатури водночас: у кожної свої дані, згоди, файли та стан запису.
    #[test]
    fn two_keyboards_work_side_by_side() {
        const MINI: DeviceId = DeviceId::HUNTSMAN;
        let (hub, _rx) = hub("two-keyboards", "keyboard,huntsman,k235");
        let s = wait(&hub, "ready", |s| {
            [DeviceId::S75, MINI, DeviceId::K235]
                .iter()
                .all(|id| link(s, *id) == Link::Ready)
        });
        assert_eq!(s.devices.len(), 5);
        assert_eq!(s.settings.popup.len(), 5);
        let over = Some(Connection::Cable);
        let bright = Change::ChromaBrightness { level: 10 };
        let light = Change::Lighting {
            lighting: hub_core::Lighting {
                mode: 1,
                color: [1, 2, 3],
                colorful: false,
                brightness: 3,
                speed: 3,
                direction: 0,
            },
            again: false,
        };
        // Зміна не за адресою не доходить, а K235 не приймає жодної.
        for (device, change) in [
            (DeviceId::S75, &bright),
            (MINI, &light),
            (DeviceId::K235, &bright),
            (DeviceId::K235, &light),
        ] {
            let result = hub.apply_over(device, change.clone(), true, over);
            assert!(result.is_err(), "{device}");
        }
        // Згода на одну клавіатуру для другої не діє.
        for (device, change) in [(DeviceId::S75, &light), (MINI, &bright)] {
            let asked = hub.apply_over(device, change.clone(), false, over);
            assert_eq!(asked, Err(CONSENT));
        }
        assert!(hub.snapshot().writes.is_empty());
        // Обидві пишуть одночасно: чекати одна на одну їм не треба.
        hub.apply_over(DeviceId::S75, light, true, over).unwrap();
        hub.apply_over(MINI, bright.clone(), true, over).unwrap();
        let done = |s: &Snapshot, id| {
            s.writes
                .get(&id)
                .is_some_and(|w| w.state == WriteState::Applied)
        };
        let s = wait(&hub, "written", |s| done(s, DeviceId::S75) && done(s, MINI));
        let consents = |id| s.settings.consents[&id].main.clone();
        assert_eq!(consents(DeviceId::S75), [WriteKind::KeyboardLight]);
        assert_eq!(consents(MINI), [WriteKind::ChromaBrightness]);
        let mini = s.devices.iter().find(|d| d.device == MINI).unwrap();
        assert!(matches!(&mini.details, Some(Details::Chroma(c)) if c.brightness == Some(10)));
        // Ефект - окремий тип запису, тож і згода окрема.
        let effect = Change::ChromaEffect {
            effect: hub_core::ChromaEffect {
                mode: hub_core::ChromaMode::Spectrum,
                colors: vec![],
                speed: 0,
                direction: 0,
            },
            again: false,
        };
        let asked = hub.apply_over(MINI, effect.clone(), false, over);
        assert_eq!(asked, Err(CONSENT));
        hub.apply_over(MINI, effect, true, over).unwrap();
        wait(&hub, "lit", |s| {
            s.settings.consents[&MINI]
                .main
                .contains(&WriteKind::ChromaEffect)
        });
        for id in [DeviceId::S75, MINI] {
            let file = hub.store.folder().join(format!("{}.json", id.file_name()));
            assert!(file.is_file(), "{id}");
        }
    }

    #[test]
    fn an_update_waits_for_writes_and_then_stops_them() {
        const MINI: DeviceId = DeviceId::HUNTSMAN;
        let (hub, _rx) = hub("update", "huntsman");
        wait(&hub, "ready", |s| link(s, MINI) == Link::Ready);
        hub.inner().waiting.insert(MINI, 1);
        assert!(!hub.stop_writes());
        hub.inner().waiting.clear();
        hub.inner().progress.insert(DeviceId::S75, 40);
        assert!(!hub.stop_writes());
        hub.inner().progress.clear();
        assert!(hub.stop_writes());
        let game = |on| {
            let change = Change::ChromaGame { on };
            hub.apply_over(MINI, change, true, Some(Connection::Cable))
        };
        assert_eq!(game(true), Err(WAIT));
        assert!(hub.snapshot().writes.is_empty());
        // Інсталятор не запустився: програма працює далі.
        hub.allow_writes();
        assert_eq!(game(true), Ok(()));
    }

    #[test]
    fn untested_models_come_and_go_but_keep_their_settings() {
        const MINI: DeviceId = DeviceId::HUNTSMAN;
        let (hub, _rx) = hub("come-and-go", "mouse,huntsman");
        wait(&hub, "ready", |s| link(s, MINI) == Link::Ready);
        let here = |s: &Snapshot| s.devices.iter().any(|d| d.device == MINI);
        let _ = hub.change(|s| s.popup.iter_mut().for_each(|d| d.shown = false));
        hub.set_scenario(MINI, Scenario::Absent);
        let s = wait(&hub, "gone", |s| !here(s));
        // Три пристрої власника лишаються, навіть від'єднані.
        assert_eq!((s.devices.len(), s.settings.popup.len()), (3, 4));
        let change = Change::ChromaGame { on: true };
        let result = hub.apply_over(MINI, change, true, Some(Connection::Cable));
        assert_eq!(result, Err(ErrorCode::NotFound.code()));
        hub.set_scenario(MINI, Scenario::Ready);
        let s = wait(&hub, "back", |s| here(s) && link(s, MINI) == Link::Ready);
        assert!(s.settings.popup.iter().all(|d| !d.shown));
        // Повернення типової панелі знову показує й знайдену клавіатуру.
        let _ = hub.change(|s| s.popup.clear());
        assert_eq!(hub.settings().popup.len(), 4);
    }

    #[test]
    fn a_bad_helper_changes_nothing() {
        let (hub, _rx) = hub("helpers", "mouse");
        let save = |key: u8, steps: Vec<serde_json::Value>| {
            let action = json!({"type": "macro", "macro": {"name": "a", "steps": steps}});
            let patch = json!({"helpers": {"list": [{"key": key, "action": action}]}});
            hub.patch(patch.as_object().unwrap().clone())
        };
        let press = |n: usize| -> Vec<serde_json::Value> {
            let kinds = ["down", "up"].into_iter().cycle();
            kinds
                .take(n * 2)
                .map(|t| json!({"type": t, "key": 4}))
                .collect()
        };
        save(0x73, press(500)).unwrap();
        let before = hub.settings().helpers;
        assert_eq!((before.list.len(), before.pause_fullscreen), (1, true));
        for (key, steps) in [(0x73, press(501)), (0x04, press(1)), (0x72, vec![])] {
            assert_eq!(save(key, steps), Err("settings"));
        }
        assert_eq!(hub.settings().helpers, before);
        // Імітація справжніх клавіш не забирає.
        assert!(hub.helpers_wanted().is_empty());
    }

    #[test]
    fn live_lighting_needs_a_test_and_the_cable() {
        const KEYBOARD: DeviceId = DeviceId::S75;
        let (hub, _rx) = hub("live", "keyboard");
        wait(&hub, "ready", |s| link(s, KEYBOARD) == Link::Ready);
        assert_eq!(hub.live_wanted(true, true), Err(LiveState::Off));
        let patch = json!({"live": {"mode": "music", "darkLocked": true, "speed": 99}});
        hub.patch(patch.as_object().unwrap().clone()).unwrap();
        assert_eq!(hub.settings().live.speed, 5);
        assert_eq!(hub.live_wanted(false, false), Err(LiveState::Unchecked));
        // Перша перевірка питає, а вдала запам'ятовується.
        let asked = hub.apply(KEYBOARD, Change::LiveTry, false);
        assert_eq!(asked, Err(CONSENT));
        hub.apply(KEYBOARD, Change::LiveTry, true).unwrap();
        wait(
            &hub,
            "tested",
            |s| matches!(s.writes.get(&KEYBOARD), Some(w) if w.state == WriteState::Applied),
        );
        assert!(matches!(hub.live_wanted(false, false), Ok(Plan::Show(_))));
        assert_eq!(hub.live_wanted(true, false), Ok(Plan::Dark));
        // Гасити з монітором власник не просив.
        assert!(matches!(hub.live_wanted(false, true), Ok(Plan::Show(_))));
        assert_eq!(hub.live_frame(dev_aula::live::dark()), 0);
        // Через донгл жива підсвітка не працює.
        hub.set_scenario(KEYBOARD, Scenario::Low);
        wait(&hub, "dongle", |s| {
            s.devices
                .iter()
                .any(|d| d.connection == Some(Connection::Dongle))
        });
        assert_eq!(hub.live_wanted(true, false), Err(LiveState::NoCable));
    }

    #[test]
    fn one_device_disappears_and_returns_without_touching_the_others() {
        let (hub, _rx) = hub("return", "mouse,buds,keyboard");
        let all = |l| move |s: &Snapshot| s.devices.iter().all(|d| d.link == l);
        wait(&hub, "all ready", all(Link::Ready));
        hub.set_scenario(DeviceId::ENCO, Scenario::Absent);
        let s = wait(&hub, "buds gone", |s| {
            link(s, DeviceId::ENCO) == Link::Absent
        });
        assert_eq!(
            (link(&s, DeviceId::DEATHADDER), link(&s, DeviceId::S75)),
            (Link::Ready, Link::Ready)
        );
        hub.set_scenario(DeviceId::ENCO, Scenario::Ready);
        wait(&hub, "all back", all(Link::Ready));
        assert!(hub.settings().seen == [DeviceId::S75]);
    }

    #[test]
    fn low_battery_is_reported_once_and_can_be_switched_off() {
        let (hub, rx) = hub("low", "mouse:low");
        wait(&hub, "mouse", |s| known(s, DeviceId::DEATHADDER));
        for _ in 0..3 {
            hub.refresh();
            std::thread::sleep(Duration::from_millis(30));
        }
        let lows = rx.try_iter().filter(|e| matches!(e, Event::Low(_))).count();
        assert_eq!(lows, 1);

        let (hub, rx) = self::hub("low-off", "none");
        hub.patch(json!({"lowBattery": false}).as_object().unwrap().clone())
            .unwrap();
        hub.set_scenario(DeviceId::DEATHADDER, Scenario::Low);
        wait(&hub, "mouse", |s| known(s, DeviceId::DEATHADDER));
        assert_eq!(
            rx.try_iter().filter(|e| matches!(e, Event::Low(_))).count(),
            0
        );
    }

    #[test]
    fn patch_changes_only_known_fields_and_survives_restart() {
        let (hub, _rx) = hub("patch", "none");
        let patch = |v: serde_json::Value| hub.patch(v.as_object().unwrap().clone());
        patch(json!({"theme": "dark", "lowThresholds": [5, 30, 30, 0, 200]})).unwrap();
        assert_eq!(hub.settings().low_thresholds, [30, 5]);
        assert!(patch(json!({"theme": "neon"})).is_err());
        assert!(patch(json!({"seen": ["keyboard/0C45:800A"]})).is_err());
        assert!(patch(json!({"nope": 1})).is_err());
        let again = Hub::new(
            Mode::parse("none").unwrap(),
            hub.store.folder().to_path_buf(),
        );
        assert_eq!(again.settings().theme, "dark");
    }

    #[test]
    fn a_failed_launch_is_shown_until_the_actions_change() {
        let (hub, _rx) = hub("launch", "none");
        hub.set_launch_failed(true);
        assert!(hub.snapshot().launch_failed);
        let patch = |json: serde_json::Value| json.as_object().unwrap().clone();
        hub.patch(patch(json!({"block": true}))).unwrap();
        assert!(hub.snapshot().launch_failed);
        hub.patch(patch(
            json!({"helpers": {"pauseFullscreen": true, "list": []}}),
        ))
        .unwrap();
        assert!(!hub.snapshot().launch_failed);
    }

    #[test]
    fn simulated_autostart_stays_in_memory() {
        let (hub, _rx) = hub("autostart", "none");
        hub.set_autostart(true).unwrap();
        assert!(hub.snapshot().autostart);
    }

    fn mouse(s: &Snapshot) -> &MouseDetails {
        s.devices
            .iter()
            .find_map(|d| match &d.details {
                Some(Details::Mouse(m)) => Some(m),
                _ => None,
            })
            .unwrap()
    }

    fn write_state(s: &Snapshot, device: DeviceId) -> Option<WriteState> {
        s.writes.get(&device).map(|w| w.state)
    }

    const MOUSE: DeviceId = DeviceId::DEATHADDER;
    const ORIGINAL: &str = "original-mouse-1532-009C.json";
    const HZ: Change = Change::Polling { hz: 500 };

    #[test]
    fn the_first_write_of_each_kind_needs_a_yes() {
        let (hub, _rx) = hub("consent", "mouse");
        wait(&hub, "mouse", |s| known(s, MOUSE));
        assert_eq!(hub.apply(MOUSE, HZ, false), Err(CONSENT));
        assert_eq!(write_state(&hub.snapshot(), MOUSE), None);
        hub.apply(MOUSE, HZ, true).unwrap();
        let s = wait(&hub, "applied", |s| {
            write_state(s, MOUSE) == Some(WriteState::Applied)
        });
        assert_eq!(mouse(&s).polling_hz, Some(500));
        assert_eq!(s.settings.consents[&MOUSE].main, [WriteKind::MousePolling]);
        // Далі той самий тип не питає, а інший - питає.
        hub.apply(MOUSE, Change::Polling { hz: 125 }, false)
            .unwrap();
        assert_eq!(
            hub.apply(MOUSE, Change::Idle { seconds: 60 }, false),
            Err(CONSENT)
        );
        // Інтерфейс не може дати згоду через налаштування.
        let patch = json!({"consents": {"mouse/1532:009C": {"main": ["mouseIdle"]}}});
        assert!(hub.patch(patch.as_object().unwrap().clone()).is_err());
    }

    #[test]
    fn the_keyboard_takes_one_confirmed_write_at_a_time() {
        const KEYBOARD: DeviceId = DeviceId::S75;
        let binds = |usage| Change::Keymap {
            layer: Layer::Fn,
            binds: vec![KeyBind {
                key: 0x2C,
                action: KeyAction::Media { usage },
            }],
            again: false,
        };
        let (radio, _rx) = hub("dongle", "keyboard:low");
        wait(&radio, "dongle", |s| link(s, KEYBOARD) == Link::Ready);
        assert_eq!(radio.apply(KEYBOARD, binds(0xCD), true), Err("needCable"));
        // Впізнана через кабель, далі через донгл: згоди окремі.
        radio.set_scenario(KEYBOARD, Scenario::Ready);
        wait(&radio, "cable", |s| s.settings.seen == [KEYBOARD]);
        radio.apply(KEYBOARD, binds(0xCD), true).unwrap();
        wait(&radio, "cable write", |s| {
            write_state(s, KEYBOARD) == Some(WriteState::Applied)
        });
        radio.set_scenario(KEYBOARD, Scenario::Low);
        let by = |c| {
            move |s: &Snapshot| {
                let k = s.devices.iter().find(|d| d.device == KEYBOARD).unwrap();
                k.connection == Some(c) && k.link == Link::Ready
            }
        };
        wait(&radio, "dongle again", by(Connection::Dongle));
        assert_eq!(radio.apply(KEYBOARD, binds(0xB5), false), Err(CONSENT));
        // Питання з'явилося ще на кабелі.
        let asked = Some(Connection::Cable);
        assert_eq!(
            radio.apply_over(KEYBOARD, binds(0xB5), true, asked),
            Err("moved")
        );
        radio.apply(KEYBOARD, binds(0xB5), true).unwrap();
        let s = wait(&radio, "dongle write", |s| {
            !s.settings.consents[&KEYBOARD].dongle.is_empty()
        });
        assert_eq!(
            s.settings.consents[&KEYBOARD].dongle,
            [WriteKind::KeyboardFn]
        );
        let patch = json!({"consents": {"keyboard/0C45:800A": {"dongle": ["keyboardLight"]}}});
        assert!(radio.patch(patch.as_object().unwrap().clone()).is_err());
        radio.set_scenario(KEYBOARD, Scenario::Bluetooth);
        wait(&radio, "bluetooth", by(Connection::Bluetooth));
        assert_eq!(
            radio.apply(KEYBOARD, binds(0xB6), true),
            Err("overBluetooth")
        );

        let (hub, _rx) = hub("keyboard", "keyboard");
        wait(&hub, "keyboard", |s| link(s, KEYBOARD) == Link::Ready);
        assert_eq!(hub.apply(KEYBOARD, binds(0xCD), false), Err(CONSENT));
        // Наче попередній запис ще в черзі.
        hub.inner().waiting.insert(KEYBOARD, 1);
        assert_eq!(hub.apply(KEYBOARD, binds(0xCD), true), Err(WAIT));
        hub.inner().waiting.clear();
        hub.apply(KEYBOARD, binds(0xCD), true).unwrap();
        let s = wait(&hub, "applied", |s| {
            write_state(s, KEYBOARD) == Some(WriteState::Applied)
        });
        assert_eq!(s.settings.consents[&KEYBOARD].main, [WriteKind::KeyboardFn]);
    }

    /// Мишу вже видно, а її налаштувань ще не прочитано: писати нема з чим звіряти.
    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let (hub, _rx) = hub("early", "mouse");
        wait(&hub, "mouse", |s| known(s, MOUSE));
        hub.inner().devices.get_mut(&MOUSE).unwrap().details = None;
        let result = hub.apply(MOUSE, HZ, true);
        assert_eq!(result, Err(ErrorCode::NotFound.code()));
        assert_eq!(write_state(&hub.snapshot(), MOUSE), None);
    }

    #[test]
    fn a_failed_write_gives_no_consent_and_says_why() {
        let (hub, _rx) = hub("failed", "mouse:refusing");
        wait(&hub, "mouse", |s| known(s, MOUSE));
        hub.apply(MOUSE, HZ, true).unwrap();
        let s = wait(&hub, "failed", |s| {
            write_state(s, MOUSE) == Some(WriteState::Failed)
        });
        assert_eq!(s.writes[&MOUSE].error, Some(ErrorCode::NotSupported));
        assert!(s.settings.consents.is_empty());
        assert_eq!(mouse(&s).polling_hz, Some(1000));
        assert_eq!(hub.apply(MOUSE, HZ, false), Err(CONSENT));
    }

    #[test]
    fn the_mute_button_is_not_the_first_to_change_and_originals_return() {
        let (hub, _rx) = hub("buttons", "mouse");
        let before = wait(&hub, "mouse", |s| known(s, MOUSE));
        let off = |button| Change::Button {
            button,
            action: ButtonAction::Click {
                button: Click::Middle,
            },
        };
        // Бокова передня в імітації має комбінацію клавіш.
        assert_eq!(
            hub.apply(MOUSE, off(MouseButton::Forward), true),
            Err(OTHER_BUTTON)
        );
        let applied = |what| {
            wait(&hub, what, |s| {
                write_state(s, MOUSE) == Some(WriteState::Applied)
            })
        };
        hub.apply(MOUSE, off(MouseButton::Back), true).unwrap();
        applied("back");
        hub.apply(MOUSE, off(MouseButton::Forward), false).unwrap();
        let s = applied("forward");
        assert_ne!(mouse(&s).buttons, mouse(&before).buttons);
        // Початкове лежить у файлі, тому повертається й після перезапуску програми.
        assert!(hub.store.folder().join(ORIGINAL).exists());
        hub.apply(MOUSE, Change::RestoreButtons { saved: vec![] }, false)
            .unwrap();
        assert_eq!(mouse(&applied("restored")).buttons, mouse(&before).buttons);
    }

    /// Згода на те саме значення нічого не перевірила, тому й нічого не дозволяє.
    #[test]
    fn a_change_that_wrote_nothing_does_not_unlock_the_mute_button() {
        let (hub, _rx) = hub("same", "mouse");
        wait(&hub, "mouse", |s| known(s, MOUSE));
        let back = Change::Button {
            button: MouseButton::Back,
            action: ButtonAction::Click {
                button: Click::Back,
            },
        };
        hub.apply(MOUSE, back, true).unwrap();
        let s = wait(&hub, "same", |s| {
            write_state(s, MOUSE) == Some(WriteState::Applied)
        });
        assert!(s.settings.consents.is_empty());
        let restore = Change::RestoreButtons { saved: vec![] };
        assert_eq!(hub.apply(MOUSE, restore, true), Err(OTHER_BUTTON));
    }

    #[test]
    fn simulated_data_has_its_own_folder() {
        assert!(hub_core::settings::data_dir(&Mode::parse("none").unwrap()).ends_with("sim"));
    }

    #[test]
    fn nothing_is_written_when_the_original_cannot_be_kept() {
        let (hub, _rx) = hub("not-saved", "mouse");
        wait(&hub, "mouse", |s| known(s, MOUSE));
        std::fs::write(hub.store.folder().join(ORIGINAL), "{ oops").unwrap();
        assert_eq!(hub.apply(MOUSE, HZ, true), Err(NOT_SAVED));
        assert_eq!(hub.apply(DeviceId::ENCO, Change::Connect, false), Ok(()));
        // Зміна для іншої родини чи невідомого пристрою нікуди не йде.
        assert_eq!(hub.apply(DeviceId::S75, HZ, true), Err("invalid"));
        let twin = DeviceId { number: 2, ..MOUSE };
        assert_eq!(hub.apply(twin, HZ, true), Err("notFound"));
    }

    #[test]
    fn earbuds_connect_and_change_modes_with_hotkeys() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("hotkeys", "buds:absent");
        wait(&hub, "absent", |s| link(s, buds) == Link::Absent);
        assert_eq!(hub.hotkey(HotkeyAction::Noise), Err("notFound"));
        hub.hotkey(HotkeyAction::Connect).unwrap();
        let s = wait(&hub, "ready", |s| {
            link(s, buds) == Link::Ready && s.writes.is_empty()
        });
        assert!(s.settings.consents.is_empty());
        assert_eq!(hub.hotkey(HotkeyAction::Noise), Err(CONSENT));
        hub.apply(
            buds,
            Change::Noise {
                mode: NoiseMode::Off,
            },
            true,
        )
        .unwrap();
        wait(&hub, "off", |s| {
            write_state(s, buds) == Some(WriteState::Applied)
        });
        hub.hotkey(HotkeyAction::Noise).unwrap();
        hub.hotkey(HotkeyAction::Connect).unwrap();
        wait(&hub, "gone", |s| link(s, buds) == Link::Absent);
    }

    #[test]
    fn the_noise_hotkey_follows_the_hold_cycle() {
        use NoiseMode::{Cancelling, Off, Transparency};
        let cycle = [Cancelling, Off];
        assert_eq!(next_noise(Some(Cancelling), Some(&cycle)), Off);
        assert_eq!(next_noise(Some(Off), Some(&cycle)), Cancelling);
        assert_eq!(next_noise(Some(Transparency), Some(&cycle)), Cancelling);
        assert_eq!(next_noise(Some(Cancelling), Some(&[Off])), Transparency);
        assert_eq!(next_noise(None, None), Cancelling);
    }

    #[test]
    fn the_loud_sound_asks_every_time_and_stops_before_quitting() {
        let (hub, _rx) = hub("find", "buds:refusing");
        wait(&hub, "buds", |s| link(s, DeviceId::ENCO) == Link::Ready);
        let find = |on| Change::Find { on };
        for _ in 0..2 {
            assert_eq!(hub.apply(DeviceId::ENCO, find(true), false), Err(CONSENT));
            hub.apply(DeviceId::ENCO, find(true), true).unwrap();
            // Вихід одразу після прохання: звук ще в черзі, але вже має бути вимкнений.
            assert!(hub.is_ringing());
            hub.quiet();
            assert!(!hub.is_ringing());
        }
    }

    #[test]
    fn the_sound_stops_despite_broken_data_and_before_disconnecting() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("find-stop", "buds:refusing");
        wait(&hub, "buds", |s| link(s, buds) == Link::Ready);
        hub.apply(buds, Change::Find { on: true }, true).unwrap();
        wait(&hub, "ringing", |s| {
            write_state(s, buds) == Some(WriteState::Applied)
        });
        let original = hub.store.folder().join("original-buds-063810.json");
        std::fs::write(original, "{ oops").unwrap();
        hub.apply(buds, Change::Disconnect, false).unwrap();
        let s = wait(&hub, "gone", |s| link(s, buds) == Link::Absent);
        assert!(!s.ringing);
        // У вухах звук не вмикається й не вважається ввімкненим.
        hub.set_scenario(buds, Scenario::Ready);
        wait(&hub, "back", |s| link(s, buds) == Link::Ready);
    }

    #[test]
    fn a_refused_sound_is_not_ringing() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("find-worn", "buds");
        wait(&hub, "buds", |s| link(s, buds) == Link::Ready);
        hub.apply(buds, Change::Find { on: true }, true).unwrap();
        let s = wait(&hub, "failed", |s| {
            write_state(s, buds) == Some(WriteState::Failed)
        });
        assert_eq!(s.writes[&buds].error, Some(ErrorCode::InEar));
        assert!(!s.ringing);
    }

    /// Зайве вимкнення в черзі не має скасувати захист нового звуку.
    #[test]
    fn a_new_sound_after_two_stops_is_still_guarded() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("find-again", "buds:refusing");
        wait(&hub, "buds", |s| link(s, buds) == Link::Ready);
        for on in [true, false, false, true] {
            hub.apply(buds, Change::Find { on }, true).unwrap();
            assert!(!on || hub.is_ringing());
        }
        let done = |s: &Snapshot| write_state(s, buds) == Some(WriteState::Applied);
        assert!(wait(&hub, "all", done).ringing);
        // Час ще не вийшов, потім вийшов.
        hub.watch_sound(Duration::ZERO);
        assert!(hub.is_ringing());
        hub.watch_sound(FIND_TIME);
        wait(&hub, "silent", |s| !s.ringing);
    }

    /// Навушники зникли, не підтвердивши вимкнення: вимикаємо, щойно вони повернулися.
    #[test]
    fn the_sound_is_stopped_once_the_earbuds_return() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("find-lost", "buds:refusing");
        wait(&hub, "buds", |s| link(s, buds) == Link::Ready);
        hub.apply(buds, Change::Find { on: true }, true).unwrap();
        wait(&hub, "on", |s| {
            write_state(s, buds) == Some(WriteState::Applied)
        });
        hub.set_scenario(buds, Scenario::Absent);
        wait(&hub, "lost", |s| link(s, buds) == Link::Absent);
        hub.apply(buds, Change::Disconnect, false).unwrap();
        // Вимкнути не вдалося, а відключення пройшло: звук усе ще вважаємо ввімкненим.
        wait(&hub, "both done", |s| write_state(s, buds).is_none());
        hub.watch_sound(FIND_TIME);
        assert!(hub.is_ringing());
        hub.set_scenario(buds, Scenario::Refusing);
        wait(&hub, "back", |s| link(s, buds) == Link::Ready);
        hub.watch_sound(FIND_TIME);
        wait(&hub, "silent", |s| !s.ringing);
    }

    /// Зв'язок збоїть, хоча Windows вважає навушники під'єднаними: сама програма пробує не більше
    /// трьох разів, а прохання власника діє завжди.
    #[test]
    fn the_program_stops_the_sound_at_most_three_times_by_itself() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("find-limit", "buds:refusing");
        wait(&hub, "buds", |s| link(s, buds) == Link::Ready);
        hub.apply(buds, Change::Find { on: true }, true).unwrap();
        wait(&hub, "on", |s| {
            write_state(s, buds) == Some(WriteState::Applied)
        });
        let left = || hub.inner().stops_left;
        assert_eq!(left(), STOP_TRIES);
        hub.set_scenario(buds, Scenario::Busy);
        wait(&hub, "failed", |s| link(s, buds) == Link::Failed);
        // Поки зв'язку немає, спроби не витрачаються.
        hub.watch_sound(FIND_TIME);
        assert_eq!((left(), hub.is_ringing()), (STOP_TRIES, true));
        for n in (0..STOP_TRIES).rev() {
            hub.enqueue(buds, Change::Find { on: false }, None).unwrap();
            wait(&hub, "tried", |_| left() == n);
        }
        hub.set_scenario(buds, Scenario::Refusing);
        wait(&hub, "back", |s| link(s, buds) == Link::Ready);
        hub.watch_sound(FIND_TIME);
        assert_eq!(hub.inner().waiting[&buds], 0);
        assert!(hub.is_ringing());
        hub.apply(buds, Change::Find { on: false }, false).unwrap();
        wait(&hub, "silent", |s| !s.ringing);
    }

    /// Відключення чекає, доки звук стихне: далі вимкнути його вже не вийде. Три невдалі спроби, і
    /// прохання власника все одно виконується.
    #[test]
    fn disconnecting_waits_for_the_sound_to_stop() {
        let buds = DeviceId::ENCO;
        let (hub, _rx) = hub("find-leave", "buds:refusing");
        wait(&hub, "buds", |s| link(s, buds) == Link::Ready);
        hub.apply(buds, Change::Find { on: true }, true).unwrap();
        wait(&hub, "on", |s| {
            write_state(s, buds) == Some(WriteState::Applied)
        });
        hub.set_scenario(buds, Scenario::Busy);
        wait(&hub, "failed", |s| link(s, buds) == Link::Failed);
        hub.apply(buds, Change::Disconnect, false).unwrap();
        wait(&hub, "gone", |s| link(s, buds) == Link::Absent);
        let inner = hub.inner();
        assert_eq!((inner.stops_left, inner.leaving), (0, false));
        assert!(inner.ringing());
    }
}
