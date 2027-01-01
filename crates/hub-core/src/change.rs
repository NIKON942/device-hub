//! Зміни, які можна попросити зробити. Самі байти команд - у крейтах `dev-*`.

use crate::macros::{MACRO_MEMORY, MAX_MACROS, MAX_REPEAT, macro_bytes};
use crate::{
    ButtonAction, ButtonState, ChromaEffect, Click, Details, DeviceId, DeviceKind, Dpi, Equalizer,
    ErrorCode, KeyAction, KeyBind, KeyColor, KeyboardOptions, Layer, Lighting, Macro, MouseButton,
    NoiseMode, Paint, Picture, Side, Tap, TapAction, catalog,
};
use serde::{Deserialize, Serialize};

/// Останній номер ефекту клавіатури.
pub const LAST_EFFECT: u8 = 19;
/// Найбільша яскравість і швидкість підсвітки.
pub const LIGHT_MAX: u8 = 5;
/// Клавіша Fn. Її не перепризначаємо ніколи (PROTOCOLS.md).
pub const FN_KEY: u8 = 0xAF;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum Change {
    Stages {
        stages: Vec<Dpi>,
        active: usize,
    },
    Polling {
        hz: u16,
    },
    Idle {
        seconds: u16,
    },
    LowThreshold {
        percent: u8,
    },
    Button {
        button: MouseButton,
        action: ButtonAction,
    },
    /// Початкові призначення. Список підставляє програма зі збереженого файлу, а не інтерфейс.
    RestoreButtons {
        #[serde(skip)]
        saved: Vec<ButtonState>,
    },
    Noise {
        mode: NoiseMode,
    },
    /// Режими, які по черзі вмикає утримання.
    HoldCycle {
        modes: Vec<NoiseMode>,
    },
    Equalizer {
        preset: Equalizer,
    },
    Gesture {
        side: Side,
        tap: Tap,
        action: TapAction,
    },
    WearDetection {
        on: bool,
    },
    GameMode {
        on: bool,
    },
    /// Гучний звук у навушниках, щоб їх знайти.
    Find {
        on: bool,
    },
    /// Записи в пам'ять клавіатури: вона зношується, тому кожен - окреме натискання "Застосувати".
    /// `again` - записати, навіть якщо в копії програми те саме: підсвітку можна змінити й на самій
    /// клавіатурі, а вона про це не каже.
    Lighting {
        lighting: Lighting,
        #[serde(default)]
        again: bool,
    },
    Paint {
        paint: Paint,
        #[serde(default)]
        again: bool,
    },
    /// Шар цілком: клавіші, яких немає у списку, стають заводськими.
    Keymap {
        layer: Layer,
        binds: Vec<KeyBind>,
        #[serde(default)]
        again: bool,
    },
    /// Усі макроси цілком: пам'ять макросів клавіатура пише лише разом.
    Macros {
        macros: Vec<Macro>,
    },
    KeyboardOptions {
        #[serde(flatten)]
        options: KeyboardOptions,
    },
    /// Нижня й бокова підсвітка клавіатури. Чи світить вона зараз, клавіатура не каже, а змінити її
    /// можна й клавішами, тому кожне натискання пише.
    SideLight {
        on: bool,
    },
    /// Час комп'ютера на екран клавіатури. Йде в годинник, а не в пам'ять, що зношується.
    KeyboardClock,
    /// Дві секунди живої підсвітки: чи клавіатура приймає кадри. У пам'ять нічого не йде.
    LiveTry,
    /// Картинка на екран клавіатури. Прочитати попередню не можна.
    Screen {
        picture: Picture,
        /// Записати, навіть якщо програма вже писала саме її: на екрані може бути інша.
        again: bool,
    },
    /// Заводські клавіші, макроси, параметри та ефект: звичайні записи один за одним. Програма
    /// питає про нього щоразу.
    ResetKeyboard,
    /// Клавіатури Razer. Яскравість від 0 до 255, як у самій клавіатурі.
    ChromaBrightness {
        level: u8,
    },
    /// Режим гри самої клавіатури.
    ChromaGame {
        on: bool,
    },
    /// Прочитати ефект не можна. `again` - записати, навіть якщо програма вже писала саме його.
    ChromaEffect {
        effect: ChromaEffect,
        #[serde(default)]
        again: bool,
    },
    /// Кольори клавіш до відключення від живлення: у пам'ять клавіатури вони не йдуть.
    ChromaPaint {
        colors: Vec<KeyColor>,
        #[serde(default)]
        again: bool,
    },
    /// Далі дії Windows: команд навушникам вони не надсилають.
    Connect,
    Disconnect,
    TakeSound,
}

