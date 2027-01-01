use crate::protocol::{self, ENCO_AIR2_PRO, Query, Write};
use buds_core::msg::{self, Bitmap, Inbound};
use buds_core::wire::{Message, Reassembler};
use hub_core::journal::{Access, Journal};
use hub_core::worker::{Device, Written};
use hub_core::{BudsDetails, Change, Connection, Details, DeviceId, ErrorCode, NoiseMode, Reading};
use std::time::{Duration, Instant};

/// Відкритий канал. Закривається, коли значення зникає.
pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode>;
    /// Порожньо, якщо за короткий час нічого не прийшло.
    fn receive(&mut self) -> Result<Vec<u8>, ErrorCode>;
}

pub trait Port: Send {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode>;
    /// Далі дії Windows, а не команди навушникам. Вмикає Bluetooth, під'єднує й переводить звук.
    fn connect(&self) -> Result<(), ErrorCode>;
    fn disconnect(&self) -> Result<(), ErrorCode>;
    /// Чи йде звук Windows на навушники. `None`, якщо дізнатися не вдалося.
    fn has_sound(&self) -> Option<bool>;
    fn take_sound(&self) -> Result<(), ErrorCode>;
    /// Звук від'єднано, але зв'язок Windows ще тримає.
    fn lingers(&self) -> bool {
        false
    }
}

const REPLY_TIME: Duration = Duration::from_secs(2);
/// Одразу після запису навушники ще можуть віддавати старе значення (docs/PROTOCOLS.md).
const CONFIRM_TIME: Duration = Duration::from_secs(3);
const CONFIRM_PAUSE: Duration = Duration::from_millis(200);
/// Скільки після "Відключити" не відкривати канал: він повернув би зв'язок, який Windows закриває.
const LEAVING: Duration = Duration::from_secs(60);

pub struct Buds {
    port: Box<dyn Port>,
    journal: Journal,
    /// Пауза після з'єднання: одразу після нього перші кадри можуть загубитися.
    settle: Duration,
    reply_time: Duration,
    confirm_time: Duration,
    /// Останнє прочитане: запис змінює в ньому лише перечитане поле.
    last: Option<BudsDetails>,
    /// Коли навушники від'єднали звідси, доки зв'язок справді не закрився.
    left: Option<Instant>,
}

impl Buds {
    pub fn new(port: Box<dyn Port>, journal: Journal, settle: Duration) -> Self {
        Self {
            port,
            journal,
            settle,
            reply_time: REPLY_TIME,
            confirm_time: CONFIRM_TIME,
            last: None,
            left: None,
        }
    }

    fn talk(&self) -> Result<Talk<'_>, ErrorCode> {
        let link = self.port.open()?;
        std::thread::sleep(self.settle);
        let mut talk = Talk {
            link,
            journal: &self.journal,
            frames: Reassembler::default(),
            seq: 0,
            reply_time: self.reply_time,
            commands: Bitmap::default(),
            wrote: false,
        };
        if let Some(Inbound::Bitmap(commands)) = talk.ask_optional(Query::Handshake)? {
            talk.commands = commands;
        }
        Ok(talk)
    }
}

/// Одна розмова: канал відкрито, запити йдуть по черзі.
struct Talk<'a> {
    link: Box<dyn Transport>,
    journal: &'a Journal,
    frames: Reassembler,
    seq: u8,
    reply_time: Duration,
    /// Команди, про які навушники сказали, що їх знають. До знайомства дозволено всі.
    commands: Bitmap,
    wrote: bool,
}

