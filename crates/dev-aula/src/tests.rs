//! Поведінка всього крейта на імітації: порядок команд, збої, зношення пам'яті.

use crate::copy::Copy;
use crate::device::{Answered, Cable, Keyboard, Pace, Port, Usb};
use crate::protocol::{BLOCK, Frame, Stored, stored_firmware};
use crate::sim::{Memory, SimPort, lock};
use crate::{CABLE, DONGLES};
use hub_core::bluetooth::Nearby;
use hub_core::change::FN_KEY;
use hub_core::journal::{Access, Journal};
use hub_core::sim::{Scenario, SimHandle};
use hub_core::worker::Device;
use hub_core::{
    Change, Connection, Details, ErrorCode, Glow, KeyAction, KeyBind, KeyColor, KeyboardDetails,
    Layer, Lighting, Paint, Reading, WriteKind,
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
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-keyboard")
        .join(name);
    let _ = std::fs::remove_dir_all(&folder);
    let handle = SimHandle::new(Scenario::Ready);
    let port = SimPort::new(handle.clone());
    let (memory, journal) = (port.memory(), Journal::default());
    let copy = Copy::new(Some(&folder));
    let keyboard = Keyboard::new(Box::new(port), journal.clone(), false, copy, Pace::NONE);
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
    assert!(k.confirmed && k.effect.is_none() && k.base.is_none());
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
    let copy = Copy::new(Some(&b.folder)).now;
    assert_eq!(copy.glow, Some(Glow::Effect));
    assert_eq!(copy.fn_layer.as_ref().map(Vec::len), Some(1));
    // Власні кольори не губляться, коли вибрано ефект.
    assert_eq!(copy.paint.unwrap().colors.len(), 1);
    assert!(copy.unsure.is_empty() && copy.base.is_none());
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
    let copy = Copy::new(Some(&b.folder));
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
    let mut k = Keyboard::new(Box::new(port), journal, true, Copy::new(None), Pace::NONE);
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
    fn list(&self) -> Result<Vec<Usb>, ErrorCode> {
        Ok(self.all.clone())
    }
    fn is_taken(&self) -> bool {
        self.taken
    }
    fn cable(&self) -> Result<Box<dyn Cable>, ErrorCode> {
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
        Copy::new(Some(&folder)),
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
    assert_eq!(b.journal.counts(), (sent.0 + 1, sent.1));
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
    ];
    assert_eq!(bytes, known);
    let other = [0x40, 0x30, 0, 0, 0x45, 0x0C, 0x0B, 0x80, 0x10, 0x01];
    assert_eq!(stored_firmware(&other), None);
}