/// Тип команди запису. Для кожного типу потрібна окрема згода на перший запис.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WriteKind {
    MouseStages,
    MousePolling,
    MouseIdle,
    MouseThreshold,
    MouseButton,
    BudsNoise,
    BudsHold,
    BudsEqualizer,
    BudsGesture,
    BudsWear,
    BudsGame,
    BudsFind,
    KeyboardLight,
    KeyboardPaint,
    KeyboardBase,
    KeyboardFn,
    KeyboardMacros,
    KeyboardOptions,
    KeyboardSide,
    KeyboardClock,
    KeyboardReset,
    KeyboardScreen,
    KeyboardLive,
    ChromaBrightness,
    ChromaGame,
    ChromaEffect,
    ChromaPaint,
}

impl WriteKind {
    pub const ALL: [WriteKind; 27] = [
        WriteKind::MouseStages,
        WriteKind::MousePolling,
        WriteKind::MouseIdle,
        WriteKind::MouseThreshold,
        WriteKind::MouseButton,
        WriteKind::BudsNoise,
        WriteKind::BudsHold,
        WriteKind::BudsEqualizer,
        WriteKind::BudsGesture,
        WriteKind::BudsWear,
        WriteKind::BudsGame,
        WriteKind::BudsFind,
        WriteKind::KeyboardLight,
        WriteKind::KeyboardPaint,
        WriteKind::KeyboardBase,
        WriteKind::KeyboardFn,
        WriteKind::KeyboardMacros,
        WriteKind::KeyboardOptions,
        WriteKind::KeyboardSide,
        WriteKind::KeyboardClock,
        WriteKind::KeyboardReset,
        WriteKind::KeyboardScreen,
        WriteKind::KeyboardLive,
        WriteKind::ChromaBrightness,
        WriteKind::ChromaGame,
        WriteKind::ChromaEffect,
        WriteKind::ChromaPaint,
    ];

    /// Якому виду пристроїв належить команда. Чи вміє її саме ця модель, каже `catalog`.
    pub fn kind(self) -> DeviceKind {
        let id = self.id();
        if id.starts_with("mouse") {
            DeviceKind::Mouse
        } else if id.starts_with("buds") {
            DeviceKind::Buds
        } else {
            DeviceKind::Keyboard
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            WriteKind::MouseStages => "mouseStages",
            WriteKind::MousePolling => "mousePolling",
            WriteKind::MouseIdle => "mouseIdle",
            WriteKind::MouseThreshold => "mouseThreshold",
            WriteKind::MouseButton => "mouseButton",
            WriteKind::BudsNoise => "budsNoise",
            WriteKind::BudsHold => "budsHold",
            WriteKind::BudsEqualizer => "budsEqualizer",
            WriteKind::BudsGesture => "budsGesture",
            WriteKind::BudsWear => "budsWear",
            WriteKind::BudsGame => "budsGame",
            WriteKind::BudsFind => "budsFind",
            WriteKind::KeyboardLight => "keyboardLight",
            WriteKind::KeyboardPaint => "keyboardPaint",
            WriteKind::KeyboardBase => "keyboardBase",
            WriteKind::KeyboardFn => "keyboardFn",
            WriteKind::KeyboardMacros => "keyboardMacros",
            WriteKind::KeyboardOptions => "keyboardOptions",
            WriteKind::KeyboardSide => "keyboardSide",
            WriteKind::KeyboardClock => "keyboardClock",
            WriteKind::KeyboardReset => "keyboardReset",
            WriteKind::KeyboardScreen => "keyboardScreen",
            WriteKind::KeyboardLive => "keyboardLive",
            WriteKind::ChromaBrightness => "chromaBrightness",
            WriteKind::ChromaGame => "chromaGame",
            WriteKind::ChromaEffect => "chromaEffect",
            WriteKind::ChromaPaint => "chromaPaint",
        }
    }
}