impl Talk<'_> {
    /// `Timeout`, якщо на цей запит навушники не відповіли: деякі моделі частину запитів мовчки минають.
    fn ask(&mut self, query: Query) -> Result<Inbound, ErrorCode> {
        self.seq = self.seq.wrapping_add(1);
        let message = query.message(self.seq);
        // Другий захист після самого `Query`: читання не може виявитися записом.
        if !protocol::is_read(&message) {
            return Err(ErrorCode::NotSupported);
        }
        self.exchange(Access::Read, &message)
    }

    /// Один запис, без повторів. Повертає стан із відповіді; `None`, якщо відповіді не було.
    fn tell(&mut self, write: &Write) -> Result<Option<u8>, ErrorCode> {
        self.seq = self.seq.wrapping_add(1);
        let message = write.message(self.seq)?;
        // Другий захист після самого `Write`: лише дозволений перелік і те, що навушники знають.
        if !protocol::is_known_write(&message) || !self.commands.allows(message.cmd) {
            return Err(ErrorCode::NotSupported);
        }
        self.wrote = true;
        match self.exchange(Access::Write, &message) {
            Ok(Inbound::Ack { status, .. }) => Ok(Some(status)),
            // Що саме збереглося, покаже перечитування.
            Ok(_) | Err(ErrorCode::Timeout | ErrorCode::BadReply) => Ok(None),
            Err(other) => Err(other),
        }
    }

    fn exchange(&mut self, access: Access, message: &Message) -> Result<Inbound, ErrorCode> {
        let bytes = protocol::encode(message);
        self.journal.add(DeviceId::ENCO, access, &bytes);
        self.link.send(&bytes)?;
        let start = Instant::now();
        while start.elapsed() < self.reply_time {
            let bytes = self.link.receive()?;
            if bytes.is_empty() {
                continue;
            }
            self.journal.add(DeviceId::ENCO, Access::Reply, &bytes);
            let mut answer = None;
            for reply in self.frames.push(&bytes) {
                // Решта - події, які навушники шлють самі. Відповідати на них означало б писати.
                if reply.cmd == message.cmd | 0x8000 {
                    answer = Some(msg::decode(&reply).ok_or(ErrorCode::BadReply));
                }
            }
            if let Some(answer) = answer {
                return answer;
            }
        }
        Err(ErrorCode::Timeout)
    }

    /// Те саме, але мовчання чи незрозуміла відповідь не зупиняють читання решти.
    fn ask_optional(&mut self, query: Query) -> Result<Option<Inbound>, ErrorCode> {
        match self.ask(query) {
            Ok(reply) => Ok(Some(reply)),
            Err(ErrorCode::Timeout | ErrorCode::BadReply) => Ok(None),
            Err(other) => Err(other),
        }
    }

    /// Те саме, але без запитів, про які навушники сказали, що їх не знають.
    fn ask_known(&mut self, query: Query) -> Result<Option<Inbound>, ErrorCode> {
        if self.commands.allows(query.message(0).cmd) {
            self.ask_optional(query)
        } else {
            Ok(None)
        }
    }

    fn product(&mut self) -> Result<Option<String>, ErrorCode> {
        Ok(match self.ask_optional(Query::ProductId)? {
            Some(Inbound::ProductId(id)) => Some(buds_core::cmd::product_text(id)),
            _ => None,
        })
    }

    /// Прочитати, записати, якщо інше, і питати, доки навушники не підтвердять.
    fn put<T: PartialEq>(
        &mut self,
        (query, write): (Query, Write),
        get: impl Fn(&Inbound) -> Option<T>,
        wanted: T,
        limit: Duration,
    ) -> Result<Option<T>, ErrorCode> {
        let now = get(&self.ask(query)?).ok_or(ErrorCode::BadReply)?;
        if now == wanted {
            return Ok(Some(wanted));
        }
        let status = self.tell(&write)?;
        match (&write, status) {
            (Write::Noise(_), Some(0x0E)) => return Err(ErrorCode::NotWorn),
            (Write::WearDetection(_) | Write::GameMode(_), Some(1)) => {
                return Err(ErrorCode::NotSupported);
            }
            (_, None | Some(0)) => {}
            _ => return Err(ErrorCode::Refused),
        }
        self.confirm(query, get, wanted, limit)
    }

    fn confirm<T: PartialEq>(
        &mut self,
        query: Query,
        get: impl Fn(&Inbound) -> Option<T>,
        wanted: T,
        limit: Duration,
    ) -> Result<Option<T>, ErrorCode> {
        let start = Instant::now();
        loop {
            if self.ask_optional(query)?.and_then(|r| get(&r)).as_ref() == Some(&wanted) {
                return Ok(Some(wanted));
            }
            if start.elapsed() >= limit {
                return Err(ErrorCode::NotApplied);
            }
            std::thread::sleep(CONFIRM_PAUSE.min(limit / 10));
        }
    }
}

