//! Поведінка всього крейта на імітації: порядок команд, збої, зношення пам'яті.

use crate::copy::Copy;
use crate::device::{Answered, Cable, Keyboard, Pace, Port, Usb};
use crate::protocol::{self, BLOCK, Frame, Stored, Write, stored_firmware};
use crate::sim::{Memory, SimPort, lock};
use crate::{CABLE, DONGLES};
use hub_core::bluetooth::Nearby;
use hub_core::change::FN_KEY;
use hub_core::journal::{Access, Journal};
use hub_core::sim::{Scenario, SimHandle};
use hub_core::worker::Device;
use hub_core::{
    Change, Connection, Details, DeviceId, ErrorCode, Glow, KeyAction, KeyBind, KeyColor,
    KeyboardDetails, KeyboardOptions, Layer, Lighting, Macro, MacroStep, Paint, Reading, WriteKind,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Bench {
    keyboard: Keyboard,
    memory: Arc<Mutex<Memory>>,
    handle: SimHandle,
    journal: Journal,
    folder: PathBuf,
}

fn bench(name: &str) -> Bench {
    bench_at(name, Pace::NONE)
}

fn bench_at(name: &str, pace: Pace) -> Bench {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-keyboard")
        .join(name);
    let _ = std::fs::remove_dir_all(&folder);
    let handle = SimHandle::new(Scenario::Ready);
    let port = SimPort::new(handle.clone());
    let (memory, journal) = (port.memory(), Journal::default());
    let copy = Copy::new(Some(&folder), DeviceId::S75);
    let keyboard = Keyboard::new(Box::new(port), journal.clone(), false, copy, pace);
    Bench {
        keyboard,
        memory,
        handle,
        journal,
        folder,
    }
}

impl Bench {
    fn details(&mut self) -> KeyboardDetails {
        details(&self.keyboard.read().unwrap())
    }
    fn flash_writes(&self) -> usize {
        lock(&self.memory).writes
    }
}

fn details(r: &Reading) -> KeyboardDetails {
    match &r.details {
        Details::Keyboard(k) => k.clone(),
        other => panic!("{other:?}"),
    }
}

fn effect(mode: u8, again: bool) -> Change {
    Change::Lighting {
        lighting: Lighting {
            mode,
            color: [9, 8, 7],
            colorful: false,
            brightness: 5,
            speed: 3,
            direction: 0,
        },
        again,
    }
}

fn painted(brightness: u8) -> Change {
    let colors = vec![KeyColor {
        key: 0x04,
        color: [1, 2, 3],
    }];
    Change::Paint {
        paint: Paint { colors, brightness },
        again: false,
    }
}

/// Клавіатура віддає `FD` замість `FF`: це та сама фарба, а не невдалий запис.
#[test]
fn full_white_paint_is_confirmed() {
    let mut b = bench("white");
    let colors = vec![KeyColor {
        key: 0x04,
        color: [255; 3],
    }];
    let paint = Paint {
        colors,
        brightness: 5,
    };
    let change = Change::Paint {
        paint,
        again: false,
    };
    b.keyboard.write(&change).unwrap();
}

fn keymap(layer: Layer, key: u8) -> Change {
    let action = KeyAction::Media { usage: 0xCD };
    Change::Keymap {
        layer,
        binds: vec![KeyBind { key, action }],
        again: false,
    }
}

#[test]
fn reading_never_writes_and_asks_for_colors_once() {
    let mut b = bench("read");
    let k = b.details();
    assert_eq!(k.shown.len(), 80);
    assert!(k.confirmed && k.recalled && !k.elsewhere && k.effect.is_none());
    assert_eq!((k.base, k.fn_layer), (Some(vec![]), Some(vec![])));
    let reads = b.journal.counts();
    b.details();
    assert_eq!(b.journal.counts(), reads);
    assert_eq!((b.flash_writes(), b.journal.counts().1), (0, 0));
}

#[test]
fn the_same_data_is_written_once() {
    let mut b = bench("once");
    for change in [
        effect(7, false),
        painted(5),
        painted(3),
        keymap(Layer::Base, 0x04),
        keymap(Layer::Fn, 0x2C),
    ] {
        assert!(b.keyboard.write(&change).unwrap().wrote, "{change:?}");
        let (writes, (_, sent)) = (b.flash_writes(), b.journal.counts());
        for _ in 0..5 {
            assert!(!b.keyboard.write(&change).unwrap().wrote);
        }
        assert_eq!((b.flash_writes(), b.journal.counts().1), (writes, sent));
    }
    // Коли ефект змінили коліщатком, власник може записати його ще раз сам.
    b.keyboard.write(&effect(7, false)).unwrap();
    let writes = b.flash_writes();
    assert!(b.keyboard.write(&effect(7, true)).unwrap().wrote);
    assert_eq!(b.flash_writes(), writes + 1);
}

#[test]
fn the_copy_survives_a_restart() {
    let mut b = bench("restart");
    b.keyboard.write(&keymap(Layer::Fn, 0x2C)).unwrap();
    b.keyboard.write(&painted(5)).unwrap();
    b.keyboard.write(&effect(3, false)).unwrap();
    let copy = Copy::new(Some(&b.folder), DeviceId::S75).now;
    assert_eq!(copy.glow, Some(Glow::Effect));
    assert_eq!(copy.fn_layer.as_ref().map(Vec::len), Some(1));
    // Власні кольори не губляться, коли вибрано ефект.
    assert_eq!(copy.paint.unwrap().colors.len(), 1);
    assert!(copy.unsure.is_empty() && copy.recalled);
    assert_eq!(copy.base, Some(vec![]));
}

/// Кабель висмикнули: після кожного з пакетів по черзі.
#[test]
fn a_broken_write_is_never_repeated_or_finished() {
    for left in 0..13 {
        let mut b = bench(&format!("cut-{left}"));
        b.keyboard.write(&keymap(Layer::Fn, 0x36)).unwrap();
        lock(&b.memory).cut_after = Some(left);
        let (_, sent) = b.journal.counts();
        let result = b.keyboard.write(&keymap(Layer::Fn, 0x2C));
        assert_eq!(result, Err(ErrorCode::Interrupted), "{left}");
        // Після збою жодного нового пакета.
        assert_eq!(b.journal.counts().1, sent + left + 1);
        assert_eq!(b.details().unsure, [WriteKind::KeyboardFn]);
        // Те саме "Застосувати" тепер записує, бо стан невідомий.
        lock(&b.memory).cut_after = None;
        assert!(b.keyboard.write(&keymap(Layer::Fn, 0x2C)).unwrap().wrote);
        assert!(b.details().unsure.is_empty());
    }
}

/// Читання кольорів закінчується командою "кінець": після обриву вона зберегла б половину даних.
#[test]
fn colors_are_not_read_after_a_broken_write() {
    let mut b = bench("quiet");
    lock(&b.memory).cut_after = Some(5);
    assert!(b.keyboard.write(&keymap(Layer::Fn, 0x2C)).is_err());
    lock(&b.memory).cut_after = None;
    let sent = b.journal.counts();
    // Кабель перепід'єднали, а тоді ще й програму запустили знову.
    b.handle.set(Scenario::Absent);
    let _ = b.keyboard.read();
    b.handle.set(Scenario::Ready);
    assert!(b.details().shown.is_empty());
    let port = SimPort::new(b.handle.clone());
    let copy = Copy::new(Some(&b.folder), DeviceId::S75);
    let journal = b.journal.clone();
    let mut again = Keyboard::new(Box::new(port), journal, true, copy, Pace::NONE);
    assert!(details(&again.read().unwrap()).shown.is_empty());
    assert_eq!(b.journal.counts(), sent);
    b.keyboard.write(&keymap(Layer::Fn, 0x2C)).unwrap();
    assert_eq!(b.details().shown.len(), 80);
}

#[test]
fn an_unclear_end_is_not_called_a_success() {
    let mut b = bench("vague");
    lock(&b.memory).vague_end = true;
    let result = b.keyboard.write(&effect(1, false));
    assert_eq!(result, Err(ErrorCode::Unconfirmed));
    // Початок, команда, дані, "кінець" тричі, "застосувати".
    assert_eq!((b.journal.counts().1, b.flash_writes()), (7, 1));
    assert_eq!(b.details().unsure, [WriteKind::KeyboardLight]);
}

#[test]
fn an_unclear_end_does_not_leave_the_mode_without_its_colors() {
    let mut b = bench("vague-paint");
    lock(&b.memory).vague_end = true;
    let result = b.keyboard.write(&painted(5));
    assert_eq!((result, b.flash_writes()), (Err(ErrorCode::Unconfirmed), 2));
    assert_eq!(b.details().unsure, [WriteKind::KeyboardPaint]);
}

#[test]
fn the_order_of_a_list_is_not_a_change() {
    let mut b = bench("order");
    let list = |keys: [u8; 2]| Change::Paint {
        paint: Paint {
            colors: keys
                .map(|key| KeyColor {
                    key,
                    color: [key; 3],
                })
                .to_vec(),
            brightness: 5,
        },
        again: false,
    };
    assert!(b.keyboard.write(&list([4, 5])).unwrap().wrote);
    assert!(!b.keyboard.write(&list([5, 4])).unwrap().wrote);
}

#[test]
fn a_refused_write_changes_nothing() {
    let mut b = bench("refused");
    b.keyboard.write(&effect(1, false)).unwrap();
    b.handle.set(Scenario::Refusing);
    let (_, sent) = b.journal.counts();
    assert_eq!(b.keyboard.write(&effect(2, false)), Err(ErrorCode::Refused));
    // Перша спроба й два повтори.
    assert_eq!((b.journal.counts().1 - sent, b.flash_writes()), (3, 1));
    let k = b.details();
    assert_eq!((k.effect.unwrap().mode, k.unsure.len()), (1, 0));
}

#[test]
fn a_busy_keyboard_gets_a_second_chance() {
    let mut b = bench("busy");
    lock(&b.memory).busy = 2;
    assert!(b.keyboard.write(&effect(4, false)).unwrap().wrote);
    assert_eq!(b.flash_writes(), 1);
}

/// Клавіатуру впізнали через кабель, потім кабель від'єднали.
fn on_dongle(name: &str) -> Bench {
    let mut b = bench(name);
    b.details();
    b.handle.set(Scenario::Low);
    b.details();
    b
}

#[test]
fn an_unknown_dongle_is_left_alone() {
    let mut b = bench("dongle");
    b.handle.set(Scenario::Low);
    // Доки клавіатуру не бачили через кабель, донгл не питаємо.
    let r = b.keyboard.read().unwrap();
    assert!(r.battery.is_empty() && !details(&r).confirmed);
    let result = b.keyboard.write(&effect(1, false));
    assert_eq!(result, Err(ErrorCode::NeedCable));
    assert_eq!(b.journal.counts(), (0, 0));
}

#[test]
fn dongle_gives_the_battery_and_the_firmware() {
    let mut b = on_dongle("dongle-read");
    let r = b.keyboard.read().unwrap();
    assert_eq!(
        (r.connection, r.battery[0].percent, r.firmware.as_deref()),
        (Connection::Dongle, 9, Some("1.10"))
    );
    // За цим ID лежать кольори, збережені через кабель.
    assert_eq!(r.id, "0C45:800A");
    assert_eq!(b.journal.counts().1, 0);
}

#[test]
fn dongle_writes_the_same_memory_as_the_cable() {
    let changes = [
        effect(7, false),
        painted(3),
        keymap(Layer::Base, 0x04),
        keymap(Layer::Fn, 0x2C),
    ];
    let (mut cable, mut radio) = (bench("same-cable"), on_dongle("same-dongle"));
    for change in &changes {
        for b in [&mut cable, &mut radio] {
            assert!(b.keyboard.write(change).unwrap().wrote, "{change:?}");
            let (writes, sent) = (b.flash_writes(), b.journal.counts());
            assert!(!b.keyboard.write(change).unwrap().wrote);
            assert_eq!((b.flash_writes(), b.journal.counts()), (writes, sent));
        }
    }
    let flash = |b: &Bench| lock(&b.memory).flash.clone();
    let (mut a, mut b) = (flash(&cable), flash(&radio));
    // Кінцева мітка ефекту стоїть в іншому місці: пакет удвічі довший за кадр.
    for all in [&mut a, &mut b] {
        all.get_mut(&0x13).unwrap().truncate(14);
    }
    assert_eq!(a, b);
}

/// Останній кадр донгла доповнено нулями, і вони лягають за блоком: кабель однаково має його читати.
#[test]
fn what_the_dongle_wrote_can_be_read_and_replaced_over_the_cable() {
    let mut b = on_dongle("dongle-then-cable");
    b.details();
    for change in [painted(5), keymap(Layer::Base, 5), keymap(Layer::Fn, 6)] {
        b.keyboard.write(&change).unwrap();
    }
    // Щоб видно було саме прочитане, а не копію програми.
    foreign_layer(&b, Write::FnKeys, &[]);
    b.handle.set(Scenario::Ready);
    let now = replug(&mut b);
    assert_eq!(now.fn_layer, Some(vec![]));
    assert!(now.base.is_some_and(|base| base.len() == 1));
    b.keyboard.write(&keymap(Layer::Base, 7)).unwrap();
}

/// Кадр загубився: після кожного з кадрів по черзі.
#[test]
fn a_lost_frame_stops_the_dongle_write() {
    for left in 0..21 {
        let mut b = on_dongle(&format!("lost-{left}"));
        // Ще один кадр - запитання, чи це S75 Pro.
        lock(&b.memory).cut_after = Some(left + 1);
        let result = b.keyboard.write(&keymap(Layer::Fn, 0x2C));
        let error = if left == 20 {
            ErrorCode::Unconfirmed
        } else {
            ErrorCode::Interrupted
        };
        assert_eq!(result, Err(error), "{left}");
        assert_eq!(b.journal.counts().1, left + 1);
        assert_eq!(
            b.keyboard.write(&keymap(Layer::Fn, 0x2C)),
            Err(ErrorCode::Asleep)
        );
        assert_eq!(b.journal.counts().1, left + 1);
        lock(&b.memory).cut_after = None;
        assert_eq!(b.details().unsure, [WriteKind::KeyboardFn]);
        assert!(b.keyboard.write(&keymap(Layer::Fn, 0x2C)).unwrap().wrote);
        assert!(b.details().unsure.is_empty());
    }
}

#[test]
fn a_failed_send_still_counts_as_written() {
    let mut b = on_dongle("broken-send");
    lock(&b.memory).broken_send = true;
    let result = b.keyboard.write(&effect(1, false));
    assert_eq!(result, Err(ErrorCode::Interrupted));
    assert_eq!(b.journal.counts().1, 1);
    assert_eq!(b.details().unsure, [WriteKind::KeyboardLight]);
}

#[test]
fn a_silent_or_foreign_keyboard_gets_no_write() {
    let mut b = on_dongle("foreign");
    lock(&b.memory).cut_after = Some(0);
    assert_eq!(b.keyboard.write(&effect(1, false)), Err(ErrorCode::Asleep));
    lock(&b.memory).cut_after = None;
    lock(&b.memory).foreign = true;
    let result = b.keyboard.write(&effect(1, false));
    assert_eq!(result, Err(ErrorCode::NeedCable));
    assert_eq!((b.journal.counts().1, b.flash_writes()), (0, 0));
    assert!(b.details().unsure.is_empty());
}

#[test]
fn consent_for_one_connection_is_not_used_for_another() {
    let mut b = bench("moved");
    b.details();
    b.handle.set(Scenario::Low);
    assert_eq!(b.keyboard.write(&effect(1, false)), Err(ErrorCode::Moved));
    assert_eq!(b.journal.counts().1, 0);
}

#[test]
fn bluetooth_gives_only_the_battery() {
    let mut b = on_dongle("bluetooth");
    let sent = b.journal.counts();
    b.handle.set(Scenario::Bluetooth);
    let r = b.keyboard.read().unwrap();
    assert_eq!(
        (r.connection, r.battery[0].percent),
        (Connection::Bluetooth, 64)
    );
    let result = b.keyboard.write(&effect(1, false));
    assert_eq!(result, Err(ErrorCode::OverBluetooth));
    assert_eq!(b.journal.counts(), sent);
}

#[test]
fn nothing_is_written_without_a_place_for_the_copy() {
    let port = SimPort::new(SimHandle::new(Scenario::Ready));
    let (memory, journal) = (port.memory(), Journal::default());
    let mut k = Keyboard::new(
        Box::new(port),
        journal,
        true,
        Copy::new(None, DeviceId::S75),
        Pace::NONE,
    );
    assert_eq!(k.write(&effect(1, false)), Err(ErrorCode::CopyFailed));
    assert_eq!(k.write(&keymap(Layer::Fn, FN_KEY)), Err(ErrorCode::Invalid));
    assert_eq!(lock(&memory).writes, 0);
}

/// Донгл і кабель у списку, інша програма тримає клавіатуру: мовчимо.
struct Fake {
    all: Vec<Usb>,
    taken: bool,
}

impl Port for Fake {
    fn screen(&self) -> Result<Box<dyn crate::Screen>, ErrorCode> {
        Err(ErrorCode::NotSupported)
    }
    fn list(&self) -> Result<Vec<Usb>, ErrorCode> {
        Ok(self.all.clone())
    }
    fn is_taken(&self) -> bool {
        self.taken
    }
    fn cable(&self) -> Result<Box<dyn Cable + Send>, ErrorCode> {
        assert!(!self.taken);
        Err(ErrorCode::Io)
    }
    fn radio(&self, _: &Frame) -> Result<Option<Answered>, ErrorCode> {
        assert!(!self.taken);
        Ok(None)
    }
    fn bluetooth(&self) -> Option<Nearby> {
        None
    }
}

fn fake(ids: &[(u16, u16)], seen: bool, taken: bool) -> Keyboard {
    let usb = |id: &(u16, u16)| Usb {
        id: *id,
        release: 0x0110,
    };
    let all = ids.iter().map(usb).collect();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-keyboard/fake");
    Keyboard::new(
        Box::new(Fake { all, taken }),
        Journal::default(),
        seen,
        Copy::new(Some(&folder), DeviceId::S75),
        Pace::NONE,
    )
}

#[test]
fn cable_wins_and_gives_the_firmware() {
    let r = fake(&[(0x1532, 0x009C), DONGLES[0], CABLE], false, false)
        .read()
        .unwrap();
    assert_eq!(
        (r.connection, r.firmware.as_deref(), r.id.as_str()),
        (Connection::Cable, Some("1.10"), "0C45:800A")
    );
    assert!(details(&r).confirmed);
}

#[test]
fn a_shared_dongle_is_not_trusted_until_the_cable_was_seen() {
    let r = fake(&[DONGLES[0]], false, false).read().unwrap();
    assert_eq!((r.connection, r.firmware), (Connection::Dongle, None));
    let asleep = fake(&[DONGLES[1]], true, false).read();
    assert_eq!(asleep, Err(ErrorCode::Asleep));
}

#[test]
fn stays_silent_while_another_program_talks() {
    assert!(fake(&[CABLE], true, true).read().is_ok());
    assert!(fake(&[DONGLES[0]], true, true).read().is_ok());
    let result = fake(&[CABLE], true, true).write(&effect(1, false));
    assert_eq!(result, Err(ErrorCode::Conflict));
}

#[test]
fn nothing_found() {
    let r = fake(&[(0x1532, 0x009C)], true, false).read();
    assert_eq!(r, Err(ErrorCode::NotFound));
}

#[test]
fn the_journal_knows_reads_from_writes() {
    let mut b = bench("journal");
    b.keyboard.write(&effect(1, false)).unwrap();
    let kinds: Vec<_> = b.journal.entries().iter().map(|e| e.access).collect();
    assert_eq!(
        kinds.iter().filter(|a| **a == Access::Write).count(),
        5,
        "{kinds:?}"
    );
}

#[test]
fn stored_memory_is_read_and_never_written() {
    let mut b = bench("stored");
    b.keyboard.write(&painted(5)).unwrap();
    let written = b.journal.counts().1;
    for hasty in [false, true] {
        lock(&b.memory).hasty = hasty;
        let info = b.keyboard.stored(Stored::Info).unwrap();
        assert_eq!(stored_firmware(&info), Some(0x0110));
        let light = b.keyboard.stored(Stored::Light).unwrap();
        assert_eq!((light[0], light[9]), (0x80, 5));
        let colors = b.keyboard.stored(Stored::Colors).unwrap();
        assert_eq!(colors.len(), BLOCK);
        assert!(colors.windows(3).any(|w| w == [1, 2, 3]));
        assert_eq!(b.keyboard.stored(Stored::FnKeys).unwrap(), [0xFF; BLOCK]);
    }
    assert_eq!(b.journal.counts().1, written);
    assert_eq!(lock(&b.memory).writes, 2);
}

#[test]
fn firmware_without_stored_reads_is_left_alone() {
    let b = bench("forgetful");
    lock(&b.memory).forgetful = true;
    let sent = b.journal.counts();
    let refused = b.keyboard.stored(Stored::Info);
    assert_eq!(refused, Err(ErrorCode::NotSupported));
    // Перша спроба й два повтори, жодного "кінця".
    assert_eq!(b.journal.counts(), (sent.0 + 3, sent.1));
    // Прочитати не вдалося, тож і писати не можна.
    let mut b = b;
    assert!(!b.details().recalled);
    for change in [effect(1, false), painted(5), keymap(Layer::Fn, 0x2C)] {
        assert_eq!(b.keyboard.write(&change), Err(ErrorCode::NotSupported));
    }
    assert_eq!((b.flash_writes(), b.journal.counts().1), (0, 0));
}

#[test]
fn stored_reads_check_the_sum_and_a_broken_write() {
    let mut b = bench("garbled");
    lock(&b.memory).garbled = true;
    assert_eq!(b.keyboard.stored(Stored::Info), Err(ErrorCode::BadReply));
    lock(&b.memory).garbled = false;
    lock(&b.memory).cut_after = Some(4);
    assert!(b.keyboard.write(&painted(5)).is_err());
    lock(&b.memory).cut_after = None;
    let sent = b.journal.counts();
    assert_eq!(b.keyboard.stored(Stored::Info), Err(ErrorCode::Conflict));
    assert_eq!(b.keyboard.lamps(), Err(ErrorCode::Conflict));
    assert_eq!(b.journal.counts(), sent);
}

#[test]
fn stored_requests_are_the_documented_ones() {
    let bytes = Stored::ALL.map(|s| {
        let p = crate::protocol::command(s as u8, s.count());
        assert!(p[2..8].iter().chain(&p[9..]).all(|b| *b == 0));
        (p[0], p[1], p[8])
    });
    let known = [
        (4, 0x05, 1),
        (4, 0x12, 1),
        (4, 0x16, 1),
        (4, 0x22, 9),
        (4, 0x10, 9),
        (4, 0x26, 9),
        (4, 0x14, 48),
    ];
    assert_eq!(bytes, known);
    let other = [0x40, 0x30, 0, 0, 0x45, 0x0C, 0x0B, 0x80, 0x10, 0x01];
    assert_eq!(stored_firmware(&other), None);
}

/// Наче шар записала інша програма: клавіша й чотири байти її дії.
fn foreign_layer(b: &Bench, write: Write, cells: &[(u8, [u8; 4])]) {
    let binds: Vec<_> = cells
        .iter()
        .map(|(key, raw)| KeyBind {
            key: *key,
            action: KeyAction::Other { raw: *raw },
        })
        .collect();
    let data = protocol::keys(write, &binds).unwrap()[0].data.concat();
    lock(&b.memory).flash.insert(write as u8, data);
}

fn replug(b: &mut Bench) -> KeyboardDetails {
    b.handle.set(Scenario::Absent);
    let _ = b.keyboard.read();
    b.handle.set(Scenario::Ready);
    b.details()
}

#[test]
fn what_another_program_stored_is_shown_and_kept() {
    const MACRO: [u8; 4] = [0x06, 0x01, 0x02, 0x03];
    let mut b = bench("foreign-layer");
    foreign_layer(
        &b,
        Write::FnKeys,
        &[(0x04, MACRO), (0x2C, [0x03, 0xCD, 0, 0])],
    );
    let seen = b.details().fn_layer.unwrap();
    let odd = KeyBind {
        key: 0x04,
        action: KeyAction::Other { raw: MACRO },
    };
    let pause = KeyBind {
        key: 0x2C,
        action: KeyAction::Media { usage: 0xCD },
    };
    assert_eq!(seen, [odd, pause]);
    // Додали одну дію: решта шару лишилася байт у байт.
    let write = |binds: Vec<KeyBind>| Change::Keymap {
        layer: Layer::Fn,
        binds,
        again: false,
    };
    let next = KeyBind {
        key: 0x36,
        action: KeyAction::Media { usage: 0xB6 },
    };
    b.keyboard.write(&write(vec![next, pause, odd])).unwrap();
    let all = lock(&b.memory).flash[&(Write::FnKeys as u8)].clone();
    assert!(all.as_chunks::<4>().0.contains(&MACRO));
    assert_eq!(replug(&mut b).fn_layer.unwrap(), [odd, pause, next]);
    // Чужих байтів для іншої клавіші програма не приймає.
    let moved = KeyBind { key: 0x05, ..odd };
    let writes = b.flash_writes();
    assert_eq!(
        b.keyboard.write(&write(vec![moved])),
        Err(ErrorCode::Invalid)
    );
    assert_eq!(b.flash_writes(), writes);
}

/// Інша програма записала щось, поки вікно показувало старе.
#[test]
fn unseen_changes_are_shown_before_they_can_be_replaced() {
    let mut b = bench("stale");
    b.details();
    foreign_layer(&b, Write::FnKeys, &[(0x05, [0x03, 0xCD, 0, 0])]);
    let change = keymap(Layer::Fn, 0x2C);
    assert_eq!(b.keyboard.write(&change), Err(ErrorCode::Stale));
    assert_eq!((b.flash_writes(), b.journal.counts().1), (0, 0));
    let k = b.details();
    assert_eq!(k.fn_layer.unwrap()[0].key, 0x05);
    assert!(k.unsure.is_empty());
    // Тепер власник це бачив, і рішення його.
    assert!(b.keyboard.write(&change).unwrap().wrote);
}

#[test]
fn a_layer_that_cannot_be_understood_is_not_replaced() {
    let mut b = bench("odd-layer");
    foreign_layer(&b, Write::BaseKeys, &[]);
    // Комірка самої Fn.
    let fn_at = usize::from(protocol::fn_index()) * 4;
    lock(&b.memory).flash.get_mut(&0x11).unwrap()[fn_at] = 0x02;
    assert_eq!(b.details().base, None);
    let base = keymap(Layer::Base, 0x04);
    assert_eq!(b.keyboard.write(&base), Err(ErrorCode::NeedRead));
    // Те саме через донгл, а решті це не заважає.
    b.handle.set(Scenario::Low);
    b.details();
    assert_eq!(b.keyboard.write(&base), Err(ErrorCode::NeedRead));
    assert_eq!(b.flash_writes(), 0);
    assert!(b.keyboard.write(&keymap(Layer::Fn, 0x04)).unwrap().wrote);
}

#[test]
fn every_cable_write_is_read_back() {
    for change in [
        effect(7, false),
        painted(3),
        keymap(Layer::Base, 0x04),
        keymap(Layer::Fn, 0x2C),
    ] {
        let mut b = bench("stuck");
        b.details();
        lock(&b.memory).stuck = true;
        let result = b.keyboard.write(&change);
        assert_eq!(result, Err(ErrorCode::NotApplied), "{change:?}");
        // Показуємо те, що в клавіатурі насправді.
        let k = b.details();
        assert!(k.unsure.is_empty() && k.glow.is_none());
        assert_eq!((k.base, k.fn_layer), (Some(vec![]), Some(vec![])));
        lock(&b.memory).stuck = false;
        assert!(b.keyboard.write(&change).unwrap().wrote);
    }
}

#[test]
fn a_failed_read_before_a_write_stops_it() {
    let mut b = bench("no-read");
    b.details();
    lock(&b.memory).garbled = true;
    let result = b.keyboard.write(&keymap(Layer::Fn, 0x2C));
    assert_eq!(result, Err(ErrorCode::BadReply));
    assert_eq!((b.flash_writes(), b.journal.counts().1), (0, 0));
    assert!(b.details().unsure.is_empty());
}

#[test]
fn a_busy_keyboard_is_asked_again() {
    let mut b = bench("busy-read");
    lock(&b.memory).busy_reads = 2;
    assert!(b.details().recalled);
}

/// Режим змінили на самій клавіатурі: збережене не змінилося, а світить інше.
#[test]
fn lighting_changed_on_the_keyboard_is_noticed() {
    let mut b = bench("elsewhere");
    b.keyboard.write(&effect(1, false)).unwrap();
    assert!(!replug(&mut b).elsewhere);
    lock(&b.memory).dark = true;
    let k = replug(&mut b);
    assert!(k.elsewhere);
    assert_eq!((k.effect.unwrap().mode, k.glow), (1, Some(Glow::Effect)));
    // За рухомим ефектом цього не визначити, тому й не кажемо.
    b.keyboard.write(&effect(7, false)).unwrap();
    assert!(!b.details().elsewhere);
    assert!(!replug(&mut b).elsewhere);
}

/// Діагностика може працювати поруч із програмою, тож через кабель мовчить.
#[test]
fn a_quiet_keyboard_sends_nothing_over_the_cable() {
    let b = bench("quiet-cli");
    let mut k = b.keyboard.quiet();
    assert!(details(&k.read().unwrap()).confirmed);
    assert_eq!(b.journal.counts(), (0, 0));
    assert!(!b.folder.exists());
    assert_eq!(k.write(&effect(1, false)), Err(ErrorCode::Conflict));
    assert_eq!(b.journal.counts(), (0, 0));
}

/// Дані записано повністю, а звірити не вдалося: читати далі можна, ще один запис не потрібен.
#[test]
fn a_failed_check_does_not_ask_for_another_write() {
    let mut b = bench("no-check");
    b.details();
    lock(&b.memory).garbled_after_write = true;
    let change = keymap(Layer::Fn, 0x2C);
    assert_eq!(b.keyboard.write(&change), Err(ErrorCode::Unconfirmed));
    lock(&b.memory).garbled = false;
    let k = b.details();
    assert!(k.unsure.is_empty());
    assert_eq!(k.fn_layer.map(|l| l.len()), Some(1));
    assert!(!b.keyboard.write(&change).unwrap().wrote);
    assert_eq!(b.flash_writes(), 1);
}

#[test]
fn an_interrupted_write_is_finished_before_another_one() {
    let mut b = bench("unfinished");
    b.details();
    lock(&b.memory).cut_after = Some(5);
    let first = keymap(Layer::Fn, 0x2C);
    assert_eq!(b.keyboard.write(&first), Err(ErrorCode::Interrupted));
    lock(&b.memory).cut_after = None;
    let sent = b.journal.counts();
    for other in [keymap(Layer::Base, 0x04), painted(5)] {
        assert_eq!(b.keyboard.write(&other), Err(ErrorCode::Unfinished));
    }
    assert_eq!(b.journal.counts(), sent);
    b.keyboard.write(&first).unwrap();
    b.keyboard.write(&keymap(Layer::Base, 0x04)).unwrap();
}

/// Призначення на самій клавіатурі не змінити, тож однакових даних удруге не пишемо.
#[test]
fn the_same_layer_is_not_worn_again() {
    let mut b = bench("no-wear");
    b.keyboard.write(&keymap(Layer::Fn, 0x2C)).unwrap();
    let Change::Keymap { layer, binds, .. } = keymap(Layer::Fn, 0x2C) else {
        unreachable!()
    };
    let again = Change::Keymap {
        layer,
        binds,
        again: true,
    };
    assert!(!b.keyboard.write(&again).unwrap().wrote);
    assert_eq!(b.flash_writes(), 1);
}

#[test]
fn unknown_lighting_is_kept_and_not_silently_replaced() {
    let mut b = bench("odd-light");
    b.details();
    let mut light = vec![0; 64];
    light[0] = 77;
    lock(&b.memory).flash.insert(Write::Light as u8, light);
    let change = effect(1, false);
    assert_eq!(b.keyboard.write(&change), Err(ErrorCode::Stale));
    let k = b.details();
    assert_eq!((k.glow, k.odd_light.unwrap()[0]), (None, 77));
    assert!(b.keyboard.write(&change).unwrap().wrote);
    assert_eq!(b.details().odd_light, None);
}

fn tap(key: u8) -> Vec<MacroStep> {
    vec![
        MacroStep::Down { key },
        MacroStep::Pause { ms: 30 },
        MacroStep::Up { key },
    ]
}

fn makro(name: &str, steps: Vec<MacroStep>, repeat: u16) -> Macro {
    Macro {
        name: name.into(),
        steps,
        repeat,
    }
}

fn macros(all: &[Macro]) -> Change {
    Change::Macros {
        macros: all.to_vec(),
    }
}

fn play(key: u8, index: u8) -> Change {
    let action = KeyAction::Macro { index };
    Change::Keymap {
        layer: Layer::Fn,
        binds: vec![KeyBind { key, action }],
        again: false,
    }
}

#[test]
fn macros_are_written_checked_and_keep_their_names() {
    let mut b = bench("macros");
    assert_eq!(b.details().macros, Some(vec![]));
    let all = [makro("Привіт", tap(4), 3), makro("", tap(5), 1)];
    assert!(b.keyboard.write(&macros(&all)).unwrap().wrote);
    assert!(!b.keyboard.write(&macros(&all)).unwrap().wrote);
    assert_eq!(b.flash_writes(), 1);
    // Власні призначення знову діють.
    assert!(!lock(&b.memory).bypassed);
    assert_eq!(replug(&mut b).macros.unwrap(), all);
    // Інша назва - не привід зношувати пам'ять.
    let renamed = [makro("Hi", tap(4), 3), makro("", tap(5), 1)];
    b.keyboard.write(&macros(&renamed)).unwrap();
    assert_eq!(b.details().macros.unwrap()[0].name, "Hi");
    assert_eq!(b.flash_writes(), 1);
}

#[test]
fn macros_from_another_program_are_shown_and_kept() {
    let mut b = bench("foreign-macros");
    // Залипла клавіша й незнайомий крок: свого такого програма не запише, а чужий збереже.
    let odd = vec![MacroStep::Down { key: 9 }, MacroStep::Other { raw: [7; 4] }];
    let foreign = [makro("", odd.clone(), 1), makro("", tap(6), 1)];
    let data = protocol::macros(&foreign).unwrap()[0].data.concat();
    lock(&b.memory).flash.insert(Write::Macros as u8, data);
    assert_eq!(b.details().macros.as_deref(), Some(&foreign[..]));
    let own = makro("Мій", tap(7), 1);
    let next = [foreign[0].clone(), foreign[1].clone(), own.clone()];
    b.keyboard.write(&macros(&next)).unwrap();
    assert_eq!(replug(&mut b).macros.unwrap(), next);
    for bad in [
        [own.clone(), foreign[0].clone()],
        [foreign[0].clone(), makro("", odd.clone(), 1)],
        // Залипла клавіша не має повторюватися.
        [makro("", odd, 2), foreign[1].clone()],
    ] {
        assert_eq!(b.keyboard.write(&macros(&bad)), Err(ErrorCode::Invalid));
    }
    assert_eq!(b.flash_writes(), 1);
}

#[test]
fn a_macro_on_a_key_cannot_disappear() {
    let mut b = bench("used-macro");
    b.details();
    // Порожнього місця не призначити.
    assert_eq!(b.keyboard.write(&play(4, 0)), Err(ErrorCode::Invalid));
    let all = [makro("", tap(4), 1), makro("", tap(5), 1)];
    b.keyboard.write(&macros(&all)).unwrap();
    b.keyboard.write(&play(4, 1)).unwrap();
    let writes = b.flash_writes();
    let result = b.keyboard.write(&macros(&all[..1]));
    assert_eq!(
        (result, b.flash_writes()),
        (Err(ErrorCode::Invalid), writes)
    );
    // Вільний прибрати можна, а номер другого лишається тим самим.
    let left = [makro("", vec![], 1), all[1].clone()];
    b.keyboard.write(&macros(&left)).unwrap();
    assert_eq!(replug(&mut b).macros.unwrap(), left);
}

#[test]
fn unseen_macros_stop_the_write() {
    let mut b = bench("stale-macros");
    b.details();
    let data = protocol::macros(&[makro("", tap(6), 1)]).unwrap()[0]
        .data
        .concat();
    lock(&b.memory).flash.insert(Write::Macros as u8, data);
    let mine = macros(&[makro("", tap(4), 1)]);
    assert_eq!(b.keyboard.write(&mine), Err(ErrorCode::Stale));
    assert_eq!(b.flash_writes(), 0);
    assert_eq!(b.details().macros.unwrap()[0].steps, tap(6));
}

/// Прошивка може не віддавати лише макросів: решта від цього не страждає.
#[test]
fn a_keyboard_that_hides_its_macros_still_works() {
    let mut b = bench("no-macros");
    lock(&b.memory).no_macros = true;
    let k = b.details();
    assert_eq!((k.recalled, k.macros), (true, None));
    let mine = macros(&[makro("", tap(4), 1)]);
    assert_eq!(b.keyboard.write(&mine), Err(ErrorCode::NotSupported));
    b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap();
    assert_eq!(b.flash_writes(), 1);
}

#[test]
fn a_broken_macro_write_is_not_finished() {
    for left in [0, 1, 2, 5, 9] {
        let mut b = bench(&format!("macro-cut-{left}"));
        b.details();
        lock(&b.memory).cut_after = Some(left);
        let mine = macros(&[makro("", tap(4), 1)]);
        assert_eq!(b.keyboard.write(&mine), Err(ErrorCode::Interrupted));
        assert_eq!(b.journal.counts().1, left + 1);
        assert_eq!(b.details().unsure, [WriteKind::KeyboardMacros]);
        lock(&b.memory).cut_after = None;
        assert!(b.keyboard.write(&mine).unwrap().wrote);
    }
}

#[test]
fn short_macros_go_over_the_dongle_and_long_ones_need_the_cable() {
    let mut b = on_dongle("macro-dongle");
    let short = [makro("a", tap(4), 2)];
    b.keyboard.write(&macros(&short)).unwrap();
    let long = [makro("a", tap(4), 60)];
    assert_eq!(b.keyboard.write(&macros(&long)), Err(ErrorCode::OnlyCable));
    assert_eq!(b.flash_writes(), 1);
    b.handle.set(Scenario::Ready);
    assert_eq!(b.details().macros.unwrap(), short);
    b.keyboard.write(&macros(&long)).unwrap();
}

/// До суми прочитаних макросів прошивка додає початок шару Fn: Esc і ряд F.
#[test]
fn macros_are_read_next_to_a_used_fn_row() {
    let mut b = bench("macro-sum");
    b.keyboard.write(&keymap(Layer::Fn, 0x3E)).unwrap();
    let mine = [makro("", tap(4), 1)];
    b.keyboard.write(&macros(&mine)).unwrap();
    assert_eq!(replug(&mut b).macros.unwrap(), mine);
}

/// Остання команда повертає власні призначення: без неї запис не вважаємо вдалим.
#[test]
fn a_busy_last_command_is_repeated() {
    for (busy, result) in [(2, Ok(())), (3, Err(ErrorCode::Unconfirmed))] {
        let mut b = bench("macro-last");
        b.details();
        lock(&b.memory).busy_last = busy;
        let mine = macros(&[makro("", tap(4), 1)]);
        assert_eq!(b.keyboard.write(&mine).map(drop), result);
        assert_eq!(lock(&b.memory).bypassed, result.is_err());
        assert_eq!(b.details().unsure.is_empty(), result.is_ok());
    }
}

#[test]
fn unread_macros_are_not_shown_as_known_and_are_asked_again() {
    let mut b = bench("macro-again");
    let mine = [makro("Мій", tap(4), 2)];
    b.keyboard.write(&macros(&mine)).unwrap();
    lock(&b.memory).no_macros = true;
    assert_eq!(replug(&mut b).macros, None);
    lock(&b.memory).no_macros = false;
    // Разом із назвою, яку знає лише програма.
    assert_eq!(b.details().macros.unwrap(), mine);
    // Без кінця не питаємо.
    lock(&b.memory).no_macros = true;
    replug(&mut b);
    b.details();
    b.details();
    let reads = b.journal.counts();
    b.details();
    assert_eq!(b.journal.counts(), reads);
}

#[test]
fn a_macro_is_not_removed_while_a_layer_is_unknown() {
    let mut b = bench("macro-odd-layer");
    let mine = [makro("", tap(4), 1)];
    b.keyboard.write(&macros(&mine)).unwrap();
    foreign_layer(&b, Write::BaseKeys, &[]);
    let fn_at = usize::from(protocol::fn_index()) * 4;
    lock(&b.memory).flash.get_mut(&0x11).unwrap()[fn_at] = 0x02;
    let writes = b.flash_writes();
    // Шар змінила інша програма вже після під'єднання.
    assert_eq!(b.keyboard.write(&macros(&[])), Err(ErrorCode::NeedRead));
    assert_eq!(b.flash_writes(), writes);
    b.keyboard
        .write(&macros(&[mine[0].clone(), makro("", tap(5), 1)]))
        .unwrap();
}

#[test]
fn a_macro_is_renamed_without_the_keyboard() {
    let mut b = bench("macro-name");
    b.keyboard
        .write(&macros(&[makro("a", tap(4), 60)]))
        .unwrap();
    b.handle.set(Scenario::Low);
    b.details();
    let sent = b.journal.counts();
    b.keyboard
        .write(&macros(&[makro("b", tap(4), 60)]))
        .unwrap();
    assert_eq!(b.journal.counts(), sent);
    assert_eq!(b.details().macros.unwrap()[0].name, "b");
}

fn options(sleep: u8, lock_alt_f4: bool) -> Change {
    Change::KeyboardOptions {
        options: KeyboardOptions {
            lock_windows: Some(false),
            lock_alt_f4,
            sleep,
            response: 1,
        },
    }
}

#[test]
fn options_are_written_once_checked_and_keep_the_rest() {
    let mut b = bench("options");
    assert_eq!(b.details().options.unwrap().sleep, 0);
    // Fn як перемикач увімкнула інша програма.
    let mut raw = lock(&b.memory)
        .flash
        .get(&0x17)
        .cloned()
        .unwrap_or(vec![0; 64]);
    (raw[1], raw[5], raw[8]) = (1, 1, 1);
    raw[62..].copy_from_slice(&[0xAA, 0x55]);
    lock(&b.memory).flash.insert(0x17, raw);
    assert_eq!(b.keyboard.write(&options(2, true)), Err(ErrorCode::Stale));
    assert!(b.keyboard.write(&options(2, true)).unwrap().wrote);
    assert!(!b.keyboard.write(&options(2, true)).unwrap().wrote);
    let now = lock(&b.memory).flash[&0x17].clone();
    assert_eq!(now[..9], [0, 1, 0, 1, 0, 1, 2, 0, 1]);
    assert_eq!(b.flash_writes(), 1);
    // Через донгл пакет коротший, але кабелем читається так само.
    b.handle.set(Scenario::Low);
    b.details();
    assert!(b.keyboard.write(&options(3, false)).unwrap().wrote);
    b.handle.set(Scenario::Ready);
    assert_eq!(b.details().options.unwrap().sleep, 3);
    assert!(!b.keyboard.write(&options(3, false)).unwrap().wrote);
    lock(&b.memory).stuck = true;
    let stuck = b.keyboard.write(&options(1, false));
    assert_eq!(stuck, Err(ErrorCode::NotApplied));
}

#[test]
fn the_clock_wears_nothing_out() {
    let (mut cable, mut radio) = (bench("clock"), on_dongle("clock-dongle"));
    for b in [&mut cable, &mut radio] {
        assert!(b.keyboard.write(&Change::KeyboardClock).unwrap().wrote);
        assert_eq!(b.flash_writes(), 0);
        assert_eq!(lock(&b.memory).clock[..3], [0, 1, 0x5A]);
        assert!(b.details().unsure.is_empty());
    }
}

#[test]
fn reset_writes_only_what_differs_and_needs_the_cable() {
    let mut b = bench("reset");
    b.keyboard.write(&macros(&[makro("", tap(4), 1)])).unwrap();
    b.keyboard.write(&play(5, 0)).unwrap();
    b.keyboard.write(&options(3, true)).unwrap();
    b.keyboard.write(&painted(5)).unwrap();
    let before = b.flash_writes();
    assert!(b.keyboard.write(&Change::ResetKeyboard).unwrap().wrote);
    // Fn, макроси, параметри, ефект. Основний шар і так заводський.
    assert_eq!(b.flash_writes(), before + 4);
    let k = replug(&mut b);
    assert_eq!((k.base, k.fn_layer), (Some(vec![]), Some(vec![])));
    assert_eq!((k.macros, k.glow), (Some(vec![]), Some(Glow::Effect)));
    assert_eq!(k.options.unwrap().sleep, 0);
    assert!(!b.keyboard.write(&Change::ResetKeyboard).unwrap().wrote);
    b.handle.set(Scenario::Low);
    b.details();
    let result = b.keyboard.write(&Change::ResetKeyboard);
    assert_eq!(result, Err(ErrorCode::OnlyCable));
}

#[test]
fn a_broken_reset_stops() {
    let mut b = bench("reset-cut");
    b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap();
    b.keyboard.write(&options(3, true)).unwrap();
    lock(&b.memory).cut_after = Some(4);
    let writes = b.flash_writes();
    let result = b.keyboard.write(&Change::ResetKeyboard);
    assert_eq!(result, Err(ErrorCode::Interrupted));
    assert_eq!(b.flash_writes(), writes);
    assert_eq!(b.details().unsure, [WriteKind::KeyboardFn]);
}

#[test]
fn a_broken_clock_leaves_no_trace() {
    // `18`, команда, дані, `02`: обрив на кожному кроці.
    for left in 0..4 {
        let mut b = bench(&format!("clock-cut-{left}"));
        lock(&b.memory).cut_after = Some(left);
        assert!(b.keyboard.write(&Change::KeyboardClock).is_err());
        lock(&b.memory).cut_after = None;
        assert!(b.details().unsure.is_empty(), "{left}");
    }
    let mut b = bench("clock-vague");
    lock(&b.memory).vague_end = true;
    let result = b.keyboard.write(&Change::KeyboardClock);
    assert_eq!(result, Err(ErrorCode::Unconfirmed));
    assert!(b.details().unsure.is_empty());
    let mut b = on_dongle("clock-dongle-cut");
    lock(&b.memory).cut_after = Some(1);
    assert!(b.keyboard.write(&Change::KeyboardClock).is_err());
    lock(&b.memory).cut_after = None;
    assert!(b.details().unsure.is_empty());
}

#[test]
fn reset_looks_at_the_keyboard_first() {
    let mut b = bench("reset-stale");
    b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap();
    // Інша програма додала призначення в основний шар, а копія каже, що він заводський.
    let other = lock(&b.memory).flash[&0x27].clone();
    lock(&b.memory).flash.insert(0x11, other);
    let writes = b.flash_writes();
    let reset = |b: &mut Bench| b.keyboard.write(&Change::ResetKeyboard);
    assert_eq!(reset(&mut b), Err(ErrorCode::Stale));
    assert_eq!(b.flash_writes(), writes);
    assert!(!b.details().base.unwrap().is_empty());
    // Макросів не прочитати: не чіпаємо й решти.
    lock(&b.memory).no_macros = true;
    assert!(reset(&mut b).is_err());
    assert_eq!(b.flash_writes(), writes);
    lock(&b.memory).no_macros = false;
    let _ = reset(&mut b);
    assert!(reset(&mut b).is_ok());
    assert_eq!(b.details().base, Some(vec![]));
}

#[test]
fn reset_clears_the_fn_switch_too() {
    let mut b = bench("reset-fn");
    b.details();
    b.keyboard.write(&options(3, true)).unwrap();
    lock(&b.memory).flash.get_mut(&0x17).unwrap()[5] = 1;
    replug(&mut b);
    b.keyboard.write(&Change::ResetKeyboard).unwrap();
    let now = lock(&b.memory).flash[&0x17].clone();
    assert_eq!(now[..9], [0, 1, 0, 0, 0, 0, 0, 0, 1]);
}

fn picture(frames: usize, shade: u8) -> Change {
    Change::Screen {
        picture: hub_core::Picture {
            delays: vec![40; frames],
            pixels: Arc::new(vec![shade; frames * hub_core::screen::FRAME]),
        },
        again: false,
    }
}

#[test]
fn a_picture_is_written_once_and_never_through_the_dongle() {
    let mut b = bench("screen");
    let told = Arc::new(Mutex::new(vec![]));
    let sink = told.clone();
    b.keyboard = b
        .keyboard
        .on_progress(move |p| sink.lock().unwrap().push(p));
    assert!(b.keyboard.write(&picture(2, 7)).unwrap().wrote);
    let told = told.lock().unwrap().clone();
    assert_eq!((told[0], told[told.len() - 2]), (Some(0), Some(100)));
    assert_eq!(told.last(), Some(&None));
    let screen = lock(&b.memory).screen.clone();
    assert_eq!(
        (screen[..4].to_vec(), screen[256]),
        (vec![2, 20, 20, 0xFF], 7)
    );
    assert_eq!(b.details().screen.unwrap().frames, 2);
    // Та сама картинка вдруге не пишеться, налаштувань вона не чіпає.
    assert!(!b.keyboard.write(&picture(2, 7)).unwrap().wrote);
    assert_eq!(lock(&b.memory).screen_writes, 1);
    assert_eq!(b.flash_writes(), 0);
    assert!(b.keyboard.write(&picture(1, 7)).unwrap().wrote);
    b.handle.set(Scenario::Low);
    b.details();
    let result = b.keyboard.write(&picture(1, 8));
    assert_eq!(result, Err(ErrorCode::OnlyCable));
    let result = b.keyboard.write(&picture(141, 8));
    assert_eq!(result, Err(ErrorCode::Invalid));
    assert_eq!(lock(&b.memory).screen_writes, 2);
}

#[test]
fn a_broken_picture_blocks_nothing_else() {
    // `18`, команда, 16 шматків, `02`.
    for left in [0, 1, 2, 10, 18] {
        let mut b = bench(&format!("screen-cut-{left}"));
        b.details();
        lock(&b.memory).cut_after = Some(left);
        let result = b.keyboard.write(&picture(1, 9));
        assert_eq!(result, Err(ErrorCode::Interrupted), "{left}");
        lock(&b.memory).cut_after = None;
        assert_eq!(lock(&b.memory).screen_writes, 0);
        assert_eq!(b.details().unsure, [WriteKind::KeyboardScreen]);
        // Решту далі видно й можна змінювати, а картинку - записати ще раз.
        assert!(b.keyboard.write(&options(2, true)).unwrap().wrote);
        assert!(b.keyboard.write(&picture(1, 9)).unwrap().wrote);
        assert!(b.details().unsure.is_empty());
    }
    let mut b = bench("screen-busy");
    b.handle.set(Scenario::Refusing);
    let result = b.keyboard.write(&picture(1, 9));
    assert_eq!(result, Err(ErrorCode::Refused));
    assert!(b.details().unsure.is_empty());
    let mut b = bench("screen-mute");
    lock(&b.memory).mute = true;
    let result = b.keyboard.write(&picture(1, 9));
    assert_eq!(result, Err(ErrorCode::Interrupted));
    assert_eq!(lock(&b.memory).screen_writes, 0);
    let mut b = bench("screen-long");
    assert!(b.keyboard.write(&picture(140, 9)).unwrap().wrote);
    assert_eq!(lock(&b.memory).screen.len(), 2215 * 4096);
    let Change::Screen { picture: same, .. } = picture(140, 9) else {
        unreachable!()
    };
    let again = Change::Screen {
        picture: same,
        again: true,
    };
    assert!(b.keyboard.write(&again).unwrap().wrote);
    let mut b = bench("screen-vague");
    lock(&b.memory).vague_end = true;
    assert!(b.keyboard.write(&picture(1, 9)).unwrap().wrote);
}

#[test]
fn live_frames_never_reach_the_memory() {
    let mut b = bench("live");
    let frame = crate::live::dark();
    // Доки клавіатури не впізнано, мовчимо.
    assert_eq!(b.keyboard.live(&frame), Err(ErrorCode::OnlyCable));
    b.details();
    for _ in 0..30 {
        assert_eq!(b.keyboard.live(&frame), Ok(true));
    }
    assert_eq!(lock(&b.memory).live_frames, 30);
    assert_eq!(b.flash_writes(), 0);
    // Зайнята: два повтори, тоді кадр пропускається.
    lock(&b.memory).busy_live = 2;
    assert_eq!(b.keyboard.live(&frame), Ok(true));
    lock(&b.memory).busy_live = 3;
    assert_eq!(b.keyboard.live(&frame), Ok(false));
    // Між кадрами налаштування пишуться й читаються, як завжди.
    b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap();
    assert_eq!(b.keyboard.live(&frame), Ok(true));
    assert!(b.details().unsure.is_empty());
    assert!(b.keyboard.write(&Change::LiveTry).unwrap().wrote);
    assert_eq!(b.flash_writes(), 1);
    b.handle.set(Scenario::Low);
    b.details();
    assert_eq!(b.keyboard.live(&frame), Err(ErrorCode::OnlyCable));
    let result = b.keyboard.write(&Change::LiveTry);
    assert_eq!(result, Err(ErrorCode::OnlyCable));
}

/// Клавіатура, яка пам'ятає обірване до тиші, а після живого кадру пише дані не туди.
fn strict(name: &str) -> Bench {
    let mut b = bench_at(name, Pace::TIMED);
    b.details();
    let mut memory = lock(&b.memory);
    memory.watchdog = Some(std::time::Duration::from_millis(40));
    memory.lamp = std::time::Duration::from_millis(100);
    drop(memory);
    b
}

#[test]
fn a_write_waits_until_live_light_is_over() {
    let mut b = strict("live-then-write");
    assert_eq!(b.keyboard.live(&crate::live::dark()), Ok(true));
    assert!(b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap().wrote);
    assert!(b.details().unsure.is_empty());
}

/// Обрив на кожному кроці: `20`, вісім пакетів, `02`.
#[test]
fn a_broken_frame_is_forgotten_before_anything_else() {
    let frame = crate::live::dark();
    for left in 0..10 {
        for next in 0..4 {
            let mut b = strict(&format!("live-cut-{left}-{next}"));
            lock(&b.memory).cut_live = Some(left);
            assert_eq!(b.keyboard.live(&frame), Err(ErrorCode::Io), "{left}");
            lock(&b.memory).cut_live = None;
            // Доки клавіатура не забула, кадри лише пропускаються.
            assert_eq!(b.keyboard.live(&frame), Ok(false));
            match next {
                0 => assert!(b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap().wrote),
                1 => assert!(b.keyboard.write(&picture(1, 9)).unwrap().wrote),
                2 => assert!(b.keyboard.write(&Change::LiveTry).unwrap().wrote),
                _ => {
                    b.details();
                    assert_eq!(b.keyboard.live(&frame), Ok(true));
                }
            }
            assert!(b.details().unsure.is_empty());
        }
    }
}

#[test]
fn endless_refusals_are_a_failure() {
    let mut b = strict("live-refused");
    lock(&b.memory).busy_live = usize::MAX;
    let frame = crate::live::dark();
    let all: Vec<_> = (0..31).map(|_| b.keyboard.live(&frame)).collect();
    assert!(all[..29].iter().all(|r| *r == Ok(false)));
    assert_eq!(all[29..], [Err(ErrorCode::Refused), Ok(false)]);
}

#[test]
fn live_frames_wait_after_a_broken_write() {
    let mut b = bench("live-broken");
    b.details();
    lock(&b.memory).cut_after = Some(4);
    assert!(b.keyboard.write(&keymap(Layer::Fn, 4)).is_err());
    lock(&b.memory).cut_after = None;
    let result = b.keyboard.live(&crate::live::dark());
    assert_eq!(result, Err(ErrorCode::Unfinished));
    assert_eq!(lock(&b.memory).live_frames, 0);
}

#[test]
fn the_side_light_gives_the_stored_light_back() {
    let side = |on| Change::SideLight { on };
    let mut b = bench("side");
    // Ефекту ще немає, тож і повертати нічого.
    b.details();
    assert!(b.keyboard.write(&side(false)).unwrap().wrote);
    assert_eq!((b.flash_writes(), lock(&b.memory).side), (1, Some(0x24)));
    for change in [effect(7, false), painted(3)] {
        b.keyboard.write(&change).unwrap();
        let writes = b.flash_writes();
        let light = lock(&b.memory).flash[&0x13].clone();
        for (on, code) in [(true, 0x20), (false, 0x24)] {
            b.keyboard.write(&side(on)).unwrap();
            assert_eq!(lock(&b.memory).side, Some(code));
            assert_eq!(lock(&b.memory).flash[&0x13], light);
        }
        assert_eq!(b.flash_writes(), writes + 4);
        let k = replug(&mut b);
        assert_eq!((k.side, k.unsure.len()), (Some(false), 0));
    }
    // Донглом ефект не стирається, а записаний ним коротший ефект кабелем теж повертається.
    b.handle.set(Scenario::Low);
    b.details();
    b.keyboard.write(&effect(9, false)).unwrap();
    let light = lock(&b.memory).flash[&0x13].clone();
    b.keyboard.write(&side(true)).unwrap();
    assert_eq!(lock(&b.memory).flash[&0x13], light);
    b.handle.set(Scenario::Ready);
    b.details();
    b.keyboard.write(&side(false)).unwrap();
    assert_eq!(lock(&b.memory).flash[&0x13], light);
}

/// Обрив на кожному з десяти кроків: підсвітка, тоді збережений ефект.
#[test]
fn a_broken_side_light_says_what_to_write_again() {
    for (name, before, lost) in [
        ("effect", effect(7, false), WriteKind::KeyboardLight),
        ("paint", painted(5), WriteKind::KeyboardPaint),
    ] {
        for left in 0..10 {
            let mut b = bench(&format!("side-cut-{name}-{left}"));
            b.details();
            b.keyboard.write(&before).unwrap();
            lock(&b.memory).cut_after = Some(left);
            let result = b.keyboard.write(&Change::SideLight { on: false });
            assert_eq!(result, Err(ErrorCode::Interrupted), "{left}");
            lock(&b.memory).cut_after = None;
            let k = b.details();
            assert_eq!((k.side, k.unsure), (None, vec![lost]));
            // Далі не читаємо й не пишемо нічого, крім утраченого.
            let again = b.keyboard.write(&Change::SideLight { on: false });
            assert_eq!(again, Err(ErrorCode::Unfinished));
            assert_eq!(b.keyboard.glance(), Err(ErrorCode::Unfinished));
            b.keyboard.write(&before).unwrap();
            assert!(b.details().unsure.is_empty());
        }
    }
}

/// Ефект не повернувся або невідомо, чи повернувся: позначка лишається.
#[test]
fn a_light_that_did_not_come_back_is_not_called_stored() {
    for silent in [false, true] {
        let mut b = bench(&format!("side-lost-{silent}"));
        b.keyboard.write(&effect(7, false)).unwrap();
        let mut memory = lock(&b.memory);
        (memory.stuck, memory.vague_end) = (!silent, silent);
        memory.garbled_after_write = silent;
        drop(memory);
        let result = b.keyboard.write(&Change::SideLight { on: false });
        let expected = if silent {
            ErrorCode::Unconfirmed
        } else {
            ErrorCode::Interrupted
        };
        assert_eq!(result, Err(expected));
        let mut memory = lock(&b.memory);
        (memory.stuck, memory.vague_end, memory.garbled) = (false, false, false);
        drop(memory);
        let k = b.details();
        assert_eq!((k.side, k.unsure), (None, vec![WriteKind::KeyboardLight]));
        b.keyboard.write(&effect(7, false)).unwrap();
        assert!(b.details().unsure.is_empty());
    }
}

#[test]
fn a_refused_side_light_changes_nothing() {
    let mut b = bench("side-refused");
    b.keyboard.write(&effect(7, false)).unwrap();
    b.keyboard.write(&Change::SideLight { on: true }).unwrap();
    let writes = b.flash_writes();
    lock(&b.memory).busy = 3;
    let result = b.keyboard.write(&Change::SideLight { on: false });
    assert_eq!(result, Err(ErrorCode::Refused));
    let k = b.details();
    assert_eq!((k.side, k.unsure.len()), (Some(true), 0));
    assert_eq!(b.flash_writes(), writes);
    lock(&b.memory).vague_end = true;
    let result = b.keyboard.write(&Change::SideLight { on: false });
    assert_eq!(result, Err(ErrorCode::Unconfirmed));
    assert!(b.details().unsure.is_empty());
}

#[test]
fn a_refresh_by_the_owner_reads_the_memory_again() {
    let mut b = bench("forget");
    b.keyboard.write(&effect(7, false)).unwrap();
    b.details();
    // Ефект замінила інша програма, кабелю не від'єднували.
    let mut light = lock(&b.memory).flash[&0x13].clone();
    light[0] = 9;
    lock(&b.memory).flash.insert(0x13, light);
    assert_eq!(b.details().effect.unwrap().mode, 7);
    let writes = b.flash_writes();
    b.keyboard.forget();
    assert_eq!(b.details().effect.unwrap().mode, 9);
    assert_eq!(b.flash_writes(), writes);
}

#[test]
fn a_partly_failed_reread_keeps_what_was_known() {
    let mut b = bench("forget-partly");
    let known = b.details();
    assert!(known.macros.is_some());
    lock(&b.memory).no_macros = true;
    b.keyboard.forget();
    let now = b.details();
    assert_eq!(now.macros, known.macros);
    assert_eq!(now.options_raw, known.options_raw);
}

#[test]
fn a_reread_does_not_keep_macros_replaced_by_a_foreign_table() {
    let mut b = bench("forget-foreign");
    b.keyboard.write(&macros(&[makro("", tap(6), 1)])).unwrap();
    assert!(b.details().macros.is_some());
    let mut memory = lock(&b.memory);
    let table = memory.flash.get_mut(&(Write::Macros as u8)).unwrap();
    table.fill(0x5A);
    drop(memory);
    b.keyboard.forget();
    assert_eq!(b.details().macros, None);
}

#[test]
fn a_planned_check_does_not_stop_the_live_light() {
    let mut b = bench_at("planned-live", Pace::TIMED);
    lock(&b.memory).no_macros = true;
    assert_eq!(b.details().macros, None);
    lock(&b.memory).no_macros = false;
    assert_eq!(b.keyboard.live(&crate::live::dark()), Ok(true));
    assert_eq!(b.details().macros, None);
    std::thread::sleep(std::time::Duration::from_millis(130));
    assert!(b.details().macros.is_some());
}

#[test]
fn a_replugged_keyboard_is_read_even_right_after_live_light() {
    let mut b = strict("replug-live");
    b.keyboard.write(&effect(7, false)).unwrap();
    b.details();
    assert_eq!(b.keyboard.live(&crate::live::dark()), Ok(true));
    b.handle.set(Scenario::Absent);
    assert!(b.keyboard.read().is_err());
    let light = Write::Light as u8;
    lock(&b.memory).flash.get_mut(&light).unwrap()[0] = 9;
    b.handle.set(Scenario::Ready);
    assert_eq!(b.details().effect.unwrap().mode, 9);
}

#[test]
fn a_refresh_does_not_stop_the_live_light() {
    let mut b = strict("forget-live");
    assert_eq!(b.keyboard.live(&crate::live::dark()), Ok(true));
    let light = Write::Light as u8;
    b.keyboard.write(&effect(7, false)).unwrap();
    b.details();
    lock(&b.memory).flash.get_mut(&light).unwrap()[0] = 9;
    assert_eq!(b.keyboard.live(&crate::live::dark()), Ok(true));
    b.keyboard.forget();
    assert_eq!(b.details().effect.unwrap().mode, 7);
    std::thread::sleep(std::time::Duration::from_millis(130));
    b.keyboard.forget();
    assert_eq!(b.details().effect.unwrap().mode, 9);
}

#[test]
fn a_glance_only_reads_and_never_asks_between_live_frames() {
    let mut b = bench("glance");
    assert_eq!(b.keyboard.glance(), Err(ErrorCode::OnlyCable));
    b.keyboard.write(&effect(1, false)).unwrap();
    b.details();
    let (writes, noted) = (b.flash_writes(), b.journal.counts());
    for _ in 0..20 {
        let colors = b.keyboard.glance().unwrap();
        assert!(colors.len() == 80 && colors.iter().all(|c| c.color == [9, 8, 7]));
    }
    assert_eq!((b.flash_writes(), b.journal.counts()), (writes, noted));
    // Після читання запис і живі кадри йдуть, як завжди.
    let frame = crate::live::dark();
    assert_eq!(b.keyboard.live(&frame), Ok(true));
    lock(&b.memory).forgetful = true;
    assert_eq!(b.keyboard.glance(), Ok(frame));
    lock(&b.memory).forgetful = false;
    assert!(b.keyboard.write(&keymap(Layer::Fn, 4)).unwrap().wrote);
    b.handle.set(Scenario::Low);
    b.details();
    assert_eq!(b.keyboard.glance(), Err(ErrorCode::OnlyCable));
}

#[test]
fn lamps_are_only_read() {
    let b = bench("lamps");
    let block = b.keyboard.lamps().unwrap();
    assert!(crate::protocol::colors(&block).is_some());
    let sent: Vec<_> = b.journal.entries();
    let asked = sent.iter().filter(|e| e.access != Access::Reply);
    let asked: Vec<_> = asked.map(|e| e.hex()[..5].to_lowercase()).collect();
    assert_eq!(asked, ["04 f5", "04 02"]);
    assert_eq!((b.journal.counts().1, b.flash_writes()), (0, 0));
    assert_eq!(fake(&[CABLE], true, true).lamps(), Err(ErrorCode::Conflict));
}