impl Change {
    /// `None` - дія Windows, а не команда пристрою.
    pub fn write_kind(&self) -> Option<WriteKind> {
        Some(match self {
            Change::Stages { .. } => WriteKind::MouseStages,
            Change::Polling { .. } => WriteKind::MousePolling,
            Change::Idle { .. } => WriteKind::MouseIdle,
            Change::LowThreshold { .. } => WriteKind::MouseThreshold,
            Change::Button { .. } | Change::RestoreButtons { .. } => WriteKind::MouseButton,
            Change::Noise { .. } => WriteKind::BudsNoise,
            Change::HoldCycle { .. } => WriteKind::BudsHold,
            Change::Equalizer { .. } => WriteKind::BudsEqualizer,
            Change::Gesture { .. } => WriteKind::BudsGesture,
            Change::WearDetection { .. } => WriteKind::BudsWear,
            Change::GameMode { .. } => WriteKind::BudsGame,
            Change::Find { .. } => WriteKind::BudsFind,
            Change::Lighting { .. } => WriteKind::KeyboardLight,
            Change::Paint { .. } => WriteKind::KeyboardPaint,
            Change::Keymap { layer, .. } => match layer {
                Layer::Base => WriteKind::KeyboardBase,
                Layer::Fn => WriteKind::KeyboardFn,
            },
            Change::Macros { .. } => WriteKind::KeyboardMacros,
            Change::KeyboardOptions { .. } => WriteKind::KeyboardOptions,
            Change::SideLight { .. } => WriteKind::KeyboardSide,
            Change::KeyboardClock => WriteKind::KeyboardClock,
            Change::ResetKeyboard => WriteKind::KeyboardReset,
            Change::Screen { .. } => WriteKind::KeyboardScreen,
            Change::LiveTry => WriteKind::KeyboardLive,
            Change::ChromaBrightness { .. } => WriteKind::ChromaBrightness,
            Change::ChromaGame { .. } => WriteKind::ChromaGame,
            Change::ChromaEffect { .. } => WriteKind::ChromaEffect,
            Change::ChromaPaint { .. } => WriteKind::ChromaPaint,
            Change::Connect | Change::Disconnect | Change::TakeSound => return None,
        })
    }

    /// Якому виду пристроїв призначено зміну. Якому саме пристрою, каже адреса поруч із нею.
    pub fn family(&self) -> DeviceKind {
        // Дії Windows стосуються лише навушників.
        self.write_kind().map_or(DeviceKind::Buds, WriteKind::kind)
    }

    /// Чи приймає зміну саме ця модель і чи припустимі самі значення. Перевіряється до черги пристрою
    /// і ще раз перед кодуванням.
    pub fn check(&self, device: DeviceId) -> Result<(), ErrorCode> {
        let spec = catalog::of(device).ok_or(ErrorCode::Invalid)?;
        let allowed = self.write_kind().is_none_or(|w| spec.writes.contains(&w));
        if self.family() != device.kind || !allowed {
            return Err(ErrorCode::Invalid);
        }
        let fits = |good: fn(&catalog::MouseLimits, &Change) -> bool| {
            spec.mouse.as_ref().is_some_and(|m| good(m, self))
        };
        let good = match self {
            Change::Stages { .. }
            | Change::Polling { .. }
            | Change::Idle { .. }
            | Change::LowThreshold { .. } => fits(fits_mouse),
            Change::ChromaEffect { effect, .. } => effect.is_good(),
            Change::ChromaPaint { colors, .. } => {
                !colors.is_empty() && no_repeats(colors.iter().map(|c| c.key))
            }
            Change::Button { action, .. } => *action != ButtonAction::Other,
            Change::HoldCycle { modes } => !modes.is_empty(),
            Change::Gesture { action, .. } => *action != TapAction::Other,
            Change::Lighting { lighting: l, .. } => {
                l.mode <= LAST_EFFECT
                    && l.brightness <= LIGHT_MAX
                    && l.speed <= LIGHT_MAX
                    && l.direction <= 3
            }
            Change::Paint { paint, .. } => {
                paint.brightness <= LIGHT_MAX && no_repeats(paint.colors.iter().map(|c| c.key))
            }
            Change::Keymap { binds, .. } => {
                no_repeats(binds.iter().map(|b| b.key))
                    && binds.iter().all(|b| {
                        b.key != FN_KEY
                            && match b.action {
                                KeyAction::Key { modifiers, usage } => modifiers != 0 || usage != 0,
                                KeyAction::Media { usage } => usage != 0,
                                // Чи справді ця дія вже була на клавіші, знає лише сам пристрій.
                                KeyAction::Disabled
                                | KeyAction::Mouse { .. }
                                | KeyAction::Macro { .. }
                                | KeyAction::Other { .. } => true,
                            }
                    })
            }
            Change::Macros { macros } => {
                macros.len() <= MAX_MACROS
                    && macros.iter().all(|m| (1..=MAX_REPEAT).contains(&m.repeat))
                    && macro_bytes(macros).is_some_and(|b| b <= MACRO_MEMORY)
            }
            Change::Screen { picture, .. } => picture.is_good(),
            Change::KeyboardOptions { options: o } => {
                o.lock_windows.is_some() && o.sleep <= 3 && (1..=5).contains(&o.response)
            }
            _ => true,
        };
        if good {
            Ok(())
        } else {
            Err(ErrorCode::Invalid)
        }
    }