impl Buds {
    /// Для власника навушники вже від'єднані, хоч Windows ще й показує зв'язок.
    fn is_leaving(&mut self) -> bool {
        let leaving = self.left.is_some_and(|at| at.elapsed() < LEAVING) && self.port.lingers();
        if !leaving {
            self.left = None;
        }
        leaving
    }

    /// Вимикає гучний звук. Умов якнайменше: ні моделі, ні попереднього читання. Повтори рахує той,
    /// хто просить.
    fn silence(&self) -> Result<(), ErrorCode> {
        match self.talk()?.tell(&Write::Find(false))? {
            Some(0) => Ok(()),
            Some(_) => Err(ErrorCode::Refused),
            None => Err(ErrorCode::Timeout),
        }
    }

    /// `true`, якщо команда запису пішла.
    fn apply(&self, change: &Change, b: &mut BudsDetails) -> Result<bool, ErrorCode> {
        let mut talk = self.talk().map_err(|error| before(change, error))?;
        // Байти команд залежать від моделі, а навушники могли змінитися з минулого читання.
        match talk.product()?.as_deref() {
            Some(ENCO_AIR2_PRO) => {}
            Some(_) => return Err(ErrorCode::NotSupported),
            None => return Err(before(change, ErrorCode::Timeout)),
        }
        let limit = self.confirm_time;
        match change {
            Change::Noise { mode } => {
                let get = |r: &Inbound| protocol::noise(ENCO_AIR2_PRO, r);
                b.noise = talk.put((Query::Noise, Write::Noise(*mode)), get, *mode, limit)?;
            }
            Change::HoldCycle { modes } => {
                let mut modes = modes.clone();
                modes.sort_by_key(|m| *m as u8);
                modes.dedup();
                // Чи мають її ці навушники, не підтверджено: можна лише залишити, якщо вона вже є.
                let voice = NoiseMode::TransparencyVoice;
                let has = b.hold_cycle.as_ref().is_some_and(|c| c.contains(&voice));
                if modes.contains(&voice) && !has {
                    return Err(ErrorCode::NotSupported);
                }
                let pair = (Query::HoldCycle, Write::HoldCycle(modes.clone()));
                b.hold_cycle = talk.put(pair, protocol::hold_cycle, modes, limit)?;
            }
            Change::Equalizer { preset } => {
                let pair = (Query::Equalizer, Write::Equalizer(*preset));
                b.equalizer = talk.put(pair, protocol::equalizer, *preset, limit)?;
            }
            Change::WearDetection { on } => {
                let pair = (Query::Features, Write::WearDetection(*on));
                b.wear_detection = talk.put(pair, protocol::wear_detection, *on, limit)?;
            }
            Change::GameMode { on } => {
                let pair = (Query::Features, Write::GameMode(*on));
                b.game_mode = talk.put(pair, protocol::game_mode, *on, limit)?;
            }
            Change::Gesture { side, tap, action } => {
                let of = |r: &Inbound| {
                    let mut all = protocol::gestures(r).into_iter();
                    all.find(|g| (g.side, g.tap) == (*side, *tap))
                };
                let now = of(&talk.ask(Query::Gestures)?).ok_or(ErrorCode::NotSupported)?;
                let wanted = protocol::action_code(*action).ok_or(ErrorCode::Invalid)?;
                for [button, _] in now.rows.iter().filter(|r| r[1] != wanted) {
                    // Частина моделей каже "ні", а сама зберігає: дивимося в таблицю.
                    talk.tell(&Write::Gesture {
                        side: *side,
                        tap: *tap,
                        button: *button,
                        action: *action,
                    })?;
                }
                let get = |r: &Inbound| of(r).map(|g| g.action);
                talk.confirm(Query::Gestures, get, *action, limit)?;
                b.gestures = protocol::gestures(&talk.ask(Query::Gestures)?);
            }
            Change::Find { on: true } => {
                b.worn = talk
                    .ask_optional(Query::Wearing)?
                    .and_then(|r| protocol::worn(&r));
                match b.worn {
                    Some(false) => {}
                    Some(true) => return Err(ErrorCode::InEar),
                    None => return Err(ErrorCode::WearUnknown),
                }
                // Команда пішла, тож будь-який збій після неї означає: звук, можливо, лунає.
                match talk.tell(&Write::Find(true)) {
                    Ok(Some(0)) => {}
                    Ok(Some(_)) => return Err(ErrorCode::Refused),
                    Err(ErrorCode::NotSupported) => return Err(ErrorCode::NotSupported),
                    Ok(None) | Err(_) => return Err(ErrorCode::Timeout),
                }
            }
            _ => return Err(ErrorCode::NotSupported),
        }
        Ok(talk.wrote)
    }

