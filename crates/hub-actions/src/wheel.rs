//! Що робити з клавішами гучності. Саме їх надсилає коліщатко, коли воно в режимі гучності; з якої
//! клавіатури вони прийшли, Windows тут не каже.

use hub_core::settings::{PressAction, TurnAction, Wheel};

pub const MUTE: u16 = 0xAD;
pub const DOWN: u16 = 0xAE;
pub const UP: u16 = 0xAF;
const NEXT: u16 = 0xB0;
const PREVIOUS: u16 = 0xB1;
const PLAY: u16 = 0xB3;
const LEFT: u16 = 0x25;
const RIGHT: u16 = 0x27;
const S: u16 = 0x53;
pub fn is_volume(key: u16) -> bool {
    matches!(key, MUTE | DOWN | UP)
}

/// Нікому не призначена клавіша. Натиснута разом з Alt, вона не дає йому відкрити меню програми,
/// коли його відпустять.
pub const MASK: u16 = 0xE8;

/// Модифікатори в порядку бітів: ліві та праві Shift, Ctrl, Alt, Win.
const MODIFIERS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];
const SHIFT: u8 = 0b11;
const CTRL: u8 = 0b1100;
const ALT: u8 = 0b11_0000;
const WIN: u8 = 0b1100_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Next,
    Previous,
    PlayPause,
    DesktopRight,
    DesktopLeft,
    ArrowRight,
    ArrowLeft,
    ScrollRight,
    ScrollLeft,
    ScrollDown,
    ScrollUp,
    Screenshot,
}

/// Дія та модифікатори, які власник тримає: перед дією їх треба відпустити.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    what: Do,
    held: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Клавіша йде далі, наче програми немає.
    Pass,
    Swallow,
    Act(Job),
}

/// Рішення для кожної клавіші. Викликається всередині перехоплення, тому нічого не чекає й не
/// виділяє пам'яті.
pub struct Decider {
    wheel: Wheel,
    /// Модифікатори, які справді натиснуто.
    held: u8,
    /// З них ті, які програма вже "відпустила" перед дією. Назад вона їх не натискає: власник міг
    /// устигнути відпустити клавішу, і вона лишилася б натиснутою назавжди.
    released: u8,
    /// Чиє натискання забрали, того й відпускання далі не пускаємо.
    taken: [bool; 3],
}

impl Decider {
    pub fn new(wheel: Wheel) -> Self {
        Self {
            wheel,
            held: 0,
            released: 0,
            taken: [false; 3],
        }
    }

    /// `is_down` - чи натиснута клавіша на думку Windows. Відпускання могло пройти повз нас, поки
    /// активним було вікно адміністратора чи екран блокування.
    pub fn key(&mut self, key: u16, down: bool, is_down: impl Fn(u16) -> bool) -> Verdict {
        if let Some(i) = MODIFIERS.iter().position(|m| *m == key) {
            let bit = 1 << i;
            self.released &= !bit;
            if down {
                self.held |= bit;
            } else {
                self.held &= !bit;
            }
            return Verdict::Pass;
        }
        let slot = match key {
            MUTE => 0,
            DOWN => 1,
            UP => 2,
            _ => return Verdict::Pass,
        };
        if !down {
            return if std::mem::take(&mut self.taken[slot]) {
                Verdict::Swallow
            } else {
                Verdict::Pass
            };
        }
        for (i, key) in MODIFIERS.into_iter().enumerate() {
            let bit = 1 << i;
            if self.held & bit != 0 && self.released & bit == 0 && !is_down(key) {
                self.held &= !bit;
            }
        }
        let what = match key {
            MUTE => self.press(),
            _ => self.turn(key == UP),
        };
        // `None` - звичайна клавіша, `Some(None)` - нічого не робити.
        let Some(what) = what else {
            return Verdict::Pass;
        };
        // Утримання повторює натискання, а скріншот потрібен один.
        let repeated = std::mem::replace(&mut self.taken[slot], true) && key == MUTE;
        match what.filter(|_| !repeated) {
            None => Verdict::Swallow,
            Some(what) => {
                let held = self.held & !self.released;
                self.released |= held;
                Verdict::Act(Job { what, held })
            }
        }
    }