    /// Чи зникло б через запис те, чого власник не бачив: воно з'явилося після `seen`.
    pub fn is_stale(&self, seen: &Details, now: &Details) -> bool {
        let (Details::Keyboard(seen), Details::Keyboard(now)) = (seen, now) else {
            return false;
        };
        let light = |k: &crate::KeyboardDetails| (k.effect, k.glow, k.odd_light.clone());
        match self {
            Change::Lighting { .. } => light(seen) != light(now),
            Change::Paint { .. } => {
                // Без кольорів і без читання видно те саме: нічого.
                let colors =
                    |k: &crate::KeyboardDetails| k.paint.clone().unwrap_or_default().colors;
                light(seen) != light(now)
                    || colors(seen) != colors(now)
                    || (seen.paint.is_some() && seen.paint != now.paint)
            }
            Change::Keymap { layer, .. } => {
                let binds =
                    |k: &crate::KeyboardDetails| k.layer(*layer).cloned().unwrap_or_default();
                binds(seen) != binds(now)
            }
            Change::Macros { .. } => {
                seen.macros.clone().unwrap_or_default() != now.macros.clone().unwrap_or_default()
            }
            Change::KeyboardOptions { .. } => seen.options_raw != now.options_raw,
            // Усе, що зникне.
            Change::ResetKeyboard => {
                light(seen) != light(now)
                    || seen.base.clone().unwrap_or_default() != now.base.clone().unwrap_or_default()
                    || seen.fn_layer.clone().unwrap_or_default()
                        != now.fn_layer.clone().unwrap_or_default()
                    || seen.macros.clone().unwrap_or_default()
                        != now.macros.clone().unwrap_or_default()
                    || seen.options_raw != now.options_raw
            }
            _ => false,
        }
    }

