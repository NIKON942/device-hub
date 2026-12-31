//! Запити до навушників. Кадри й розбір відповідей - з `buds-core` (QuickBuds, GPL-3.0).

use buds_core::msg::{Anc, Binding, Inbound};
use buds_core::wire::{self, Message};
use buds_core::{cmd, types};
use hub_core::{Cell, Equalizer, ErrorCode, Gesture, NoiseMode, Part, Side, Tap, TapAction};

/// Product id моделі, для якої відома таблиця режимів шуму (docs/PROTOCOLS.md).
pub const ENCO_AIR2_PRO: &str = "063810";

/// Перемикачі моделі. Питаємо рівно цей перелік (`statusQuery` у `models.json`): довший частині
/// навушників обриває зв'язок.
const FEATURES: [u8; 3] = [0x05, WEAR, GAME];
const WEAR: u8 = 0x04;
const GAME: u8 = 0x06;
/// Утримання: один перелік режимів на обидва навушники.
const HOLD_SHARED: u8 = 1;
/// Кнопка в таблиці жестів, що стосується дзвінків. Її не чіпаємо.
const CALL_BUTTON: u8 = 6;

/// Усі запити, які програма вміє надсилати навушникам. Підписок тут немає.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    /// Знайомство: навушники відповідають переліком своїх команд.
    Handshake,
    ProductId,
    Firmware,
    Battery,
    Noise,
    HoldCycle,
    Equalizer,
    Gestures,
    Features,
    Wearing,
}

impl Query {
    pub const ALL: [Query; 10] = [
        Query::Handshake,
        Query::ProductId,
        Query::Firmware,
        Query::Battery,
        Query::Noise,
        Query::HoldCycle,
        Query::Equalizer,
        Query::Gestures,
        Query::Features,
        Query::Wearing,
    ];

    pub fn message(self, seq: u8) -> Message {
        let (cmd, payload) = match self {
            Query::Handshake => cmd::handshake(),
            Query::ProductId => cmd::product_id(),
            Query::Firmware => cmd::firmware(),
            Query::Battery => return cmd::battery(),
            Query::Noise => cmd::anc_read(1, 1),
            Query::HoldCycle => cmd::anc_read(2, HOLD_SHARED),
            Query::Equalizer => cmd::eq_current(),
            Query::Gestures => cmd::gestures(),
            Query::Features => cmd::features(&FEATURES),
            Query::Wearing => return cmd::wearing(),
        };
        Message { cmd, seq, payload }
    }

    pub fn reply_cmd(self) -> u16 {
        self.message(0).cmd | 0x8000
    }
}

/// Усі команди запису, які програма вміє надсилати навушникам. Автори QuickBuds підтвердили для
/// цієї моделі шум, еквалайзер, жести, носіння та пошук; низька затримка в них несправна. На
/// навушниках власника жодної ще не перевірено.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Noise(NoiseMode),
    HoldCycle(Vec<NoiseMode>),
    Equalizer(Equalizer),
    /// Один рядок таблиці. Кнопку беремо з прочитаної таблиці. Частина моделей зберігає лише перший
    /// рядок повідомлення, тому на кожен - окреме, як у QuickBuds.
    Gesture {
        side: Side,
        tap: Tap,
        button: u8,
        action: TapAction,
    },
    WearDetection(bool),
    GameMode(bool),
    /// Гучний сигнал в обох навушниках.
    Find(bool),
}

