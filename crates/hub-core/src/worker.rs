//! Один потік на пристрій. Він єдиний звертається до пристрою, тому дві команди водночас неможливі.

use crate::live::Frame;
use crate::{
    Change, Connection, Details, DeviceId, DeviceKind, DeviceState, ErrorCode, KeyColor, Link,
    Reading, unix_now,
};
use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub trait Device: Send {
    fn id(&self) -> DeviceId;
    /// Повне читання. Може тривати секунди: виконується в потоці пристрою.
    fn read(&mut self) -> Result<Reading, ErrorCode>;
    /// Швидка відповідь перед довгим читанням, щоб щойно під'єднаний пристрій з'явився одразу. Її
    /// подробиць не показуємо. `None` - читати цілком; помилка означає, що й читати нема чого.
    fn greet(&mut self) -> Result<Option<Reading>, ErrorCode> {
        Ok(None)
    }
    /// Одна зміна: прочитати поточне, записати, якщо воно інше, перечитати й порівняти.
    fn write(&mut self, _change: &Change) -> Result<Written, ErrorCode> {
        Err(ErrorCode::NotSupported)
    }
    /// Кадр живої підсвітки, у пам'ять не пишеться. `false` - пристрій зайнятий, кадр пропущено.
    fn live(&mut self, _frame: &Frame) -> Result<bool, ErrorCode> {
        Err(ErrorCode::NotSupported)
    }
    /// Наступне читання має піти до самого пристрою, навіть якщо щось уже відомо.
    fn forget(&mut self) {}
    /// Пристрій зараз змінює під'єднання: питати ще, навіть якщо подій від Windows немає.
    /// Має колись скінчитися, інакше відсутній пристрій опитувався б без кінця.
    fn unsettled(&self) -> bool {
        false
    }
    /// Кольори, якими клавіші світять цієї миті. Лише читання.
    fn glance(&mut self) -> Result<Vec<KeyColor>, ErrorCode> {
        Err(ErrorCode::NotSupported)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// Подробиці з перечитаним значенням. `None` - стан треба прочитати цілком.
    pub details: Option<Details>,
    /// Чи пішла команда запису. `false`, якщо в пристрої вже було таке саме значення.
    pub wrote: bool,
}

/// Одне читання. Замок спільний для всієї програми: навіть якщо старий потік пристрою ще не
/// завершився, новий чекає на нього. Збій у коді пристрою стає звичайною помилкою.
pub fn read(device: &mut dyn Device) -> Result<Reading, ErrorCode> {
    alone(device, |d| d.read())
}

fn write(device: &mut dyn Device, change: &Change) -> Result<Written, ErrorCode> {
    // Зміна не за адресою до пристрою не доходить.
    change.check(device.id())?;
    alone(device, |d| d.write(change))
}

fn alone<T>(
    device: &mut dyn Device,
    talk: impl FnOnce(&mut dyn Device) -> Result<T, ErrorCode>,
) -> Result<T, ErrorCode> {
    static BUSY: Mutex<BTreeMap<DeviceId, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    let busy = {
        let mut all = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        all.entry(device.id()).or_default().clone()
    };
    let _guard = busy.lock().unwrap_or_else(PoisonError::into_inner);
    catch_unwind(AssertUnwindSafe(|| talk(device))).unwrap_or(Err(ErrorCode::Io))
}

/// Як часто перевіряти без подій від Windows.
#[derive(Clone, Copy)]
pub struct Pace {
    pub ready: Duration,
    /// Коли спить або не відповів. Відсутній пристрій не опитуємо зовсім: чекаємо події.
    pub retry: Duration,
    /// Подія Windows приходить раніше, ніж пристрій готовий відповідати: питаємо ще. `first` - перша
    /// пауза, кожна наступна вдвічі довша, але не довша за `settle`.
    pub first: Duration,
    pub settle: Duration,
    /// Скільки разів ще спитати після події, якщо пристрій не відповів.
    pub tries: u32,
}

impl Pace {
    /// Кожна спроба до навушників відкриває й закриває канал Bluetooth, тож питаємо їх рідше.
    pub fn of(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::Buds => Self {
                first: Duration::from_secs(1),
                tries: 4,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    /// Пауза перед наступною спробою, коли їх лишилося `again`.
    fn pause(&self, again: u32) -> Duration {
        let past = self.tries.saturating_sub(again).min(16);
        (self.first * (1 << past)).min(self.settle)
    }
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            ready: Duration::from_secs(300),
            retry: Duration::from_secs(120),
            first: Duration::from_millis(250),
            settle: Duration::from_secs(4),
            tries: 6,
        }
    }
}

type Done = Box<dyn FnOnce(Result<bool, ErrorCode>) + Send>;

enum Command {
    Refresh,
    Change(Change, Option<Connection>, Option<Box<Details>>, Done),
    /// Кадр лежить у `Live`.
    Frame,
    Glance(Seen),
    Stop,
}

type Seen = Sender<Result<Vec<KeyColor>, ErrorCode>>;

/// Найновіший кадр живої підсвітки. Старіший, якого ще не надіслано, вже нікому не потрібен.
#[derive(Default)]
struct Live {
    frame: Mutex<Option<Frame>>,
    /// Скільки кадрів поспіль не вийшло.
    failures: AtomicU32,
}

pub struct Worker {
    live: Arc<Live>,
    /// Власник просить прочитати все наново.
    anew: Arc<AtomicBool>,
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// `report` викликається з потоку пристрою лише тоді, коли стан змінився.
    pub fn spawn(
        mut device: Box<dyn Device>,
        pace: Pace,
        mut report: impl FnMut(DeviceState) + Send + 'static,
    ) -> Self {
        let (commands, inbox) = channel();
        let live = Arc::new(Live::default());
        let shown = live.clone();
        let anew = Arc::new(AtomicBool::new(false));
        let asked = anew.clone();
        let body = move || {
            let mut state = DeviceState::new(device.id());
            let mut again = pace.tries;
            // Раз на подію: якщо далі читання не вдається, стан не блимає.
            let mut greeted = false;
            let mut queue = VecDeque::new();
            loop {
                if asked.swap(false, Ordering::Relaxed) {
                    device.forget();
                }
                let greeting = if state.details.is_none() {
                    alone(device.as_mut(), |d| d.greet())
                } else {
                    Ok(None)
                };
                let result = match greeting {
                    Ok(first) => {
                        if let Some(first) = first.filter(|_| !greeted) {
                            greeted = true;
                            let before = state.clone();
                            state.apply(Ok(first), unix_now());
                            state.details = None;
                            if state != before {
                                report(state.clone());
                            }
                        }
                        read(device.as_mut())
                    }
                    Err(error) => Err(error),
                };
                let checked = Instant::now();
                let before = state.clone();
                state.apply(result, unix_now());
                if state != before {
                    report(state.clone());
                }
                loop {
                    let settling = state.link != Link::Ready && (again > 0 || device.unsettled());
                    let settling = settling.then(|| pace.pause(again));
                    match wait(&inbox, &mut queue, state.link, settling, pace, checked) {
                        Wake::Stop => return,
                        Wake::Event => (again, greeted) = (pace.tries, false),
                        Wake::Time => again = again.saturating_sub(1),
                        Wake::Frame => {
                            let frame = shown
                                .frame
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .take();
                            // Стан від кадру не змінюється, тож і перечитувати нічого.
                            if let Some(frame) = frame.filter(|_| state.link == Link::Ready) {
                                match alone(device.as_mut(), |d| d.live(&frame)) {
                                    Ok(true) => shown.failures.store(0, Ordering::Relaxed),
                                    // Пропущений нічого не доводить.
                                    Ok(false) => {}
                                    Err(_) => {
                                        shown.failures.fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                            }
                            continue;
                        }
                        Wake::Glance(seen) => {
                            let colors = if state.link == Link::Ready {
                                alone(device.as_mut(), |d| d.glance())
                            } else {
                                Err(state.error.unwrap_or(ErrorCode::NotFound))
                            };
                            let _ = seen.send(colors);
                            continue;
                        }
                        Wake::Change(change, over, seen, done) => {
                            // Поки зміна чекала, пристрій могли перемкнути: згоди на це не було.
                            let moved = over.is_some() && state.connection != over;
                            let result = if moved {
                                Err(ErrorCode::Moved)
                            } else if let (Some(seen), Some(now)) = (&seen, &state.details)
                                && change.is_stale(seen, now)
                            {
                                Err(ErrorCode::Stale)
                            } else {
                                write(device.as_mut(), &change)
                            };
                            let wrote = result.as_ref().map(|w| w.wrote).map_err(|e| *e);
                            if let Ok(Written {
                                details: Some(details),
                                ..
                            }) = result
                            {
                                state.details = Some(details);
                                report(state.clone());
                                done(wrote);
                                continue;
                            }
                            // Після невдачі показуємо те, що пристрій має насправді.
                            done(wrote);
                            again = pace.tries;
                        }
                    }
                    break;
                }
            }
        };
        let thread = std::thread::spawn(body);
        Self {
            live,
            anew,
            commands,
            thread: Some(thread),
        }
    }

    /// Перечитати зараз. Кілька прохань підряд дають одне читання.
    pub fn refresh(&self) {
        let _ = self.commands.send(Command::Refresh);
    }

    /// Те саме, але пристрій віддає все, а не лише те, що могло змінитися саме.
    pub fn reread(&self) {
        self.anew.store(true, Ordering::Relaxed);
        self.refresh();
    }

    /// Нова спроба: старі невдачі вже не рахуються.
    pub fn live_anew(&self) {
        self.live.failures.store(0, Ordering::Relaxed);
    }

    /// Показує кадр, щойно пристрій вільний. Повертає, скільки кадрів поспіль не вийшло.
    pub fn live(&self, frame: Frame) -> u32 {
        let mut slot = self
            .live
            .frame
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Попередній ще чекає - отже, і прохання про нього вже в черзі.
        if slot.replace(frame).is_none() {
            let _ = self.commands.send(Command::Frame);
        }
        self.live.failures.load(Ordering::Relaxed)
    }

    /// Кольори клавіш цієї миті. Чекає на чергу пристрою, але не довше за `patience`.
    pub fn glance(&self, patience: Duration) -> Result<Vec<KeyColor>, ErrorCode> {
        let (seen, colors) = channel();
        let _ = self.commands.send(Command::Glance(seen));
        colors
            .recv_timeout(patience)
            .unwrap_or(Err(ErrorCode::Timeout))
    }

    /// Стає в чергу. `done` викликається з потоку пристрою один раз, коли зміну підтверджено або
    /// вона не вдалася; `Ok(false)` - таке значення вже було, запису не знадобилося. Сам потік
    /// невдалий запис не повторює. `over` - з'єднання, для якого дано згоду: через інше не пишемо.
    /// `seen` - дані, які власник бачив: чого він не бачив, те не стираємо.
    pub fn change(
        &self,
        change: Change,
        over: Option<Connection>,
        seen: Option<Details>,
        done: impl FnOnce(Result<bool, ErrorCode>) + Send + 'static,
    ) {
        let _ = self.commands.send(Command::Change(
            change,
            over,
            seen.map(Box::new),
            Box::new(done),
        ));
    }
}

enum Wake {
    Event,
    Change(Change, Option<Connection>, Option<Box<Details>>, Done),
    Frame,
    Glance(Seen),
    Time,
    Stop,
}

/// Чекає прохання або часу наступної перевірки.
fn wait(
    inbox: &Receiver<Command>,
    queue: &mut VecDeque<Command>,
    link: Link,
    settling: Option<Duration>,
    pace: Pace,
    checked: Instant,
) -> Wake {
    // Відлік від перевірки: інакше живі кадри чи погляди на кольори відкладали б її без кінця.
    let until = |pause: Duration| inbox.recv_timeout(pause.saturating_sub(checked.elapsed()));
    let first = match (link, settling) {
        _ if !queue.is_empty() => queue.pop_front().ok_or(RecvTimeoutError::Timeout),
        (_, Some(pause)) => until(pause),
        (Link::Absent, _) => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        (Link::Ready, _) => until(pace.ready),
        _ => until(pace.retry),
    };
    match first {
        Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => Wake::Stop,
        Err(RecvTimeoutError::Timeout) => Wake::Time,
        Ok(Command::Refresh) => {
            queue.extend(inbox.try_iter());
            if queue.iter().any(|c| matches!(c, Command::Stop)) {
                return Wake::Stop;
            }
            queue.retain(|c| !matches!(c, Command::Refresh));
            Wake::Event
        }
        Ok(Command::Frame) => Wake::Frame,
        Ok(Command::Glance(seen)) => Wake::Glance(seen),
        Ok(Command::Change(change, over, seen, done)) => Wake::Change(change, over, seen, done),
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        // Не чекаємо: читання Bluetooth може тривати секунди, а потік сам завершиться.
        self.thread.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::reading;

    const LONG: Duration = Duration::from_secs(5);

    /// Поки під'єднання змінюється, питаємо й після звичайних спроб, а потім лише чекаємо подій.
    #[test]
    fn a_device_that_is_still_leaving_is_asked_again() {
        struct Leaving(u32, Arc<AtomicU32>);
        impl Device for Leaving {
            fn id(&self) -> DeviceId {
                DeviceId::ENCO
            }
            fn read(&mut self) -> Result<Reading, ErrorCode> {
                self.0 = self.0.saturating_sub(1);
                self.1.fetch_add(1, Ordering::SeqCst);
                Err(ErrorCode::NotFound)
            }
            fn unsettled(&self) -> bool {
                self.0 > 0
            }
        }
        let reads = Arc::new(AtomicU32::new(0));
        let pace = Pace {
            ready: LONG,
            retry: LONG,
            first: Duration::from_millis(5),
            settle: Duration::from_millis(5),
            tries: 3,
        };
        let _worker = Worker::spawn(Box::new(Leaving(10, reads.clone())), pace, |_| {});
        let started = Instant::now();
        while reads.load(Ordering::SeqCst) < 10 && started.elapsed() < LONG {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(reads.load(Ordering::SeqCst), 10);
    }

    /// Віддає задані відповіді по черзі, остання повторюється. `None` - паніка в коді пристрою.
    struct Script(DeviceId, Mutex<Vec<Step>>, Vec<Change>);
    type Step = Option<Result<Reading, ErrorCode>>;

    impl Device for Script {
        fn id(&self) -> DeviceId {
            self.0
        }
        fn read(&mut self) -> Result<Reading, ErrorCode> {
            let next = {
                let mut all = self.1.lock().unwrap();
                if all.len() > 1 {
                    all.remove(0)
                } else {
                    all[0].clone()
                }
            };
            next.expect("scripted panic")
        }
        /// Червоний кадр не вдається.
        fn live(&mut self, frame: &Frame) -> Result<bool, ErrorCode> {
            if frame[0].color[0] == 255 {
                return Err(ErrorCode::Io);
            }
            Ok(true)
        }
        /// Вдається лише частота: решта змін - відмова.
        fn write(&mut self, change: &Change) -> Result<Written, ErrorCode> {
            self.2.push(change.clone());
            match change {
                Change::Polling { hz } => Ok(Written {
                    details: Some(Details::Mouse(crate::MouseDetails {
                        polling_hz: Some(*hz),
                        ..Default::default()
                    })),
                    wrote: true,
                }),
                _ => Err(ErrorCode::Refused),
            }
        }
    }

    fn run(
        script: Vec<Option<Result<Reading, ErrorCode>>>,
        pace: Pace,
    ) -> (Worker, Receiver<DeviceState>) {
        run_as(DeviceId::DEATHADDER, script, pace)
    }

    fn run_as(
        id: DeviceId,
        script: Vec<Option<Result<Reading, ErrorCode>>>,
        pace: Pace,
    ) -> (Worker, Receiver<DeviceState>) {
        let (tx, rx) = channel();
        let device = Script(id, Mutex::new(script), vec![]);
        let worker = Worker::spawn(Box::new(device), pace, move |s| {
            let _ = tx.send(s);
        });
        (worker, rx)
    }

    const NEVER: Pace = Pace {
        ready: Duration::from_secs(60),
        retry: Duration::from_secs(60),
        first: Duration::from_secs(60),
        settle: Duration::from_secs(60),
        tries: 3,
    };

    #[test]
    fn comes_back_after_disconnect_on_an_event() {
        let (w, rx) = run(
            vec![
                Some(Ok(reading(64))),
                Some(Err(ErrorCode::NotFound)),
                Some(Ok(reading(60))),
            ],
            NEVER,
        );
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
        w.refresh();
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Absent);
        w.refresh();
        assert_eq!(rx.recv_timeout(LONG).unwrap().battery[0].percent, 60);
    }

    /// Рахує прохання забути відоме.
    struct Counter(Arc<AtomicU32>, u8);

    impl Device for Counter {
        fn id(&self) -> DeviceId {
            DeviceId::S75
        }
        fn read(&mut self) -> Result<Reading, ErrorCode> {
            // Однаковий стан двічі не повідомляють.
            self.1 += 1;
            Ok(reading(self.1))
        }
        fn forget(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn only_the_owner_makes_a_device_forget() {
        let (tx, rx) = channel();
        let times = Arc::new(AtomicU32::new(0));
        let w = Worker::spawn(Box::new(Counter(times.clone(), 0)), NEVER, move |s| {
            let _ = tx.send(s);
        });
        rx.recv_timeout(LONG).unwrap();
        w.refresh();
        rx.recv_timeout(LONG).unwrap();
        assert_eq!(times.load(Ordering::Relaxed), 0);
        w.reread();
        rx.recv_timeout(LONG).unwrap();
        assert_eq!(times.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn retries_a_sleeping_device_by_itself() {
        let pace = Pace {
            ready: Duration::from_secs(60),
            retry: Duration::from_millis(10),
            first: Duration::from_millis(10),
            settle: Duration::from_millis(10),
            tries: 3,
        };
        let (_w, rx) = run(
            vec![Some(Err(ErrorCode::Asleep)), Some(Ok(reading(5)))],
            pace,
        );
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Asleep);
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
    }

    /// Подія прийшла раніше, ніж Windows справді під'єднала пристрій.
    #[test]
    fn asks_again_after_an_early_event() {
        let pace = Pace {
            first: Duration::from_millis(10),
            settle: Duration::from_millis(10),
            ..NEVER
        };
        let absent = || Some(Err(ErrorCode::NotFound));
        let (_w, rx) = run(vec![absent(), absent(), Some(Ok(reading(5)))], pace);
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Absent);
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
    }

    /// Перші спроби часті, щоб пристрій з'явився одразу, а разом вони чекають майже стільки, як раніше.
    #[test]
    fn first_attempts_come_quickly() {
        let pauses = |kind| {
            let pace = Pace::of(kind);
            let all = (0..=pace.tries).rev().map(|n| pace.pause(n).as_millis());
            all.collect::<Vec<_>>()
        };
        let quick = [250, 500, 1000, 2000, 4000, 4000, 4000];
        assert_eq!(pauses(DeviceKind::Mouse), quick);
        assert_eq!(pauses(DeviceKind::Buds), [1000, 2000, 4000, 4000, 4000]);
    }

    /// Вітається зарядом 7, а повне читання чекає, що скаже тест.
    struct Slow(
        Receiver<Result<Reading, ErrorCode>>,
        Result<u8, ErrorCode>,
        Arc<Mutex<Vec<&'static str>>>,
    );
    impl Device for Slow {
        fn id(&self) -> DeviceId {
            DeviceId::DEATHADDER
        }
        fn greet(&mut self) -> Result<Option<Reading>, ErrorCode> {
            self.2.lock().unwrap().push("greet");
            self.1.map(|percent| Some(reading(percent)))
        }
        fn read(&mut self) -> Result<Reading, ErrorCode> {
            let result = self.0.recv_timeout(LONG).unwrap_or(Err(ErrorCode::Timeout));
            self.2.lock().unwrap().push("read");
            result
        }
        fn write(&mut self, _: &Change) -> Result<Written, ErrorCode> {
            self.2.lock().unwrap().push("write");
            Err(ErrorCode::Refused)
        }
    }

    #[test]
    fn a_new_device_shows_before_the_long_read_ends() {
        let (go, wait) = channel();
        let (tx, rx) = channel();
        let done = Arc::new(Mutex::new(vec![]));
        let slow = Slow(wait, Ok(7), done.clone());
        let w = Worker::spawn(Box::new(slow), NEVER, move |s| {
            let _ = tx.send(s);
        });
        let next = || {
            let s = rx.recv_timeout(LONG).unwrap();
            (s.link, s.battery[0].percent, s.details.is_some())
        };
        assert_eq!(next(), (Link::Ready, 7, false));
        // Зміна, поставлена до кінця читання, чекає на нього.
        let (told, heard) = channel();
        w.change(Change::Polling { hz: 500 }, None, None, move |r| {
            let _ = told.send(r);
        });
        go.send(Ok(reading(8))).unwrap();
        assert_eq!(next(), (Link::Ready, 8, true));
        assert_eq!(heard.recv_timeout(LONG), Ok(Err(ErrorCode::Refused)));
        // Після невдалої зміни пристрій перечитується вже без привітання.
        go.send(Ok(reading(9))).unwrap();
        assert_eq!(next(), (Link::Ready, 9, true));
        assert_eq!(*done.lock().unwrap(), ["greet", "read", "write", "read"]);
    }

    /// Не привітався - довгого читання немає. Привітався, але не читається - стан не блимає.
    #[test]
    fn a_failed_greeting_or_read_is_shown_once() {
        let pace = Pace {
            first: Duration::from_millis(5),
            settle: Duration::from_millis(5),
            ..NEVER
        };
        for (greeting, links) in [
            (Err(ErrorCode::Asleep), vec![Link::Asleep]),
            (Ok(7), vec![Link::Ready, Link::Asleep]),
        ] {
            let (go, wait) = channel();
            let (tx, rx) = channel();
            let done = Arc::new(Mutex::new(vec![]));
            (0..9).for_each(|_| go.send(Err(ErrorCode::Asleep)).unwrap());
            let slow = Slow(wait, greeting, done.clone());
            let w = Worker::spawn(Box::new(slow), pace, move |s| {
                let _ = tx.send(s.link);
            });
            let start = Instant::now();
            let asked = |what| done.lock().unwrap().iter().filter(|d| **d == what).count();
            let last = if greeting.is_ok() { "read" } else { "greet" };
            while asked(last) < 4 && start.elapsed() < LONG {
                std::thread::sleep(Duration::from_millis(2));
            }
            drop(w);
            assert_eq!(asked("greet"), 4);
            assert_eq!(asked("read"), if greeting.is_ok() { 4 } else { 0 });
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), links);
        }
    }

    /// Кадри не перечитують пристрій, не стають у чергу один за одним і рахують невдачі поспіль.
    #[test]
    fn live_frames_replace_each_other() {
        let (w, rx) = run(vec![Some(Ok(reading(5)))], NEVER);
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
        let frame = |red| {
            let color = [red, 0, 0];
            vec![crate::KeyColor { key: 4, color }]
        };
        let until = |red, wanted: fn(u32) -> bool| {
            let start = std::time::Instant::now();
            while !wanted(w.live(frame(red))) {
                assert!(start.elapsed() < LONG);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        until(255, |failures| failures >= 10);
        until(0, |failures| failures == 0);
        until(255, |failures| failures > 0);
        for _ in 0..1000 {
            w.live(frame(0));
        }
        // Після всіх кадрів зміна йде одразу.
        let (tx, results) = channel();
        let change = Change::Polling { hz: 500 };
        w.change(change, None, None, move |r| tx.send(r).unwrap());
        assert_eq!(results.recv_timeout(LONG).unwrap(), Ok(true));
        w.live_anew();
    }

    /// Згода була для одного з'єднання, а поки зміна чекала, пристрій перейшов на інше.
    #[test]
    fn a_change_for_another_connection_never_reaches_the_device() {
        let (w, _rx) = run(vec![Some(Ok(reading(5)))], NEVER);
        let now = reading(5).connection;
        let other = [Connection::Cable, Connection::Dongle]
            .into_iter()
            .find(|c| *c != now);
        let (tx, results) = channel();
        for over in [other, Some(now)] {
            let tx = tx.clone();
            let change = Change::Polling { hz: 500 };
            w.change(change, over, None, move |r| tx.send(r).unwrap());
        }
        let next = || results.recv_timeout(LONG).unwrap();
        assert_eq!([next(), next()], [Err(ErrorCode::Moved), Ok(true)]);
    }

    /// Пристрій перечитали, поки власник натискав: того, чого він не бачив, не стираємо.
    #[test]
    fn a_change_made_over_old_data_is_not_sent() {
        let holding = |key| {
            let bind = crate::KeyBind {
                key,
                action: crate::KeyAction::Disabled,
            };
            let mut r = reading(5);
            r.details = Details::Keyboard(crate::KeyboardDetails {
                fn_layer: Some(vec![bind]),
                ..Default::default()
            });
            r
        };
        let (w, _rx) = run_as(DeviceId::S75, vec![Some(Ok(holding(4)))], NEVER);
        let (tx, results) = channel();
        for seen in [holding(5), holding(4)] {
            let tx = tx.clone();
            let change = Change::Keymap {
                layer: crate::Layer::Fn,
                binds: vec![],
                again: false,
            };
            w.change(change, None, Some(seen.details), move |r| {
                tx.send(r).unwrap();
            });
        }
        let next = || results.recv_timeout(LONG).unwrap();
        // Друга дійшла до пристрою, а він таких змін не вміє.
        assert_eq!(
            [next(), next()],
            [Err(ErrorCode::Stale), Err(ErrorCode::Refused)]
        );
    }

    #[test]
    fn a_change_for_another_family_never_reaches_the_device() {
        let (w, _rx) = run_as(DeviceId::ENCO, vec![Some(Ok(reading(5)))], NEVER);
        let (tx, results) = channel();
        w.change(Change::Polling { hz: 500 }, None, None, move |r| {
            tx.send(r).unwrap();
        });
        assert_eq!(results.recv_timeout(LONG), Ok(Err(ErrorCode::Invalid)));
    }

    #[test]
    fn changes_wait_in_the_queue_and_none_is_lost() {
        let (w, rx) = run(vec![Some(Ok(reading(5)))], NEVER);
        let (tx, results) = channel();
        let ask = |change: Change| {
            let tx = tx.clone();
            w.change(change, None, None, move |r| tx.send(r).unwrap());
        };
        w.refresh();
        ask(Change::Polling { hz: 500 });
        w.refresh();
        ask(Change::Idle { seconds: 60 });
        // Неприпустиме значення до пристрою не доходить.
        ask(Change::Idle { seconds: 5 });
        let next = || results.recv_timeout(LONG).unwrap();
        assert_eq!(
            [next(), next(), next()],
            [Ok(true), Err(ErrorCode::Refused), Err(ErrorCode::Invalid)]
        );
        let states: Vec<_> = rx.try_iter().collect();
        assert!(
            states.iter().any(
                |s| matches!(&s.details, Some(Details::Mouse(m)) if m.polling_hz == Some(500))
            )
        );
    }

    #[test]
    fn a_panic_in_a_driver_is_an_error_not_a_dead_thread() {
        let (w, rx) = run(vec![None, Some(Ok(reading(5)))], NEVER);
        assert_eq!(rx.recv_timeout(LONG).unwrap().error, Some(ErrorCode::Io));
        w.refresh();
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
    }
}