    /// Чи є в збережених початкових даних значення, яке ця зміна затре.
    pub fn is_saved_in(&self, original: &Details) -> bool {
        match (self, original) {
            // Разом із рівнями змінюється й діюче значення.
            (Change::Stages { .. }, Details::Mouse(m)) => !m.stages.is_empty() && m.dpi.is_some(),
            (Change::Polling { .. }, Details::Mouse(m)) => m.polling_hz.is_some(),
            (Change::Idle { .. }, Details::Mouse(m)) => m.idle_seconds.is_some(),
            (Change::LowThreshold { .. }, Details::Mouse(m)) => m.low_percent.is_some(),
            (Change::Button { button, .. }, Details::Mouse(m)) => m.button(*button).is_some(),
            (Change::RestoreButtons { .. }, Details::Mouse(m)) => !m.buttons.is_empty(),
            (Change::Noise { .. }, Details::Buds(b)) => b.noise.is_some(),
            (Change::HoldCycle { .. }, Details::Buds(b)) => b.hold_cycle.is_some(),
            (Change::Equalizer { .. }, Details::Buds(b)) => b.equalizer.is_some(),
            (Change::Gesture { side, tap, .. }, Details::Buds(b)) => {
                b.gestures.iter().any(|g| (g.side, g.tap) == (*side, *tap))
            }
            (Change::WearDetection { .. }, Details::Buds(b)) => b.wear_detection.is_some(),
            (Change::GameMode { .. }, Details::Buds(b)) => b.game_mode.is_some(),
            // Клавіатура, якій ефекту ще не записували, відповість, що його немає. Бокова підсвітка
            // кабелем стирає той самий ефект, а драйвер його повертає.
            (Change::Lighting { .. } | Change::SideLight { .. }, Details::Keyboard(k)) => {
                k.recalled
            }
            (Change::Paint { .. }, Details::Keyboard(k)) => k.recalled && k.paint.is_some(),
            (Change::Keymap { layer, .. }, Details::Keyboard(k)) => {
                k.recalled && k.layer(*layer).is_some()
            }
            (Change::Macros { .. }, Details::Keyboard(k)) => k.recalled && k.macros.is_some(),
            (Change::KeyboardOptions { .. }, Details::Keyboard(k)) => {
                k.recalled && k.options.is_some()
            }
            (Change::ResetKeyboard, Details::Keyboard(k)) => {
                k.recalled
                    && k.base.is_some()
                    && k.fn_layer.is_some()
                    && k.macros.is_some()
                    && k.options.is_some()
            }
            // Попередньої картинки клавіатура не віддає: про це каже запитання перед записом.
            (Change::Screen { .. }, Details::Keyboard(_)) => true,
            // Звук пошуку, час і жива підсвітка нічого не затирають.
            (Change::KeyboardClock | Change::LiveTry, Details::Keyboard(_)) => true,
            (Change::Find { .. }, Details::Buds(_)) => true,
            (Change::ChromaBrightness { .. }, Details::Chroma(c)) => c.brightness.is_some(),
            (Change::ChromaGame { .. }, Details::Chroma(c)) => c.game_mode.is_some(),
            // Попередньої підсвітки клавіатура не віддає: про це каже запитання перед записом.
            (Change::ChromaEffect { .. } | Change::ChromaPaint { .. }, Details::Chroma(_)) => true,
            _ => false,
        }
    }
}

fn fits_mouse(m: &catalog::MouseLimits, change: &Change) -> bool {
    match change {
        Change::Stages { stages, active } => {
            (1..=m.stages).contains(&stages.len())
                && *active < stages.len()
                && stages.iter().all(|s| m.fits_dpi(s))
        }
        Change::Polling { hz } => m.polling.contains(hz),
        Change::Idle { seconds } => m.fits_idle(*seconds),
        Change::LowThreshold { percent } => m.fits_threshold(*percent),
        _ => false,
    }
}

fn no_repeats(keys: impl Iterator<Item = u8>) -> bool {
    let mut seen = [false; 256];
    keys.into_iter()
        .all(|k| !std::mem::replace(&mut seen[usize::from(k)], true))
}