    /// Усе, що вміє ця модель. Для інших Enco таблиці інші, тому їхніх налаштувань не показуємо.
    fn details(&self, talk: &mut Talk) -> Result<BudsDetails, ErrorCode> {
        let mut ask = |query| talk.ask_known(query);
        let noise = |r| protocol::noise(ENCO_AIR2_PRO, &r);
        let gestures = |r| protocol::gestures(&r);
        let features = ask(Query::Features)?;
        Ok(BudsDetails {
            noise: ask(Query::Noise)?.and_then(noise),
            hold_cycle: ask(Query::HoldCycle)?.and_then(|r| protocol::hold_cycle(&r)),
            equalizer: ask(Query::Equalizer)?.and_then(|r| protocol::equalizer(&r)),
            gestures: ask(Query::Gestures)?.map(gestures).unwrap_or_default(),
            wear_detection: features.as_ref().and_then(protocol::wear_detection),
            game_mode: features.as_ref().and_then(protocol::game_mode),
            worn: ask(Query::Wearing)?.and_then(|r| protocol::worn(&r)),
            sound: None,
        })
    }
}

/// `Timeout` у відповідь на прохання ввімкнути звук означає, що команда вже пішла й звук, можливо,
/// лунає. Мовчання до неї - інша помилка.
fn before(change: &Change, error: ErrorCode) -> ErrorCode {
    match (change, error) {
        (Change::Find { on: true }, ErrorCode::Timeout) => ErrorCode::WearUnknown,
        _ => error,
    }
}

impl Device for Buds {
    fn id(&self) -> DeviceId {
        DeviceId::ENCO
    }

    /// Звук можуть повернути й з Windows, а події про це немає.
    fn unsettled(&self) -> bool {
        self.left.is_some()
    }

    /// Канал тримаємо лише на час читання, щоб він не заважав HeyMelody на телефоні.
    fn read(&mut self) -> Result<Reading, ErrorCode> {
        // Старі дані не для запису.
        self.last = None;
        if self.is_leaving() {
            return Err(ErrorCode::NotFound);
        }
        let mut talk = self.talk()?;
        let Inbound::Battery(found) = talk.ask(Query::Battery)? else {
            return Err(ErrorCode::BadReply);
        };
        let product = talk.product()?;
        let firmware = match talk.ask_optional(Query::Firmware)? {
            Some(Inbound::Firmware(parts)) => buds_core::cmd::firmware_text(&parts),
            _ => None,
        };
        let mut details = if product.as_deref() == Some(ENCO_AIR2_PRO) {
            self.details(&mut talk)?
        } else {
            BudsDetails::default()
        };
        // Канал уже не потрібен: далі питаємо лише Windows.
        drop(talk);
        details.sound = self.port.has_sound();
        self.last = Some(details.clone());
        let model = product
            .as_deref()
            .and_then(protocol::model_name)
            .unwrap_or("OPPO Enco");
        Ok(Reading {
            connection: Connection::Bluetooth,
            model: model.into(),
            id: product.unwrap_or_default(),
            firmware,
            battery: protocol::cells(&found),
            details: Details::Buds(details),
        })
    }