    fn press(&self) -> Option<Option<Do>> {
        if self.held != 0 {
            return None;
        }
        match self.wheel.press {
            PressAction::Mute => None,
            PressAction::Screenshot => Some(Some(Do::Screenshot)),
            PressAction::PlayPause => Some(Some(Do::PlayPause)),
            PressAction::Nothing => Some(None),
        }
    }

    fn turn(&self, up: bool) -> Option<Option<Do>> {
        let held = |keys: u8| self.held & keys != 0;
        let action = match (held(CTRL), held(ALT), held(SHIFT), held(WIN)) {
            (false, false, false, false) => self.wheel.turn,
            (false, true, false, false) => self.wheel.alt_turn,
            (true, false, false, false) => self.wheel.ctrl_turn,
            (false, false, true, false) => self.wheel.shift_turn,
            (true, true, false, false) => self.wheel.ctrl_alt_turn,
            _ => return None,
        };
        match (action, up) {
            (TurnAction::Volume, _) => None,
            (TurnAction::Tracks, true) => Some(Some(Do::Next)),
            (TurnAction::Tracks, false) => Some(Some(Do::Previous)),
            (TurnAction::Desktops, true) => Some(Some(Do::DesktopRight)),
            (TurnAction::Desktops, false) => Some(Some(Do::DesktopLeft)),
            (TurnAction::Arrows, true) => Some(Some(Do::ArrowRight)),
            (TurnAction::Arrows, false) => Some(Some(Do::ArrowLeft)),
            (TurnAction::Scroll, true) => Some(Some(Do::ScrollRight)),
            (TurnAction::Scroll, false) => Some(Some(Do::ScrollLeft)),
            (TurnAction::ScrollVertical, true) => Some(Some(Do::ScrollDown)),
            (TurnAction::ScrollVertical, false) => Some(Some(Do::ScrollUp)),
            (TurnAction::Nothing, _) => Some(None),
        }
    }
}

/// Одна поділка прокручування після клавіш. Знаки - як у Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notch {
    /// Праворуч - додатне.
    Sideways(i32),
    /// Угору - додатне.
    Vertical(i32),
}

pub fn scroll(job: Job) -> Option<Notch> {
    Some(match job.what {
        Do::ScrollRight => Notch::Sideways(1),
        Do::ScrollLeft => Notch::Sideways(-1),
        Do::ScrollUp => Notch::Vertical(1),
        Do::ScrollDown => Notch::Vertical(-1),
        _ => return None,
    })
}