/// Без лівого кліку мишею вже не поправиш помилку, тому він має лишитися хоч на одній кнопці.
/// Верхні не рахуємо: їхні коди для цієї моделі не підтверджено, кнопки за ними може й не бути.
pub fn keeps_left_click(buttons: &[ButtonState]) -> bool {
    let left = ButtonAction::Click {
        button: Click::Left,
    };
    let sure = [
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Wheel,
        MouseButton::Forward,
        MouseButton::Back,
    ];
    buttons
        .iter()
        .any(|b| b.action == left && sure.contains(&b.button))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: serde_json::Value) -> Change {
        serde_json::from_value(value).unwrap()
    }

    const S75: DeviceId = DeviceId::S75;

    /// Модель, яка приймає саме такі зміни: відмова має бути через значення, а не адресу.
    fn owner(change: &Change) -> DeviceId {
        let fits = |s: &&catalog::Spec| change.write_kind().is_some_and(|w| s.writes.contains(&w));
        catalog::all().iter().find(fits).unwrap().device
    }

    #[test]
    fn a_model_takes_only_its_own_changes() {
        let brightness = Change::ChromaBrightness { level: 255 };
        assert!(brightness.check(DeviceId::HUNTSMAN).is_ok());
        let clock = Change::KeyboardClock;
        for (change, device) in [
            (&brightness, S75),
            (&brightness, DeviceId::K235),
            (&clock, DeviceId::HUNTSMAN),
            (&clock, DeviceId::K235),
            (&Change::Connect, DeviceId::K235),
        ] {
            assert_eq!(change.check(device), Err(ErrorCode::Invalid), "{change:?}");
        }
        assert!(Change::Connect.check(DeviceId::ENCO).is_ok());
    }

    #[test]
    fn the_interface_can_ask_for_every_change() {
        let change =
            parse(json!({"type": "stages", "stages": [{"x": 800, "y": 900}], "active": 0}));
        assert_eq!(change.write_kind(), Some(WriteKind::MouseStages));
        let key = json!({"type": "button", "button": "forward",
            "action": {"type": "key", "modifiers": 3, "usage": 16}});
        assert_eq!(parse(key).family(), DeviceKind::Mouse);
        let noise = parse(json!({"type": "noise", "mode": "off"}));
        assert_eq!(noise.family(), DeviceKind::Buds);
        assert_eq!(parse(json!({"type": "connect"})).write_kind(), None);
        // Список для відновлення інтерфейс підсунути не може.
        let restore = parse(json!({"type": "restoreButtons", "saved": [1]}));
        assert_eq!(restore, Change::RestoreButtons { saved: vec![] });
    }

    #[test]
    fn values_outside_the_limits_are_refused() {
        let dpi = |x| Dpi { x, y: 800 };
        let stages = |list: &[u16], active| Change::Stages {
            stages: list.iter().map(|x| dpi(*x)).collect(),
            active,
        };
        let light = |mode, brightness| Change::Lighting {
            lighting: Lighting {
                mode,
                color: [0; 3],
                colorful: false,
                brightness,
                speed: 0,
                direction: 0,
            },
            again: false,
        };
        let keymap = |keys: &[(u8, u8)]| Change::Keymap {
            layer: Layer::Fn,
            binds: keys
                .iter()
                .map(|&(key, usage)| KeyBind {
                    key,
                    action: KeyAction::Key {
                        modifiers: 0,
                        usage,
                    },
                })
                .collect(),
            again: false,
        };
        assert!(light(19, 5).check(S75).is_ok());
        assert!(keymap(&[(4, 5), (5, 4)]).check(S75).is_ok());
        assert!(stages(&[100, 14000], 1).check(DeviceId::DEATHADDER).is_ok());
        for bad in [
            stages(&[], 0),
            stages(&[99], 0),
            stages(&[14001], 0),
            stages(&[800], 1),
            stages(&[800; 6], 0),
            Change::Polling { hz: 250 },
            Change::Idle { seconds: 59 },
            Change::Idle { seconds: 901 },
            Change::LowThreshold { percent: 26 },
            Change::HoldCycle { modes: vec![] },
            Change::Button {
                button: MouseButton::Back,
                action: ButtonAction::Other,
            },
            light(20, 5),
            light(1, 6),
            keymap(&[(FN_KEY, 0x04)]),
            keymap(&[(4, 5), (4, 6)]),
            keymap(&[(4, 0)]),
        ] {
            assert_eq!(bad.check(owner(&bad)), Err(ErrorCode::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn keyboard_options_are_sent_flat() {
        let ask = |sleep, windows| {
            parse(
                json!({"type": "keyboardOptions", "lockWindows": windows, "lockAltF4": true,
                "sleep": sleep, "response": 1}),
            )
        };
        assert_eq!(
            ask(3, Some(true)).write_kind(),
            Some(WriteKind::KeyboardOptions)
        );
        assert!(ask(3, Some(true)).check(S75).is_ok());
        for bad in [ask(4, Some(true)), ask(255, Some(true)), ask(0, None)] {
            assert_eq!(bad.check(owner(&bad)), Err(ErrorCode::Invalid));
        }
        let reset = parse(json!({"type": "resetKeyboard"}));
        assert_eq!(reset.write_kind(), Some(WriteKind::KeyboardReset));
    }

    #[test]
    fn write_kinds_match_their_ids() {
        for kind in WriteKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.id());
        }
    }
}