    fn write(&mut self, change: &Change) -> Result<Written, ErrorCode> {
        // Після цих дій навушники треба прочитати наново.
        let again = |wrote| Written {
            details: None,
            wrote,
        };
        match change {
            Change::Connect => {
                self.port.connect()?;
                self.left = None;
                return Ok(again(false));
            }
            Change::Disconnect => {
                self.port.disconnect()?;
                self.left = Some(Instant::now());
                return Ok(again(false));
            }
            Change::TakeSound => return self.port.take_sound().map(|()| again(false)),
            Change::Find { on: false } => return self.silence().map(|()| again(true)),
            _ => {}
        }
        if self.is_leaving() {
            return Err(before(change, ErrorCode::NotFound));
        }
        if self.last.is_none() {
            self.read().map_err(|error| before(change, error))?;
        }
        let mut details = self.last.take().ok_or(ErrorCode::BadReply)?;
        let wrote = self.apply(change, &mut details)?;
        self.last = Some(details.clone());
        Ok(Written {
            details: Some(Details::Buds(details)),
            wrote,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::sim::{Scenario, SimHandle};
    use hub_core::{Equalizer, Gesture, Part, Side, Tap, TapAction};
    use std::collections::VecDeque;

    fn read(scenario: Scenario) -> (Result<Reading, ErrorCode>, Journal) {
        let journal = Journal::default();
        let mut buds = crate::buds(journal.clone(), Some(SimHandle::new(scenario)));
        buds.reply_time = Duration::from_millis(30);
        (buds.read(), journal)
    }

    #[test]
    fn reads_everything_and_writes_nothing() {
        let (reading, journal) = read(Scenario::Ready);
        let r = reading.unwrap();
        assert_eq!(
            (r.model.as_str(), r.id.as_str()),
            ("OPPO Enco Air2 Pro", "063810")
        );
        assert_eq!(r.firmware.as_deref(), Some("119.119.104"));
        let levels: Vec<_> = r.battery.iter().map(|c| (c.part, c.percent)).collect();
        assert_eq!(
            levels,
            [(Part::Left, 80), (Part::Right, 75), (Part::Case, 60)]
        );
        let Details::Buds(b) = r.details else {
            panic!()
        };
        assert_eq!(
            (b.noise, b.equalizer),
            (Some(NoiseMode::Cancelling), Some(Equalizer::NatureBalance))
        );
        assert_eq!(
            (b.gestures.len(), b.hold_cycle.map(|h| h.len())),
            (8, Some(2))
        );
        assert_eq!(
            (b.wear_detection, b.game_mode, b.worn, b.sound),
            (Some(true), Some(false), Some(true), Some(true))
        );
        assert_eq!(journal.counts(), (10, 0));
    }

    #[test]
    fn scenarios() {
        assert_eq!(read(Scenario::Low).0.unwrap().battery[0].percent, 9);
        assert_eq!(read(Scenario::Absent).0, Err(ErrorCode::NotFound));
        assert_eq!(read(Scenario::Busy).0, Err(ErrorCode::ChannelBusy));
        assert_eq!(read(Scenario::Asleep).0, Err(ErrorCode::Timeout));
    }

    /// Відповідає лише на запит заряду, та ще й шматками й після чужої події.
    #[derive(Default)]
    struct Terse(VecDeque<Vec<u8>>);
    impl Transport for Terse {
        fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
            if bytes[4..6] == [0x06, 0x01] {
                let reply = [0xAA, 11, 0, 0, 0x06, 0x81, 0xF0, 4, 0, 0, 1, 1, 0x80 | 50];
                let push = [0xAA, 10, 0, 0, 0x04, 0x02, 9, 3, 0, 1, 1, 1];
                self.0.push_back([&push[..], &reply[..5]].concat());
                self.0.push_back(reply[5..].to_vec());
            }
            Ok(())
        }
        fn receive(&mut self) -> Result<Vec<u8>, ErrorCode> {
            Ok(self.0.pop_front().unwrap_or_default())
        }
    }
    impl Port for Terse {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(Terse::default()))
        }
        fn connect(&self) -> Result<(), ErrorCode> {
            Err(ErrorCode::NotFound)
        }
        fn disconnect(&self) -> Result<(), ErrorCode> {
            Err(ErrorCode::NotFound)
        }
        fn has_sound(&self) -> Option<bool> {
            None
        }
        fn take_sound(&self) -> Result<(), ErrorCode> {
            Err(ErrorCode::NotFound)
        }
    }