impl Write {
    pub fn message(&self, seq: u8) -> Result<Message, ErrorCode> {
        let (cmd, payload) = match self {
            // Окремого підтвердження, що навушники підтримують цей режим, ми не читаємо, а QuickBuds
            // без нього його не пропонує (`decideByEarDevice`). Тому лише показуємо.
            Write::Noise(NoiseMode::TransparencyVoice) => return Err(ErrorCode::NotSupported),
            Write::Noise(mode) => cmd::anc_set(noise_bit(*mode)),
            Write::HoldCycle(modes) if modes.is_empty() => return Err(ErrorCode::Invalid),
            Write::HoldCycle(modes) => cmd::hold_cycle(HOLD_SHARED, mask(modes)),
            Write::Equalizer(preset) => cmd::eq_select(*preset as u8),
            Write::Gesture {
                side,
                tap,
                button,
                action,
            } => {
                if !options(*tap).contains(action) {
                    return Err(ErrorCode::Invalid);
                }
                cmd::gesture_table(&[Binding {
                    dev: device(*side),
                    button: *button,
                    act: act(*tap),
                    func: action_code(*action).ok_or(ErrorCode::Invalid)?,
                }])
            }
            Write::WearDetection(on) => cmd::feature(WEAR, *on),
            Write::GameMode(on) => cmd::feature(GAME, *on),
            Write::Find(on) => cmd::find(*on),
        };
        Ok(Message { cmd, seq, payload })
    }
}

/// Чи є повідомлення одним із дозволених записів. Дивиться на байти, а не на `Write`.
pub fn is_known_write(message: &Message) -> bool {
    match (message.cmd, message.payload.as_slice()) {
        // Режим: рівно один біт із трьох. Утримання: від одного до чотирьох режимів моделі.
        (0x0404, [1, 1, mask]) => [1, 2, 4].contains(mask),
        (0x0404, [2, HOLD_SHARED, mask]) => (1..0x10).contains(mask),
        (0x0406, [slot]) => *slot < 3,
        (0x0401, [1, side, button, act, code]) => {
            (1..=2).contains(side)
                && *button != CALL_BUTTON
                && [1, 2, 3, 6].contains(act)
                && ACTIONS.iter().any(|a| a.1 == *code)
        }
        (0x0403, [id, on]) => [WEAR, GAME].contains(id) && *on < 2,
        (0x0400, [on]) => *on < 2,
        _ => false,
    }
}

/// Місце `slot` режиму в `models.json`. Порядок `NoiseMode` збігається з ним, тест це перевіряє.
fn noise_bit(mode: NoiseMode) -> u8 {
    match mode {
        NoiseMode::Cancelling => 0,
        NoiseMode::Off => 1,
        NoiseMode::Transparency => 2,
        NoiseMode::TransparencyVoice => 3,
    }
}

fn mask(modes: &[NoiseMode]) -> u32 {
    modes.iter().fold(0, |m, mode| m | 1 << noise_bit(*mode))
}

/// Режими утримання. `None`, якщо є біти, яких у цієї моделі немає.
pub fn hold_cycle(reply: &Inbound) -> Option<Vec<NoiseMode>> {
    let Inbound::Anc(Anc::HoldCycle {
        kind: HOLD_SHARED,
        mask: found,
    }) = reply
    else {
        return None;
    };
    let modes: Vec<_> = NoiseMode::ALL
        .into_iter()
        .filter(|m| found >> noise_bit(*m) & 1 == 1)
        .collect();
    (mask(&modes) == *found).then_some(modes)
}

/// Слоти 0, 1, 2; назви для `eqKind` 2 - з `buds_core::types`.
pub fn equalizer(reply: &Inbound) -> Option<Equalizer> {
    let Inbound::EqCurrent(slot) = reply else {
        return None;
    };
    Equalizer::ALL.get(usize::from(*slot)).copied()
}

pub fn wear_detection(reply: &Inbound) -> Option<bool> {
    feature(reply, WEAR)
}

pub fn game_mode(reply: &Inbound) -> Option<bool> {
    feature(reply, GAME)
}

fn feature(reply: &Inbound, id: u8) -> Option<bool> {
    let Inbound::Features(all) = reply else {
        return None;
    };
    all.iter().find(|f| f.0 == id).map(|f| f.1 == 1)
}

