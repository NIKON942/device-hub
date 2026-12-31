//! Малює кадри живої підсвітки, доки вона потрібна. Без потреби цього потоку немає зовсім.

use crate::hub::{Hub, LiveState};
use dev_aula::live;
use hub_actions::sound::Sound;
use hub_core::live::{BANDS, Frame, Live, LiveMode};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

/// Клавіатура встигає 15-28 кадрів за секунду. Зайвий кадр просто не надішлеться.
const FRAME: Duration = Duration::from_millis(40);
/// Темний кадр досить нагадувати: без нагадувань клавіатура повернула б збережений ефект.
const REMIND: Duration = Duration::from_millis(200);
/// Скільки кадрів поспіль може не вийти, перш ніж здатися.
const FAILURES: u32 = 10;
/// Через скільки знову пробувати відкрити звук, якщо пристрою немає.
const SOUND_AGAIN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Dark,
    Show(Live),
}

/// Потік завершується разом із цим значенням.
pub struct Runner {
    plan: Arc<Mutex<Option<Plan>>>,
}

impl Runner {
    pub fn start(hub: Weak<Hub>, plan: Plan) -> Self {
        if let Some(hub) = hub.upgrade() {
            hub.live_anew();
        }
        let plan = Arc::new(Mutex::new(Some(plan)));
        let shared = plan.clone();
        std::thread::spawn(move || run(&hub, &shared));
        Self { plan }
    }

    /// `false`, якщо потік здався: клавіатура не приймала кадрів.
    pub fn set(&self, plan: Plan) -> bool {
        let mut now = self.plan.lock().unwrap_or_else(PoisonError::into_inner);
        let alive = now.is_some();
        if alive {
            *now = Some(plan);
        }
        alive
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        *self.plan.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Стовпчики підскакують одразу, а опускаються поволі.
struct Bars {
    sound: Option<Sound>,
    tried: Option<Instant>,
    levels: [f32; BANDS],
}

impl Bars {
    fn next(&mut self, sensitivity: u8) -> &[f32; BANDS] {
        if self.sound.is_none() && self.tried.is_none_or(|t| t.elapsed() > SOUND_AGAIN) {
            self.tried = Some(Instant::now());
            self.sound = Sound::open().ok();
        }
        let gain = 0.4 + 0.2 * f32::from(sensitivity);
        let heard = self.sound.as_mut().map(|s| s.levels(gain));
        if let Some(Err(_)) = heard {
            self.sound = None;
        }
        let heard = heard.and_then(Result::ok).unwrap_or_default();
        for (now, heard) in self.levels.iter_mut().zip(heard) {
            *now = heard.max(*now - 0.07);
        }
        &self.levels
    }
}

fn run(hub: &Weak<Hub>, plan: &Mutex<Option<Plan>>) {
    let mut bars = None;
    let (mut time, mut last) = (0.0, Instant::now());
    loop {
        let now = *plan.lock().unwrap_or_else(PoisonError::into_inner);
        let (Some(now), Some(hub)) = (now, hub.upgrade()) else {
            return;
        };
        let speed = match now {
            Plan::Show(live) => f32::from(live.speed) / 3.0,
            Plan::Dark => 0.0,
        };
        time += last.elapsed().as_secs_f32() * speed;
        last = Instant::now();
        let frame: Frame = match now {
            Plan::Dark => live::dark(),
            Plan::Show(live) => {
                let light = f32::from(live.brightness) / 5.0;
                if live.mode == LiveMode::Music {
                    let bars = bars.get_or_insert_with(|| Bars {
                        sound: None,
                        tried: None,
                        levels: [0.0; BANDS],
                    });
                    live::bars(bars.next(live.sensitivity), live.scheme(), time, light)
                } else {
                    live::animation(live.animation, live.color, time, light)
                }
            }
        };
        // Без музики звук не слухаємо.
        if !matches!(now, Plan::Show(l) if l.mode == LiveMode::Music) {
            bars = None;
        }
        if hub.live_frame(frame) >= FAILURES {
            *plan.lock().unwrap_or_else(PoisonError::into_inner) = None;
            hub.set_live_state(LiveState::Failed);
            return;
        }
        drop(hub);
        let pause = if now == Plan::Dark { REMIND } else { FRAME };
        std::thread::sleep(pause.saturating_sub(last.elapsed()));
    }
}