    #[test]
    fn battery_alone_is_enough() {
        let mut buds = Buds::new(
            Box::new(Terse::default()),
            Journal::default(),
            Duration::ZERO,
        );
        buds.reply_time = Duration::from_millis(20);
        let r = buds.read().unwrap();
        assert_eq!(
            (r.model.as_str(), r.id.as_str(), r.firmware),
            ("OPPO Enco", "", None)
        );
        assert_eq!(
            (r.battery[0].percent, r.battery[0].charging),
            (50, Some(true))
        );
        assert_eq!(r.details, Details::Buds(BudsDetails::default()));
    }

    /// Обрізані й зіпсовані кадри не мають зупиняти програму.
    #[test]
    fn damaged_replies_are_errors_not_panics() {
        let good = |q: Query, payload: &[u8]| {
            protocol::encode(&buds_core::wire::Message {
                cmd: q.reply_cmd(),
                seq: 1,
                payload: payload.to_vec(),
            })
        };
        let payloads: [&[u8]; 6] = [&[], &[0], &[1], &[0, 9, 1], &[0, 255, 1, 2, 3], &[0xFF; 40]];
        for query in Query::ALL {
            for payload in payloads {
                let frame = good(query, payload);
                for end in 0..=frame.len() {
                    for m in Reassembler::default().push(&frame[..end]) {
                        if let Some(r) = msg::decode(&m) {
                            let _ = protocol::noise(ENCO_AIR2_PRO, &r);
                            let _ = (protocol::gestures(&r), protocol::hold_cycle(&r));
                            let _ = (protocol::worn(&r), protocol::game_mode(&r));
                        }
                    }
                }
            }
        }
    }

    fn sim(scenario: Scenario) -> (Buds, Journal, SimHandle) {
        let (journal, handle) = (Journal::default(), SimHandle::new(Scenario::Ready));
        let mut buds = crate::buds(journal.clone(), Some(handle.clone()));
        buds.reply_time = Duration::from_millis(30);
        buds.confirm_time = Duration::from_millis(200);
        buds.read().unwrap();
        handle.set(scenario);
        (buds, journal, handle)
    }