/// Чи є хоч один навушник у вусі: біт 1 стану. "Ні" - лише коли відомо про обидва.
pub fn worn(reply: &Inbound) -> Option<bool> {
    let Inbound::Wear(parts, _) = reply else {
        return None;
    };
    let in_ear = |side| parts.iter().find(|p| p.0 == side).map(|p| p.1 & 2 != 0);
    match (in_ear(1), in_ear(2)) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

const TAPS: [Tap; 4] = [Tap::Single, Tap::Double, Tap::Triple, Tap::LongHold];

fn device(side: Side) -> u8 {
    match side {
        Side::Left => 1,
        Side::Right => 2,
    }
}

fn act(tap: Tap) -> u8 {
    match tap {
        Tap::Single => 1,
        Tap::Double => 2,
        Tap::Triple => 3,
        Tap::LongHold => 6,
    }
}

/// Код дії та її біт у полі `options` моделі (розділи 15 і 21.4 опису протоколу).
const ACTIONS: [(TapAction, u8, u64); 9] = [
    (TapAction::None, 0x00, 512),
    (TapAction::PlayPause, 0x01, 4),
    (TapAction::Previous, 0x05, 32),
    (TapAction::Next, 0x06, 64),
    (TapAction::Assistant, 0x03, 1),
    (TapAction::VolumeUp, 0x0B, 8),
    (TapAction::VolumeDown, 0x0C, 16),
    (TapAction::SwitchDevice, 0x0D, 4096),
    (TapAction::GameMode, 0x11, 8192),
];

pub fn action_code(action: TapAction) -> Option<u8> {
    ACTIONS.iter().find(|a| a.0 == action).map(|a| a.1)
}

/// Дії, які модель дозволяє для жесту, за її записом у `models.json`.
pub fn options(tap: Tap) -> Vec<TapAction> {
    let bits = types::find_model(Some(ENCO_AIR2_PRO), None)
        .and_then(|m| m["gestures"].as_array())
        .and_then(|all| all.iter().find(|g| g["gesture"] == act(tap)))
        .and_then(|g| g["options"].as_u64())
        .unwrap_or(0);
    ACTIONS
        .iter()
        .filter(|a| bits & a.2 != 0)
        .map(|a| a.0)
        .collect()
}

/// Жести для показу разом із їхніми місцями в таблиці. Рядків, яких навушники не прислали, немає.
pub fn gestures(reply: &Inbound) -> Vec<Gesture> {
    let Inbound::Gestures(table) = reply else {
        return vec![];
    };
    let mut found = Vec::new();
    for side in [Side::Left, Side::Right] {
        for tap in TAPS {
            let rows: Vec<_> = table
                .iter()
                .filter(|b| (b.dev, b.act) == (device(side), act(tap)) && b.button != CALL_BUTTON)
                .collect();
            let Some(first) = rows.first() else { continue };
            // Рядки одного жесту з різними діями програма однією дією не назве.
            let same = rows.iter().all(|r| r.func == first.func);
            let action = ACTIONS.iter().find(|a| same && a.1 == first.func);
            found.push(Gesture {
                side,
                tap,
                action: action.map_or(TapAction::Other, |a| a.0),
                rows: rows.iter().map(|r| [r.button, r.func]).collect(),
                options: options(tap),
            });
        }
    }
    found
}

/// Команди `01xx` лише питають. `02xx` підписують на події, `04xx` змінюють налаштування.
pub fn is_read(message: &Message) -> bool {
    message.cmd >> 8 == 0x01
}

/// Байти для каналу. Наші запити короткі, тому кадр завжди один.
pub fn encode(message: &Message) -> Vec<u8> {
    wire::encode(message, wire::BUDGET).concat()
}

pub fn cells(found: &[buds_core::msg::Cell]) -> Vec<Cell> {
    let part = |p| match p {
        1 => Some(Part::Left),
        2 => Some(Part::Right),
        3 => Some(Part::Case),
        _ => None,
    };
    let mut cells: Vec<Cell> = found
        .iter()
        .filter_map(|c| {
            Some(Cell {
                part: part(c.part)?,
                percent: c.level,
                charging: Some(c.charging),
            })
        })
        // Закритий кейс і навушник поза зв'язком віддають 0: це "невідомо", а не порожня батарея.
        .filter(|c| (1..=100).contains(&c.percent))
        .collect();
    cells.sort_by_key(|c| c.part as u8);
    cells
}

/// Режим шуму за таблицею Enco Air2 Pro. Для інших моделей біти означають інше, тому `None`.
pub fn noise(product: &str, reply: &Inbound) -> Option<NoiseMode> {
    let Inbound::Anc(Anc::Mode(mask)) = reply else {
        return None;
    };
    if product != ENCO_AIR2_PRO {
        return None;
    }
    match mask {
        0x01 => Some(NoiseMode::Cancelling),
        0x02 => Some(NoiseMode::Off),
        0x04 => Some(NoiseMode::Transparency),
        0x08 => Some(NoiseMode::TransparencyVoice),
        _ => None,
    }
}

pub fn model_name(product: &str) -> Option<&'static str> {
    types::find_model(Some(product), None)?["name"].as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_bytes_of_every_query() {
        let bytes = |q: Query| encode(&q.message(1));
        assert_eq!(
            bytes(Query::Handshake),
            [0xAA, 7, 0, 0, 0x00, 0x01, 1, 0, 0]
        );
        assert_eq!(
            bytes(Query::ProductId),
            [0xAA, 7, 0, 0, 0x03, 0x01, 1, 0, 0]
        );
        assert_eq!(bytes(Query::Firmware), [0xAA, 7, 0, 0, 0x05, 0x01, 1, 0, 0]);
        assert_eq!(
            bytes(Query::Battery),
            [0xAA, 7, 0, 0, 0x06, 0x01, 0xF0, 0, 0]
        );
        assert_eq!(
            bytes(Query::Noise),
            [0xAA, 9, 0, 0, 0x0C, 0x01, 1, 2, 0, 1, 1]
        );
        assert_eq!(
            bytes(Query::HoldCycle),
            [0xAA, 9, 0, 0, 0x0C, 0x01, 1, 2, 0, 2, 1]
        );
        assert_eq!(
            bytes(Query::Equalizer),
            [0xAA, 7, 0, 0, 0x0F, 0x01, 1, 0, 0]
        );
        assert_eq!(bytes(Query::Gestures), [0xAA, 7, 0, 0, 0x08, 0x01, 1, 0, 0]);
        // `statusQuery` цієї моделі: 05 04 06.
        assert_eq!(
            bytes(Query::Features),
            [0xAA, 11, 0, 0, 0x0D, 0x01, 1, 4, 0, 3, 5, 4, 6]
        );
        assert_eq!(
            bytes(Query::Wearing),
            [0xAA, 7, 0, 0, 0x09, 0x01, 0xF2, 0, 0]
        );
    }

    #[test]
    fn every_query_only_reads() {
        assert!(Query::ALL.iter().all(|q| is_read(&q.message(1))));
        for (cmd, payload) in [cmd::anc_set(0), cmd::register(&[1]), cmd::find(true)] {
            assert!(!is_read(&Message {
                cmd,
                seq: 0,
                payload
            }));
        }
    }

    /// Таблиця з docs/PROTOCOLS.md та власні слоти моделі в `models.json` мають збігатися.
    #[test]
    fn noise_table_matches_the_model_list() {
        let model = types::find_model(Some(ENCO_AIR2_PRO), None);
        let modes = types::AncModes::of(model);
        assert_eq!(modes.bit("Off"), Some(1));
        assert_eq!(modes.bit("Transparency"), Some(2));
        assert_eq!(modes.bit("ANC-Medium"), Some(0));
        let read = |mask| noise(ENCO_AIR2_PRO, &Inbound::Anc(Anc::Mode(mask)));
        assert_eq!([1, 2, 4, 8].map(read), NoiseMode::ALL.map(Some));
        assert_eq!(read(3), None);
        assert_eq!(noise("065414", &Inbound::Anc(Anc::Mode(1))), None);
    }

    #[test]
    fn zero_means_unknown() {
        let cell = |part, level| buds_core::msg::Cell {
            part,
            level,
            charging: false,
        };
        let found = cells(&[cell(3, 0), cell(2, 75), cell(1, 80), cell(9, 50)]);
        assert_eq!(
            found
                .iter()
                .map(|c| (c.part, c.percent))
                .collect::<Vec<_>>(),
            [(Part::Left, 80), (Part::Right, 75)]
        );
    }

    #[test]
    fn the_model_is_known() {
        assert_eq!(model_name(ENCO_AIR2_PRO), Some("OPPO Enco Air2 Pro"));
    }

    fn gesture(side: Side, tap: Tap, button: u8, action: TapAction) -> Write {
        Write::Gesture {
            side,
            tap,
            button,
            action,
        }
    }

    /// Маски режимів - з таблиці в docs/PROTOCOLS.md, решта - з розділів 9, 14-18 опису протоколу.
    #[test]
    fn exact_bytes_of_every_write() {
        let cases: [(Write, &[u8]); 14] = [
            (
                Write::Noise(NoiseMode::Cancelling),
                &[4, 4, 1, 3, 0, 1, 1, 1],
            ),
            (Write::Noise(NoiseMode::Off), &[4, 4, 1, 3, 0, 1, 1, 2]),
            (
                Write::Noise(NoiseMode::Transparency),
                &[4, 4, 1, 3, 0, 1, 1, 4],
            ),
            (
                Write::HoldCycle(vec![NoiseMode::Cancelling, NoiseMode::Transparency]),
                &[4, 4, 1, 3, 0, 2, 1, 5],
            ),
            (
                Write::Equalizer(Equalizer::NatureBalance),
                &[6, 4, 1, 1, 0, 0],
            ),
            (Write::Equalizer(Equalizer::BassBoost), &[6, 4, 1, 1, 0, 1]),
            (
                Write::Equalizer(Equalizer::ClearVocals),
                &[6, 4, 1, 1, 0, 2],
            ),
            (
                gesture(Side::Right, Tap::Double, 1, TapAction::Next),
                &[1, 4, 1, 5, 0, 1, 2, 1, 2, 6],
            ),
            (
                gesture(Side::Left, Tap::LongHold, 1, TapAction::VolumeDown),
                &[1, 4, 1, 5, 0, 1, 1, 1, 6, 0x0C],
            ),
            (
                gesture(Side::Left, Tap::Triple, 3, TapAction::Assistant),
                &[1, 4, 1, 5, 0, 1, 1, 3, 3, 3],
            ),
            (Write::WearDetection(true), &[3, 4, 1, 2, 0, 4, 1]),
            (Write::GameMode(false), &[3, 4, 1, 2, 0, 6, 0]),
            (Write::Find(true), &[0, 4, 1, 1, 0, 1]),
            (Write::Find(false), &[0, 4, 1, 1, 0, 0]),
        ];
        for (write, body) in cases {
            let message = write.message(1).unwrap();
            let expect = [&[0xAA, body.len() as u8 + 2, 0, 0][..], body].concat();
            assert_eq!(encode(&message), expect, "{write:?}");
            assert!(is_known_write(&message) && !is_read(&message), "{write:?}");
        }
    }

    #[test]
    fn other_writes_are_not_allowed() {
        let raw = |cmd, payload: &[u8]| {
            is_known_write(&Message {
                cmd,
                seq: 1,
                payload: payload.to_vec(),
            })
        };
        // Режими інших моделей, жест дзвінка, енергозбереження, скидання пари, свої криві.
        for (cmd, payload) in [
            (0x0404, &[1, 1, 0x10][..]),
            // Прозорість із голосом, невідома дія жесту, два рядки в одному повідомленні.
            (0x0401, &[2, 1, 1, 1, 1, 1, 3, 1, 1]),
            (0x0404, &[1, 1, 8]),
            (0x0401, &[1, 1, 1, 1, 0x20]),
            (0x0404, &[1, 1, 0, 8]),
            (0x0404, &[1, 1, 3]),
            (0x0404, &[2, 1, 0]),
            (0x0406, &[3]),
            (0x0401, &[1, 4, 6, 2, 0x1D]),
            (0x0401, &[2, 1, 1, 1, 0]),
            (0x0403, &[0x17, 1]),
            (0x0429, &[3, 1, 2, 3, 4, 5, 6]),
            (0x0418, &[1]),
            (0x0205, &[1, 1]),
        ] {
            assert!(!raw(cmd, payload), "{cmd:04X} {payload:?}");
        }
    }

    #[test]
    fn gesture_menus_come_from_the_model_list() {
        use TapAction::*;
        assert_eq!(options(Tap::Single), [None, PlayPause]);
        assert_eq!(options(Tap::Double), [None, PlayPause, Previous, Next]);
        assert_eq!(options(Tap::Triple), [None, Assistant, GameMode]);
        assert_eq!(
            options(Tap::LongHold),
            [None, VolumeUp, VolumeDown, SwitchDevice]
        );
        let wrong = gesture(Side::Left, Tap::Single, 1, Assistant);
        assert_eq!(wrong.message(1), Err(ErrorCode::Invalid));
    }

    #[test]
    fn gestures_keep_their_place_and_skip_calls() {
        let row = |dev, button, act, func| Binding {
            dev,
            button,
            act,
            func,
        };
        let table = Inbound::Gestures(vec![
            row(1, 6, 2, 0x1D),
            row(1, 3, 2, 5),
            row(1, 4, 2, 5),
            row(2, 1, 1, 0x20),
            row(2, 1, 4, 8),
        ]);
        let found = gestures(&table);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (&found[0].rows[..], found[0].action),
            (&[[3, 5], [4, 5]][..], TapAction::Previous)
        );
        assert_eq!(
            (&found[1].rows[..], found[1].action),
            (&[[1, 0x20]][..], TapAction::Other)
        );
    }

    /// Назви й слоти еквалайзера - з моделі, а не з голови.
    #[test]
    fn equalizer_slots_match_the_model_list() {
        let model = types::find_model(Some(ENCO_AIR2_PRO), None).unwrap();
        assert_eq!(model["eqKind"], 2);
        let slots: Vec<_> = model["eqPresets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["mode"].as_u64(), p["slot"].as_u64()))
            .collect();
        assert_eq!(
            slots,
            [(Some(1), Some(0)), (Some(2), Some(1)), (Some(3), Some(2))]
        );
        assert_eq!(
            equalizer(&Inbound::EqCurrent(1)),
            Some(Equalizer::BassBoost)
        );
        assert_eq!(equalizer(&Inbound::EqCurrent(4)), None);
    }

    #[test]
    fn states() {
        let hold = |mask| hold_cycle(&Inbound::Anc(Anc::HoldCycle { kind: 1, mask }));
        assert_eq!(hold(6), Some(vec![NoiseMode::Off, NoiseMode::Transparency]));
        assert_eq!(hold(0x10), None);
        let wear = |l, r| worn(&Inbound::Wear(vec![(1, l), (2, r), (3, 7)], false));
        assert_eq!(
            (wear(5, 7), wear(1, 4), wear(3, 0)),
            (Some(true), Some(false), Some(true))
        );
        // Про другий навушник нічого не відомо: "ні" було б здогадом.
        let part = |parts| worn(&Inbound::Wear(parts, false));
        assert_eq!((part(vec![(1, 1)]), part(vec![(3, 0)])), (None, None));
        assert_eq!(part(vec![(2, 3)]), Some(true));
        let features = Inbound::Features(vec![(5, 0), (4, 1)]);
        assert_eq!(
            (wear_detection(&features), game_mode(&features)),
            (Some(true), None)
        );
    }
}
