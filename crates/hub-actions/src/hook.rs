//! Перехоплення клавіш у Windows. Окремий потік лише вирішує, ще один виконує дії: доки
//! перехоплення не відповіло, стоїть увесь ввід системи.

use crate::wheel::{Decider, Job, Verdict, strokes};
use hub_core::settings::Wheel;
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static LISTENER: RefCell<Option<(Decider, Sender<Job>)>> = const { RefCell::new(None) };
}

/// Перехоплення, що діє, доки живе це значення.
pub struct Hook {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl Hook {
    /// `None`, якщо Windows не дозволила.
    pub fn start(wheel: Wheel) -> Option<Self> {
        let (ready, started) = channel();
        let join = std::thread::spawn(move || listen(wheel, &ready));
        match started.recv() {
            Ok(Some(thread)) => Some(Self {
                thread,
                join: Some(join),
            }),
            _ => None,
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: лише повідомлення власному потоку, черга в нього вже є.
        let sent = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let (Ok(()), Some(join)) = (sent, self.join.take()) {
            let _ = join.join();
        }
    }
}

fn listen(wheel: Wheel, ready: &Sender<Option<u32>>) {
    let (jobs, inbox) = channel();
    std::thread::spawn(move || work(&inbox));
    LISTENER.with(|l| *l.borrow_mut() = Some((Decider::new(wheel), jobs)));
    // SAFETY: перехоплення ставить і знімає той самий потік, він же обробляє його повідомлення.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let mut message = MSG::default();
        // Створює чергу: до неї прийде прохання завершити.
        let _ = PeekMessageW(&mut message, None, WM_USER, WM_USER, PM_NOREMOVE);
        let module = GetModuleHandleW(None).ok().map(Into::into);
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0) else {
            let _ = ready.send(None);
            return;
        };
        let _ = ready.send(Some(GetCurrentThreadId()));
        while GetMessageW(&mut message, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(hook);
    }
    // Разом з відправником завершиться й потік дій.
    LISTENER.with(|l| l.borrow_mut().take());
}

unsafe extern "system" fn on_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: для HC_ACTION Windows дає вказівник на цю структуру, чинний до кінця виклику.
        let key = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        // Натиснуте програмами, зокрема нами, не чіпаємо.
        if !key.flags.contains(LLKHF_INJECTED) && decide(key.vkCode as u16, wp.0 as u32) {
            return LRESULT(1);
        }
    }
    // SAFETY: ті самі параметри, які дала Windows.
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// `true`, якщо далі клавіша йти не має.
fn decide(key: u16, message: u32) -> bool {
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    // SAFETY: функція без вказівників.
    let is_down = |key: u16| unsafe { GetAsyncKeyState(key.into()) } < 0;
    LISTENER.with(|l| {
        let Ok(mut listener) = l.try_borrow_mut() else {
            return false;
        };
        let Some((decider, jobs)) = listener.as_mut() else {
            return false;
        };
        match decider.key(key, down, is_down) {
            Verdict::Pass => false,
            Verdict::Swallow => true,
            Verdict::Act(job) => {
                let _ = jobs.send(job);
                true
            }
        }
    })
}

fn work(inbox: &Receiver<Job>) {
    for job in inbox {
        send(&strokes(job));
    }
}

/// Одним викликом: між цими клавішами Windows не вставить натиснутих власником.
fn send(strokes: &[(u16, bool)]) {
    let input = |&(key, down): &(u16, bool)| {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        // Стрілки, медіа, Win, праві Ctrl та Alt.
        if matches!(key, 0x25 | 0x27 | 0x5B | 0x5C | 0xA3 | 0xA5 | 0xB0..=0xB3) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(key),
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    };
    let all: Vec<INPUT> = strokes.iter().map(input).collect();
    // SAFETY: масив чинний до кінця виклику, розмір елемента правильний.
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheel::{MASK, UP};
    use hub_core::settings::{PressAction, TurnAction};
    use std::time::{Duration, Instant};

    #[test]
    fn deciding_takes_no_time() {
        let mut decider = Decider::new(Wheel::default());
        let start = Instant::now();
        for i in 0..100_000 {
            decider.key(UP, i % 2 == 0, |_| true);
        }
        // Межа Windows - сотні мілісекунд на одну клавішу; тут запас у тисячі разів.
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    /// Справжнє перехоплення на цьому комп'ютері: `cargo test -p hub-actions --release -- --ignored
    /// --nocapture`. Натискає лише нікому не призначену клавішу, а чужих не міняє.
    #[test]
    #[ignore = "на мить ставить справжнє перехоплення клавіш"]
    fn how_long_a_key_waits() {
        let measure = || {
            let mut all: Vec<Duration> = (0..500)
                .map(|_| {
                    let start = Instant::now();
                    send(&[(MASK, true), (MASK, false)]);
                    start.elapsed() / 2
                })
                .collect();
            all.sort_unstable();
            (all[250], all[495])
        };
        let before = measure();
        // Усе як без програми: власник у цю мить може користуватися клавіатурою.
        let hook = Hook::start(Wheel {
            press: PressAction::Mute,
            alt_turn: TurnAction::Volume,
            ctrl_alt_turn: TurnAction::Volume,
            ..Wheel::default()
        })
        .expect("hook");
        let with = measure();
        drop(hook);
        println!("на клавішу, медіана й 99%: без {before:?}, з перехопленням {with:?}");
        assert!(with.0 < Duration::from_millis(5));
    }
}