/// Клавіші для дії по черзі: код і чи це натискання.
pub fn strokes(job: Job) -> Vec<(u16, bool)> {
    const CTRL_KEY: u16 = 0xA2;
    const SHIFT_KEY: u16 = 0xA0;
    const WIN_KEY: u16 = 0x5B;
    let mut all = vec![];
    if job.held & (ALT | WIN) != 0 {
        all.extend([(MASK, true), (MASK, false)]);
    }
    let held = MODIFIERS.into_iter().enumerate();
    all.extend(
        held.filter(|(i, _)| job.held & 1 << i != 0)
            .map(|(_, key)| (key, false)),
    );
    let chord: &[u16] = match job.what {
        Do::Next => &[NEXT],
        Do::Previous => &[PREVIOUS],
        Do::PlayPause => &[PLAY],
        Do::DesktopRight => &[CTRL_KEY, WIN_KEY, RIGHT],
        Do::DesktopLeft => &[CTRL_KEY, WIN_KEY, LEFT],
        Do::ArrowRight => &[RIGHT],
        Do::ArrowLeft => &[LEFT],
        // Це робить не клавіша, див. `scroll`.
        Do::ScrollRight | Do::ScrollLeft | Do::ScrollDown | Do::ScrollUp => &[],
        Do::Screenshot => &[WIN_KEY, SHIFT_KEY, S],
    };
    all.extend(chord.iter().map(|key| (*key, true)));
    all.extend(chord.iter().rev().map(|key| (*key, false)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const L_SHIFT: u16 = 0xA0;
    const L_CTRL: u16 = 0xA2;
    const L_ALT: u16 = 0xA4;
    const R_ALT: u16 = 0xA5;

    fn standard() -> Decider {
        Decider::new(Wheel::default())
    }

    fn press(d: &mut Decider, key: u16) -> Verdict {
        d.key(key, true, |_| true)
    }

    fn release(d: &mut Decider, key: u16) -> Verdict {
        d.key(key, false, |_| true)
    }

    fn done(v: Verdict) -> Option<Do> {
        match v {
            Verdict::Act(job) => Some(job.what),
            _ => None,
        }
    }

    #[test]
    fn plain_volume_is_never_touched() {
        let mut d = standard();
        for key in [UP, DOWN, 0x41, 0x79, MASK] {
            assert_eq!(press(&mut d, key), Verdict::Pass);
            assert_eq!(release(&mut d, key), Verdict::Pass);
        }
    }

    #[test]
    fn the_four_standard_actions() {
        let mut d = standard();
        assert_eq!(done(press(&mut d, MUTE)), Some(Do::Screenshot));
        assert_eq!(release(&mut d, MUTE), Verdict::Swallow);
        press(&mut d, L_ALT);
        assert_eq!(done(press(&mut d, UP)), Some(Do::Next));
        assert_eq!(release(&mut d, UP), Verdict::Swallow);
        assert_eq!(done(press(&mut d, DOWN)), Some(Do::Previous));
        press(&mut d, L_CTRL);
        assert_eq!(done(press(&mut d, UP)), Some(Do::DesktopRight));
        assert_eq!(done(press(&mut d, DOWN)), Some(Do::DesktopLeft));
        // Відпустили все: знову гучність.
        release(&mut d, L_ALT);
        release(&mut d, L_CTRL);
        assert_eq!(press(&mut d, UP), Verdict::Pass);
    }

    #[test]
    fn other_combinations_are_left_alone() {
        for held in [&[L_CTRL, L_SHIFT][..], &[L_ALT, L_SHIFT], &[0x5B]] {
            let mut d = standard();
            for key in held {
                press(&mut d, *key);
            }
            assert_eq!(press(&mut d, UP), Verdict::Pass, "{held:?}");
        }
        let mut d = standard();
        press(&mut d, L_ALT);
        assert_eq!(press(&mut d, MUTE), Verdict::Pass);
    }

    /// F10 надсилає той самий сигнал і може повторюватися, поки його тримають.
    #[test]
    fn holding_the_wheel_takes_one_screenshot() {
        let mut d = standard();
        assert_eq!(done(press(&mut d, MUTE)), Some(Do::Screenshot));
        for _ in 0..5 {
            assert_eq!(press(&mut d, MUTE), Verdict::Swallow);
        }
        release(&mut d, MUTE);
        assert_eq!(done(press(&mut d, MUTE)), Some(Do::Screenshot));
    }

    /// Alt відпускаємо один раз, але поки власник його тримає, він і далі рахується.
    #[test]
    fn held_keys_are_released_once_and_never_pressed_back() {
        let mut d = standard();
        press(&mut d, R_ALT);
        let Verdict::Act(first) = press(&mut d, UP) else {
            panic!()
        };
        assert_eq!(
            strokes(first),
            [
                (MASK, true),
                (MASK, false),
                (R_ALT, false),
                (NEXT, true),
                (NEXT, false)
            ]
        );
        // Windows уже думає, що Alt відпущено.
        let Verdict::Act(second) = d.key(UP, true, |_| false) else {
            panic!()
        };
        assert_eq!(strokes(second), [(NEXT, true), (NEXT, false)]);
        release(&mut d, R_ALT);
        assert_eq!(d.key(UP, true, |_| false), Verdict::Pass);
    }

    /// Відпускання Alt бачило лише вікно адміністратора: гучність не має стати треками.
    #[test]
    fn a_missed_release_does_not_stick() {
        let mut d = standard();
        press(&mut d, L_ALT);
        assert_eq!(d.key(UP, true, |_| false), Verdict::Pass);
        assert_eq!(press(&mut d, DOWN), Verdict::Pass);
    }

    /// Усе натиснуте програмою вона сама й відпускає, а чужого не натискає.
    #[test]
    fn nothing_stays_pressed() {
        for what in [
            Do::Next,
            Do::Previous,
            Do::PlayPause,
            Do::DesktopRight,
            Do::DesktopLeft,
            Do::ArrowRight,
            Do::ArrowLeft,
            Do::ScrollRight,
            Do::ScrollLeft,
            Do::ScrollDown,
            Do::ScrollUp,
            Do::Screenshot,
        ] {
            for held in 0..=255 {
                let mut down = vec![];
                for (key, pressed) in strokes(Job { what, held }) {
                    if pressed {
                        down.push(key);
                    } else {
                        down.retain(|k| *k != key);
                    }
                }
                assert!(down.is_empty(), "{what:?} {held}");
            }
        }
    }

    /// Ctrl + стрілка стрибала б по словах, а Shift + стрілка виділяла б текст.
    #[test]
    fn ctrl_and_shift_turns_come_without_the_held_key() {
        let mut d = standard();
        press(&mut d, L_CTRL);
        let Verdict::Act(job) = press(&mut d, DOWN) else {
            panic!()
        };
        assert_eq!(strokes(job), [(L_CTRL, false), (LEFT, true), (LEFT, false)]);
        release(&mut d, L_CTRL);
        press(&mut d, L_SHIFT);
        let Verdict::Act(job) = press(&mut d, UP) else {
            panic!()
        };
        assert_eq!(
            (strokes(job), scroll(job)),
            (vec![(L_SHIFT, false)], Some(Notch::Sideways(1)))
        );
        release(&mut d, L_SHIFT);
        assert_eq!(press(&mut d, UP), Verdict::Pass);
    }

    /// Alt + стрілка в браузері - це "назад", тож Alt має бути відпущено раніше.
    #[test]
    fn arrows_and_scrolling_come_without_alt() {
        let (side, vertical) = (Notch::Sideways, Notch::Vertical);
        for (action, chord, up, down) in [
            (
                TurnAction::Arrows,
                &[(RIGHT, true), (RIGHT, false)][..],
                None,
                None,
            ),
            (TurnAction::Scroll, &[], Some(side(1)), Some(side(-1))),
            (
                TurnAction::ScrollVertical,
                &[],
                Some(vertical(-1)),
                Some(vertical(1)),
            ),
        ] {
            let mut d = Decider::new(Wheel {
                alt_turn: action,
                ..Wheel::default()
            });
            press(&mut d, L_ALT);
            let Verdict::Act(job) = press(&mut d, UP) else {
                panic!()
            };
            let mut expected = vec![(MASK, true), (MASK, false), (L_ALT, false)];
            expected.extend(chord);
            assert_eq!((strokes(job), scroll(job)), (expected, up));
            let Verdict::Act(job) = d.key(DOWN, true, |_| false) else {
                panic!()
            };
            assert_eq!(scroll(job), down);
        }
    }

    /// Ctrl + прокручування міняло б масштаб, а Shift + прокручування йшло б убік.
    #[test]
    fn vertical_scrolling_comes_without_ctrl_or_shift() {
        for key in [L_CTRL, L_SHIFT] {
            let mut d = Decider::new(Wheel {
                ctrl_turn: TurnAction::ScrollVertical,
                shift_turn: TurnAction::ScrollVertical,
                ..Wheel::default()
            });
            press(&mut d, key);
            let Verdict::Act(job) = press(&mut d, UP) else {
                panic!()
            };
            assert_eq!(strokes(job), [(key, false)]);
            assert_eq!(scroll(job), Some(Notch::Vertical(-1)));
        }
    }

    #[test]
    fn every_action_can_be_changed() {
        let mut d = Decider::new(Wheel {
            turn: TurnAction::Desktops,
            alt_turn: TurnAction::Volume,
            ctrl_alt_turn: TurnAction::Nothing,
            press: PressAction::Mute,
            ..Wheel::default()
        });
        assert_eq!(done(press(&mut d, UP)), Some(Do::DesktopRight));
        assert_eq!(press(&mut d, MUTE), Verdict::Pass);
        press(&mut d, L_ALT);
        assert_eq!(press(&mut d, DOWN), Verdict::Pass);
        press(&mut d, L_CTRL);
        assert_eq!(press(&mut d, DOWN), Verdict::Swallow);
        assert_eq!(release(&mut d, DOWN), Verdict::Swallow);
    }
}