    fn write(buds: &mut Buds, change: &Change) -> Result<BudsDetails, ErrorCode> {
        match buds.write(change)?.details {
            Some(Details::Buds(b)) => Ok(b),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn every_change_is_written_once_confirmed_and_kept() {
        let changes = [
            Change::Noise {
                mode: NoiseMode::Transparency,
            },
            Change::HoldCycle {
                modes: vec![NoiseMode::Transparency, NoiseMode::Off],
            },
            Change::Equalizer {
                preset: Equalizer::ClearVocals,
            },
            Change::Gesture {
                side: Side::Right,
                tap: Tap::Double,
                action: TapAction::PlayPause,
            },
            Change::WearDetection { on: false },
            Change::GameMode { on: true },
        ];
        let (mut buds, journal, _) = sim(Scenario::Ready);
        let mut last = None;
        for change in &changes {
            last = Some(write(&mut buds, change).unwrap());
        }
        let b = last.unwrap();
        assert_eq!(b.noise, Some(NoiseMode::Transparency));
        assert_eq!(
            b.hold_cycle,
            Some(vec![NoiseMode::Off, NoiseMode::Transparency])
        );
        assert_eq!(b.equalizer, Some(Equalizer::ClearVocals));
        let changed = |g: &&Gesture| (g.side, g.tap) == (Side::Right, Tap::Double);
        assert_eq!(
            b.gestures.iter().find(changed).unwrap().action,
            TapAction::PlayPause
        );
        assert_eq!((b.wear_detection, b.game_mode), (Some(false), Some(true)));
        assert_eq!(journal.counts().1, changes.len());
        let Details::Buds(again) = buds.read().unwrap().details else {
            panic!()
        };
        assert_eq!(again, b);
        for change in &changes {
            write(&mut buds, change).unwrap();
        }
        assert_eq!(journal.counts().1, changes.len());
    }

    #[test]
    fn a_failed_write_is_not_repeated() {
        let noise = Change::Noise {
            mode: NoiseMode::Off,
        };
        for (scenario, change, error, writes) in [
            (Scenario::Refusing, noise.clone(), ErrorCode::NotWorn, 1),
            (
                Scenario::Refusing,
                Change::GameMode { on: true },
                ErrorCode::Refused,
                1,
            ),
            (Scenario::Absent, noise.clone(), ErrorCode::NotFound, 0),
            (Scenario::Busy, noise, ErrorCode::ChannelBusy, 0),
        ] {
            let (mut buds, journal, _) = sim(scenario);
            assert_eq!(write(&mut buds, &change), Err(error));
            assert_eq!(journal.counts().1, writes);
        }
    }

    #[test]
    fn the_loud_sound_starts_only_out_of_the_ears() {
        let find = |on| Change::Find { on };
        let (mut buds, journal, handle) = sim(Scenario::Ready);
        assert_eq!(write(&mut buds, &find(true)), Err(ErrorCode::InEar));
        assert_eq!(journal.counts().1, 0);
        handle.set(Scenario::Refusing);
        assert_eq!(write(&mut buds, &find(true)).unwrap().worn, Some(false));
        // Вимкнути можна й тоді, коли навушник уже вдягли.
        handle.set(Scenario::Ready);
        assert!(buds.write(&find(false)).unwrap().wrote);
    }

    #[test]
    fn windows_actions_send_no_commands() {
        let (mut buds, journal, handle) = sim(Scenario::Ready);
        let before = journal.counts();
        let done = Ok(Written {
            details: None,
            wrote: false,
        });
        assert_eq!(buds.write(&Change::Disconnect), done);
        assert_eq!(handle.get(), Scenario::Absent);
        assert_eq!(buds.read(), Err(ErrorCode::NotFound));
        assert_eq!(buds.write(&Change::Connect), done);
        assert_eq!(journal.counts(), before);
        assert!(buds.read().is_ok());
        assert_eq!(buds.write(&Change::TakeSound), done);
    }

    /// Windows закриває зв'язок не одразу. До того навушники вже від'єднані, і канал не чіпаємо.
    #[test]
    fn disconnected_buds_stay_away_while_windows_keeps_the_link() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        struct Slow(Arc<AtomicBool>, crate::sim::SimPort);
        impl Port for Slow {
            fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
                self.1.open()
            }
            fn connect(&self) -> Result<(), ErrorCode> {
                self.0.store(false, SeqCst);
                Ok(())
            }
            fn disconnect(&self) -> Result<(), ErrorCode> {
                self.0.store(true, SeqCst);
                Ok(())
            }
            fn has_sound(&self) -> Option<bool> {
                None
            }
            fn take_sound(&self) -> Result<(), ErrorCode> {
                Ok(())
            }
            fn lingers(&self) -> bool {
                self.0.load(SeqCst)
            }
        }
        let lingers = Arc::new(AtomicBool::new(false));
        let port = Slow(
            lingers.clone(),
            crate::sim::SimPort::new(SimHandle::new(Scenario::Ready)),
        );
        let journal = Journal::default();
        let mut buds = Buds::new(Box::new(port), journal.clone(), Duration::ZERO);
        buds.reply_time = Duration::from_millis(30);
        assert!(buds.read().is_ok());
        buds.write(&Change::Disconnect).unwrap();
        let before = journal.counts();
        let noise = Change::Noise {
            mode: NoiseMode::Off,
        };
        assert_eq!(buds.read(), Err(ErrorCode::NotFound));
        assert_eq!(buds.write(&noise), Err(ErrorCode::NotFound));
        assert!(buds.unsettled());
        assert_eq!(journal.counts(), before);
        // Гучний звук вимикаємо навіть тоді.
        assert!(buds.write(&Change::Find { on: false }).unwrap().wrote);
        // Зв'язок закрився й з'явився знову: це вже нове під'єднання.
        lingers.store(false, SeqCst);
        assert!(buds.read().is_ok());
        assert!(!buds.unsettled());
        lingers.store(true, SeqCst);
        assert!(buds.read().is_ok());
        buds.write(&Change::Disconnect).unwrap();
        assert_eq!(buds.read(), Err(ErrorCode::NotFound));
        buds.write(&Change::Connect).unwrap();
        assert!(buds.read().is_ok());
    }

