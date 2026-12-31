//! Один потік на пристрій. Він єдиний звертається до пристрою, тому дві команди водночас неможливі.

use crate::{DeviceKind, DeviceState, ErrorCode, Link, Reading, unix_now};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

pub trait Device: Send {
    fn kind(&self) -> DeviceKind;
    /// Повне читання. Може тривати секунди: виконується в потоці пристрою.
    fn read(&mut self) -> Result<Reading, ErrorCode>;
}

/// Одне читання. Замок спільний для всієї програми: навіть якщо старий потік пристрою ще не
/// завершився, новий чекає на нього. Збій у коді пристрою стає звичайною помилкою.
pub fn read(device: &mut dyn Device) -> Result<Reading, ErrorCode> {
    static BUSY: [Mutex<()>; 3] = [const { Mutex::new(()) }; 3];
    let _guard = BUSY[device.kind() as usize]
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    catch_unwind(AssertUnwindSafe(|| device.read())).unwrap_or(Err(ErrorCode::Io))
}

/// Як часто перевіряти без подій від Windows.
#[derive(Clone, Copy)]
pub struct Pace {
    pub ready: Duration,
    /// Коли спить або не відповів. Відсутній пристрій не опитуємо зовсім: чекаємо події.
    pub retry: Duration,
    /// Подія Windows приходить раніше, ніж пристрій готовий відповідати: через стільки питаємо ще.
    pub settle: Duration,
}

/// Скільки разів ще спитати після події, якщо пристрій не відповів.
const AGAIN: u32 = 3;

impl Default for Pace {
    fn default() -> Self {
        Self {
            ready: Duration::from_secs(300),
            retry: Duration::from_secs(120),
            settle: Duration::from_secs(4),
        }
    }
}

enum Command {
    Refresh,
    Stop,
}

pub struct Worker {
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
        let body = move || {
            let mut state = DeviceState::new(device.kind());
            let mut again = AGAIN;
            loop {
                let result = read(device.as_mut());
                let before = state.clone();
                state.apply(result, unix_now());
                if state != before {
                    report(state.clone());
                }
                let settling = again > 0 && state.link != Link::Ready;
                match wait(&inbox, state.link, settling, pace) {
                    Wake::Stop => return,
                    Wake::Event => again = AGAIN,
                    Wake::Time => again = if settling { again - 1 } else { 0 },
                }
            }
        };
        let thread = std::thread::spawn(body);
        Self {
            commands,
            thread: Some(thread),
        }
    }

    /// Перечитати зараз. Кілька прохань підряд дають одне читання.
    pub fn refresh(&self) {
        let _ = self.commands.send(Command::Refresh);
    }
}

enum Wake {
    Event,
    Time,
    Stop,
}

/// Чекає прохання або часу наступної перевірки.
fn wait(inbox: &Receiver<Command>, link: Link, settling: bool, pace: Pace) -> Wake {
    let first = match link {
        _ if settling => inbox.recv_timeout(pace.settle),
        Link::Absent => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        Link::Ready => inbox.recv_timeout(pace.ready),
        _ => inbox.recv_timeout(pace.retry),
    };
    match first {
        Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => Wake::Stop,
        Err(RecvTimeoutError::Timeout) => Wake::Time,
        Ok(Command::Refresh) => {
            if inbox.try_iter().any(|c| matches!(c, Command::Stop)) {
                Wake::Stop
            } else {
                Wake::Event
            }
        }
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

    /// Віддає задані відповіді по черзі, остання повторюється. `None` - паніка в коді пристрою.
    struct Script(Mutex<Vec<Step>>);
    type Step = Option<Result<Reading, ErrorCode>>;

    impl Device for Script {
        fn kind(&self) -> DeviceKind {
            DeviceKind::Mouse
        }
        fn read(&mut self) -> Result<Reading, ErrorCode> {
            let next = {
                let mut all = self.0.lock().unwrap();
                if all.len() > 1 {
                    all.remove(0)
                } else {
                    all[0].clone()
                }
            };
            next.expect("scripted panic")
        }
    }

    fn run(
        script: Vec<Option<Result<Reading, ErrorCode>>>,
        pace: Pace,
    ) -> (Worker, Receiver<DeviceState>) {
        let (tx, rx) = channel();
        let device = Script(Mutex::new(script));
        let worker = Worker::spawn(Box::new(device), pace, move |s| {
            let _ = tx.send(s);
        });
        (worker, rx)
    }

    const NEVER: Pace = Pace {
        ready: Duration::from_secs(60),
        retry: Duration::from_secs(60),
        settle: Duration::from_secs(60),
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

    #[test]
    fn retries_a_sleeping_device_by_itself() {
        let pace = Pace {
            ready: Duration::from_secs(60),
            retry: Duration::from_millis(10),
            settle: Duration::from_millis(10),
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
            settle: Duration::from_millis(10),
            ..NEVER
        };
        let absent = || Some(Err(ErrorCode::NotFound));
        let (_w, rx) = run(vec![absent(), absent(), Some(Ok(reading(5)))], pace);
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Absent);
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
    }

    #[test]
    fn a_panic_in_a_driver_is_an_error_not_a_dead_thread() {
        let (w, rx) = run(vec![None, Some(Ok(reading(5)))], NEVER);
        assert_eq!(rx.recv_timeout(LONG).unwrap().error, Some(ErrorCode::Io));
        w.refresh();
        assert_eq!(rx.recv_timeout(LONG).unwrap().link, Link::Ready);
    }
}