    /// Виконує запис, але не відповідає на нього перші `lost` разів.
    #[derive(Clone)]
    struct Lossy {
        inner: std::sync::Arc<dyn Fn() -> Box<dyn Transport> + Send + Sync>,
        lost: std::sync::Arc<std::sync::atomic::AtomicU32>,
    }
    struct LossyLink(Box<dyn Transport>, Lossy, bool);
    impl Transport for LossyLink {
        fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
            use std::sync::atomic::Ordering::SeqCst;
            let find = bytes[4..6] == [0x00, 0x04];
            self.2 = find
                && self
                    .1
                    .lost
                    .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
                    .is_ok();
            self.0.send(bytes)
        }
        fn receive(&mut self) -> Result<Vec<u8>, ErrorCode> {
            let reply = self.0.receive()?;
            Ok(if self.2 { vec![] } else { reply })
        }
    }
    impl Port for Lossy {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(LossyLink((self.inner)(), self.clone(), false)))
        }
        fn connect(&self) -> Result<(), ErrorCode> {
            Ok(())
        }
        fn disconnect(&self) -> Result<(), ErrorCode> {
            Ok(())
        }
        fn has_sound(&self) -> Option<bool> {
            None
        }
        fn take_sound(&self) -> Result<(), ErrorCode> {
            Ok(())
        }
    }

    /// Загублена відповідь - це помилка, а не "вимкнено". Вимкнення не потребує читання.
    #[test]
    fn a_lost_reply_about_the_sound_is_an_error() {
        let sim = std::sync::Arc::new(crate::sim::SimPort::new(SimHandle::new(Scenario::Refusing)));
        let lost = std::sync::Arc::new(1.into());
        let port = Lossy {
            inner: std::sync::Arc::new(move || sim.open().unwrap()),
            lost: std::sync::Arc::clone(&lost),
        };
        let journal = Journal::default();
        let mut buds = Buds::new(Box::new(port), journal.clone(), Duration::ZERO);
        buds.reply_time = Duration::from_millis(30);
        let find = |on| Change::Find { on };
        // Навушники могли задзвеніти, але не сказали цього: помилка, а не "вимкнено".
        assert_eq!(buds.write(&find(true)), Err(ErrorCode::Timeout));
        assert_eq!(journal.counts().1, 1);
        lost.store(1, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(buds.write(&find(false)), Err(ErrorCode::Timeout));
        assert!(buds.write(&find(false)).unwrap().wrote);
        assert_eq!(journal.counts().1, 3);
    }

    /// Навушники мовчать ще до команди: звук точно не вмикався.
    #[test]
    fn silence_before_the_command_is_not_a_ringing_earbud() {
        let journal = Journal::default();
        let handle = SimHandle::new(Scenario::Asleep);
        let mut buds = crate::buds(journal.clone(), Some(handle));
        buds.reply_time = Duration::from_millis(30);
        let on = Change::Find { on: true };
        assert_eq!(buds.write(&on), Err(ErrorCode::WearUnknown));
        // Те саме, коли навушники вже прочитано.
        buds.last = Some(BudsDetails::default());
        assert_eq!(buds.write(&on), Err(ErrorCode::WearUnknown));
        assert_eq!(journal.counts().1, 0);
    }

    #[test]
    fn every_row_of_a_gesture_gets_its_own_command() {
        let (mut buds, journal, _) = sim(Scenario::Ready);
        let set = |action| Change::Gesture {
            side: Side::Left,
            tap: Tap::Triple,
            action,
        };
        let rows = |b: &BudsDetails| {
            let mut all = b.gestures.iter();
            let g = all.find(|g| (g.side, g.tap) == (Side::Left, Tap::Triple));
            g.unwrap().rows.clone()
        };
        let before = journal.counts().1;
        let b = write(&mut buds, &set(TapAction::Assistant)).unwrap();
        assert_eq!(rows(&b), [[1, 3], [3, 3]]);
        assert_eq!(journal.counts().1 - before, 2);
        // Нічого не змінилося: нічого й не пишемо.
        assert!(!buds.write(&set(TapAction::Assistant)).unwrap().wrote);
        let voice = Change::HoldCycle {
            modes: vec![NoiseMode::Cancelling, NoiseMode::TransparencyVoice],
        };
        assert_eq!(write(&mut buds, &voice), Err(ErrorCode::NotSupported));
        assert_eq!(journal.counts().1 - before, 2);
    }
}
