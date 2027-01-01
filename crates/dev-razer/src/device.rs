use crate::protocol::{
    Answer, Arguments, Query, Report, Write, decode, encode_action, is_known_write, is_read,
};
use hub_core::bluetooth::Nearby;
use hub_core::change::keeps_left_click;
use hub_core::journal::{Access, Journal};
use hub_core::worker::{Device, Written};
use hub_core::{
    ButtonState, Cell, Change, Connection, Details, DeviceId, Dpi, ErrorCode, MouseButton,
    MouseDetails, Part, Reading,
};
use std::time::{Duration, Instant};

/// Відкрите з'єднання з мишею.
pub trait Transport {
    fn send(&mut self, report: &Report) -> Result<(), ErrorCode>;
    fn receive(&mut self) -> Result<Report, ErrorCode>;
}

/// Те, що вміє знайти мишу та відкрити її.
pub trait Port: Send {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode>;
    /// Миша під'єднана через Bluetooth. Каже це Windows, самій миші нічого не йде.
    fn bluetooth(&self) -> Option<Nearby> {
        None
    }
}

const DEADLINE: Duration = Duration::from_secs(2);
const MAX_PAUSE: Duration = Duration::from_millis(250);

pub struct Mouse {
    port: Box<dyn Port>,
    journal: Journal,
    reply_delay: Duration,
    deadline: Duration,
    /// Останнє прочитане: запис змінює в ньому лише перечитане поле.
    last: Option<MouseDetails>,
    wrote: std::cell::Cell<bool>,
}

impl Mouse {
    pub fn new(port: Box<dyn Port>, journal: Journal, reply_delay: Duration) -> Self {
        Self {
            port,
            journal,
            reply_delay,
            deadline: DEADLINE,
            last: None,
            wrote: Default::default(),
        }
    }

    fn ask(&self, link: &mut dyn Transport, query: Query) -> Result<Arguments, ErrorCode> {
        let request = query.encode();
        // Другий захист після самого `Query`: читання не може виявитися записом.
        if !is_read(&request) {
            return Err(ErrorCode::NotSupported);
        }
        self.exchange(link, Access::Read, &request)
    }

    /// Один запис, без повторів. Що саме збереглося, покаже перечитування.
    fn tell(&self, link: &mut dyn Transport, write: &Write) -> Result<(), ErrorCode> {
        let request = write.encode()?;
        // Другий захист після самого `Write`: лише команди з дозволеного переліку.
        if is_read(&request) || !is_known_write(&request) {
            return Err(ErrorCode::NotSupported);
        }
        self.wrote.set(true);
        match self.exchange(link, Access::Write, &request) {
            // Відповідь зіпсована, а запис міг відбутися: вирішить перечитування.
            Ok(_) | Err(ErrorCode::BadReply) => Ok(()),
            Err(other) => Err(other),
        }
    }

    fn exchange(
        &self,
        link: &mut dyn Transport,
        access: Access,
        request: &Report,
    ) -> Result<Arguments, ErrorCode> {
        self.journal.add(DeviceId::DEATHADDER, access, request);
        link.send(request)?;
        let start = Instant::now();
        let mut pause = self.reply_delay;
        let mut foreign = false;
        while start.elapsed() < self.deadline {
            std::thread::sleep(pause);
            pause = (pause * 8 / 5).clamp(Duration::from_millis(1), MAX_PAUSE);
            let reply = link.receive()?;
            let answer = decode(request, &reply);
            if answer != Answer::Pending {
                self.journal
                    .add(DeviceId::DEATHADDER, Access::Reply, &reply);
            }
            match answer {
                Answer::Pending => {}
                Answer::Foreign => foreign = true,
                Answer::Done(result) => return result,
            }
        }
        // Донгл відповідає сам, тож мовчання означає, що миша спить або далеко.
        Err(if foreign {
            ErrorCode::Conflict
        } else {
            ErrorCode::Asleep
        })
    }
}

impl Mouse {
    fn stages(&self, link: &mut dyn Transport) -> Result<(Vec<Dpi>, Option<usize>), ErrorCode> {
        self.ask(link, Query::DpiStages)?.stages()
    }

    fn button(
        &self,
        link: &mut dyn Transport,
        button: MouseButton,
    ) -> Result<ButtonState, ErrorCode> {
        self.ask(link, Query::Button(button))?.button(button)
    }

    /// Чи мовчить уся миша, а не одна її команда.
    fn is_awake(&self, link: &mut dyn Transport) -> bool {
        self.ask(link, Query::Battery).is_ok()
    }

    /// Другорядне значення. Незрозуміла відповідь чи мовчання про нього не стирає решту прочитаного.
    fn extra<T>(
        &self,
        link: &mut dyn Transport,
        query: Query,
        get: fn(&Arguments) -> Result<T, ErrorCode>,
    ) -> Result<Option<T>, ErrorCode> {
        match self.ask(link, query).and_then(|a| get(&a)) {
            Ok(value) => Ok(Some(value)),
            Err(ErrorCode::NotSupported | ErrorCode::Refused | ErrorCode::BadReply) => Ok(None),
            Err(ErrorCode::Asleep) if self.is_awake(link) => Ok(None),
            Err(other) => Err(other),
        }
    }

    /// Призначення кнопок, які є в миші. Миша, що не знає цієї команди, отримує лише один запит.
    fn buttons(&self, link: &mut dyn Transport) -> Result<Vec<ButtonState>, ErrorCode> {
        let mut found = Vec::new();
        for button in MouseButton::ALL {
            match self.button(link, button) {
                Ok(state) => found.push(state),
                // Такої кнопки немає.
                Err(ErrorCode::Refused | ErrorCode::BadReply) => {}
                // Решту вже прочитано, тож мовчання про кнопки не робить мишу недоступною.
                Err(ErrorCode::NotSupported | ErrorCode::Conflict) => break,
                // Промовчала лише одна: решту все одно питаємо.
                Err(ErrorCode::Asleep) if self.is_awake(link) => {}
                Err(other) => return Err(other),
            }
        }
        Ok(found)
    }

    /// Записує призначення, якщо воно інше, і повертає перечитане.
    fn put_button(
        &self,
        link: &mut dyn Transport,
        button: MouseButton,
        raw: [u8; 7],
    ) -> Result<ButtonState, ErrorCode> {
        let now = self.button(link, button)?;
        if now.raw == raw {
            return Ok(now);
        }
        self.tell(link, &Write::Button(button, raw))?;
        let now = self.button(link, button)?;
        if now.raw == raw {
            Ok(now)
        } else {
            Err(ErrorCode::NotApplied)
        }
    }

    /// Просте значення: прочитати, записати, якщо інше, перечитати й порівняти.
    fn put<T: PartialEq>(
        &self,
        link: &mut dyn Transport,
        (query, write): (Query, Write),
        get: fn(&Arguments) -> Result<T, ErrorCode>,
        wanted: T,
    ) -> Result<Option<T>, ErrorCode> {
        if get(&self.ask(link, query)?)? != wanted {
            self.tell(link, &write)?;
            if get(&self.ask(link, query)?)? != wanted {
                return Err(ErrorCode::NotApplied);
            }
        }
        Ok(Some(wanted))
    }

    fn apply(&self, change: &Change, m: &mut MouseDetails) -> Result<(), ErrorCode> {
        let mut link = self.port.open()?;
        let link = link.as_mut();
        match change {
            Change::Stages { stages, active } => {
                let wanted = (stages.clone(), Some(*active));
                if self.stages(link)? != wanted {
                    self.tell(link, &Write::Stages(stages.clone(), *active))?;
                    if self.stages(link)? != wanted {
                        return Err(ErrorCode::NotApplied);
                    }
                }
                (m.stages, m.active_stage) = wanted;
                // Рівні лише збережено: діюче значення змінює окрема команда.
                let dpi = stages[*active];
                m.dpi = self.put(link, (Query::Dpi, Write::Dpi(dpi)), Arguments::dpi, dpi)?;
            }
            Change::Polling { hz } => {
                let pair = (Query::PollingRate, Write::PollingRate(*hz));
                m.polling_hz = self.put(link, pair, Arguments::polling_hz, *hz)?;
            }
            Change::Idle { seconds } => {
                let pair = (Query::Idle, Write::Idle(*seconds));
                m.idle_seconds = self.put(link, pair, Arguments::idle_seconds, *seconds)?;
            }
            Change::LowThreshold { percent } => {
                let pair = (Query::LowThreshold, Write::LowThreshold(*percent));
                m.low_percent = self.put(link, pair, Arguments::low_percent, *percent)?;
            }
            Change::Button { button, action } => {
                let raw = encode_action(*action).ok_or(ErrorCode::Invalid)?;
                self.put_buttons(link, m, &[(*button, raw)])?;
            }
            Change::RestoreButtons { saved } => {
                let all: Vec<_> = saved.iter().map(|b| (b.button, b.raw)).collect();
                self.put_buttons(link, m, &all)?;
            }
            _ => return Err(ErrorCode::NotSupported),
        }
        Ok(())
    }

    fn put_buttons(
        &self,
        link: &mut dyn Transport,
        m: &mut MouseDetails,
        wanted: &[(MouseButton, [u8; 7])],
    ) -> Result<(), ErrorCode> {
        let mut after = m.buttons.clone();
        // Спершу кнопки, які отримують лівий клік: він не зникає навіть посередині списку.
        let mut order = wanted.to_vec();
        order.sort_by_key(|(_, raw)| *raw != LEFT_CLICK);
        for (button, raw) in &order {
            let state = after
                .iter_mut()
                .find(|b| b.button == *button)
                .ok_or(ErrorCode::NotSupported)?;
            state.raw = *raw;
            state.action = crate::protocol::decode_action(*raw);
        }
        if !keeps_left_click(&after) {
            return Err(ErrorCode::Invalid);
        }
        for (button, raw) in order {
            let state = self.put_button(link, button, raw)?;
            if let Some(b) = m.buttons.iter_mut().find(|b| b.button == button) {
                *b = state;
            }
        }
        Ok(())
    }
}

const LEFT_CLICK: [u8; 7] = [1, 1, 1, 0, 0, 0, 0];

impl Device for Mouse {
    fn id(&self) -> DeviceId {
        DeviceId::DEATHADDER
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        // Старі дані не для запису: за ними перевіряємо, чи лишився лівий клік.
        self.last = None;
        match self.read_dongle() {
            // Донгл може лишатися в комп'ютері, поки сама миша на Bluetooth.
            Err(e @ (ErrorCode::NotFound | ErrorCode::Asleep)) => {
                self.port.bluetooth().map(over_bluetooth).ok_or(e)
            }
            other => other,
        }
    }

    /// Повне читання - понад десяток запитів, тож спершу питаємо лише заряд.
    fn greet(&mut self) -> Result<Option<Reading>, ErrorCode> {
        // Після невдачі повного читання не буде, а старі дані не для запису.
        self.last = None;
        let charge = self
            .port
            .open()
            .and_then(|mut link| self.ask(link.as_mut(), Query::Battery)?.battery_percent());
        match charge {
            Ok(percent) => Ok(Some(over_dongle(percent, None, MouseDetails::default()))),
            Err(e @ (ErrorCode::NotFound | ErrorCode::Asleep)) => {
                let nearby = self.port.bluetooth().map(over_bluetooth);
                nearby.map(Some).ok_or(e)
            }
            Err(error) => Err(error),
        }
    }

    fn write(&mut self, change: &Change) -> Result<Written, ErrorCode> {
        if self.last.is_none() && self.read()?.connection == Connection::Bluetooth {
            return Err(ErrorCode::OverBluetooth);
        }
        // Після невдачі не відомо, що саме записалося, тому забираємо: наступний раз прочитаємо.
        let mut details = self.last.take().ok_or(ErrorCode::BadReply)?;
        self.wrote.set(false);
        self.apply(change, &mut details)?;
        self.last = Some(details.clone());
        Ok(Written {
            details: Some(Details::Mouse(details)),
            wrote: self.wrote.get(),
        })
    }
}

const MODEL: &str = "DeathAdder V2 X HyperSpeed";

fn id() -> String {
    format!("{:04X}:{:04X}", crate::VID, crate::PID)
}

fn over_dongle(percent: Option<u8>, firmware: Option<String>, details: MouseDetails) -> Reading {
    // Батарейка змінна: "заряджається" миша не повідомляє.
    let cell = |percent| Cell {
        part: Part::Single,
        percent,
        charging: None,
    };
    Reading {
        connection: Connection::Dongle,
        model: MODEL.into(),
        id: id(),
        firmware,
        battery: percent.map(cell).into_iter().collect(),
        details: Details::Mouse(details),
    }
}

/// Налаштувань через Bluetooth миша не віддає: немає джерела, де це працювало б із цією моделлю.
fn over_bluetooth(nearby: Nearby) -> Reading {
    let cell = |percent| Cell {
        part: Part::Single,
        percent,
        charging: None,
    };
    Reading {
        connection: Connection::Bluetooth,
        model: MODEL.into(),
        id: id(),
        firmware: None,
        battery: nearby.battery.map(cell).into_iter().collect(),
        details: Details::Mouse(MouseDetails::default()),
    }
}

impl Mouse {
    fn read_dongle(&mut self) -> Result<Reading, ErrorCode> {
        let mut link = self.port.open()?;
        let link = link.as_mut();
        // Заряд першим: якщо миша спить, далі не питаємо.
        let percent = self.ask(link, Query::Battery)?.battery_percent()?;
        let firmware = self.extra(link, Query::Firmware, Arguments::firmware)?;
        let dpi = self.extra(link, Query::Dpi, Arguments::dpi)?;
        let stages = self.extra(link, Query::DpiStages, Arguments::stages)?;
        let (stages, active_stage) = stages.unwrap_or_default();
        let polling_hz = self.extra(link, Query::PollingRate, Arguments::polling_hz)?;
        let idle_seconds = self.extra(link, Query::Idle, Arguments::idle_seconds)?;
        let low_percent = self.extra(link, Query::LowThreshold, Arguments::low_percent)?;
        let serial = self.extra(link, Query::Serial, Arguments::serial)?;
        let details = MouseDetails {
            dpi,
            stages,
            active_stage,
            polling_hz,
            idle_seconds,
            low_percent,
            serial,
            buttons: self.buttons(link)?,
        };
        self.last = Some(details.clone());
        Ok(over_dongle(percent, firmware, details))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::reply;
    use hub_core::sim::{Scenario, SimHandle};
    use hub_core::{ButtonAction, Click};

    fn read(scenario: Scenario) -> (Result<Reading, ErrorCode>, Journal) {
        let journal = Journal::default();
        let mut mouse = crate::mouse(journal.clone(), Some(SimHandle::new(scenario)));
        mouse.deadline = Duration::from_millis(30);
        (mouse.read(), journal)
    }

    #[test]
    fn bluetooth_gives_only_the_battery() {
        let journal = Journal::default();
        let handle = SimHandle::new(Scenario::Bluetooth);
        let mut mouse = crate::mouse(journal.clone(), Some(handle));
        let first = mouse.greet().unwrap().unwrap();
        let r = mouse.read().unwrap();
        assert_eq!(first, r);
        assert_eq!(
            (r.connection, r.battery[0].percent),
            (Connection::Bluetooth, 64)
        );
        let result = mouse.write(&Change::Polling { hz: 500 });
        assert_eq!(result, Err(ErrorCode::OverBluetooth));
        assert_eq!(journal.counts(), (0, 0));
    }

    #[test]
    fn reads_everything_and_writes_nothing() {
        let (reading, journal) = read(Scenario::Ready);
        let reading = reading.unwrap();
        assert_eq!(
            (reading.battery[0].percent, reading.firmware.as_deref()),
            (64, Some("1.4"))
        );
        let Details::Mouse(mouse) = reading.details else {
            panic!()
        };
        assert_eq!(
            (mouse.dpi.map(|d| d.x), mouse.stages.len(), mouse.polling_hz),
            (Some(1600), 5, Some(1000))
        );
        assert_eq!(mouse.active_stage.map(|i| mouse.stages[i].x), Some(1600));
        assert_eq!(
            (mouse.idle_seconds, mouse.low_percent),
            (Some(300), Some(15))
        );
        // Верхню кнопку з кодом 60 ця миша не має.
        assert_eq!(mouse.buttons.len(), 7);
        assert_eq!(journal.counts(), (16, 0));
    }

    #[test]
    fn greets_with_one_request_and_forgets_old_data() {
        let journal = Journal::default();
        let handle = SimHandle::new(Scenario::Ready);
        let mut mouse = Mouse::new(
            Box::new(crate::sim::SimPort::new(handle)),
            journal.clone(),
            Duration::ZERO,
        );
        mouse.read().unwrap();
        let before = journal.counts().0;
        let first = mouse.greet().unwrap().unwrap();
        assert_eq!((first.battery[0].percent, first.firmware), (64, None));
        assert_eq!(journal.counts(), (before + 1, 0));
        assert!(mouse.last.is_none());
    }

    #[test]
    fn scenarios() {
        assert_eq!(read(Scenario::Low).0.unwrap().battery[0].percent, 8);
        assert_eq!(read(Scenario::Absent).0, Err(ErrorCode::NotFound));
        assert_eq!(read(Scenario::Busy).0, Err(ErrorCode::Conflict));
        // Сонна миша отримує один запит, а не п'ять.
        let (result, journal) = read(Scenario::Asleep);
        assert_eq!((result, journal.counts()), (Err(ErrorCode::Asleep), (1, 0)));
    }

    /// Мовчить або лишається зайнятою: чекаємо не довше за межу.
    struct Silent;
    impl Transport for Silent {
        fn send(&mut self, _: &Report) -> Result<(), ErrorCode> {
            Ok(())
        }
        fn receive(&mut self) -> Result<Report, ErrorCode> {
            Ok(reply(&Query::Battery.encode(), 1, &[]))
        }
    }
    impl Port for Silent {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(Silent))
        }
    }

    #[test]
    fn a_silent_mouse_is_asleep_within_the_deadline() {
        let mut mouse = Mouse::new(Box::new(Silent), Journal::default(), Duration::ZERO);
        mouse.deadline = Duration::from_millis(40);
        let start = Instant::now();
        assert_eq!(mouse.read(), Err(ErrorCode::Asleep));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    /// Миша знає лише заряд, на решту відповідає цим статусом.
    struct OnlyBattery(Query, u8);
    impl Transport for OnlyBattery {
        fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
            self.0 = Query::all().find(|q| q.encode() == *report).unwrap();
            Ok(())
        }
        fn receive(&mut self) -> Result<Report, ErrorCode> {
            let status = if self.0 == Query::Battery { 2 } else { self.1 };
            Ok(reply(&self.0.encode(), status, &[0, 255]))
        }
    }
    impl Port for OnlyBattery {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(OnlyBattery(Query::Battery, self.1)))
        }
    }

    /// Миша промовчала про одну кнопку посеред списку.
    struct OneMute(crate::sim::SimPort);
    struct OneMuteLink(Box<dyn Transport>, Report);
    impl Transport for OneMuteLink {
        fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
            self.1 = *report;
            self.0.send(report)
        }
        fn receive(&mut self) -> Result<Report, ErrorCode> {
            if self.1 == Query::Button(MouseButton::Wheel).encode() {
                return Ok(reply(&self.1, 4, &[]));
            }
            self.0.receive()
        }
    }
    impl Port for OneMute {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(OneMuteLink(self.0.open()?, [0; 90])))
        }
    }

    #[test]
    fn one_silent_button_does_not_hide_the_rest() {
        let port = OneMute(crate::sim::SimPort::new(SimHandle::new(Scenario::Ready)));
        let mut mouse = Mouse::new(Box::new(port), Journal::default(), Duration::ZERO);
        let Details::Mouse(m) = mouse.read().unwrap().details else {
            panic!()
        };
        assert_eq!(m.buttons.len(), 6);
        assert!(m.button(MouseButton::Wheel).is_none() && m.button(MouseButton::Back).is_some());
    }

    #[test]
    fn unsupported_extras_do_not_hide_the_battery() {
        // 05 - "не підтримується", 04 - мовчання про одну команду, хоча миша не спить.
        for status in [5, 4] {
            let mut mouse = Mouse::new(
                Box::new(OnlyBattery(Query::Battery, status)),
                Journal::default(),
                Duration::ZERO,
            );
            let r = mouse.read().unwrap();
            assert_eq!((r.battery[0].percent, r.firmware), (100, None));
            let Details::Mouse(m) = r.details else {
                panic!()
            };
            assert_eq!(m, MouseDetails::default());
        }
    }

    const DPI: Dpi = Dpi { x: 800, y: 900 };

    fn sim(scenario: Scenario) -> (Mouse, Journal, SimHandle) {
        let (journal, handle) = (Journal::default(), SimHandle::new(Scenario::Ready));
        let mut mouse = crate::mouse(journal.clone(), Some(handle.clone()));
        mouse.deadline = Duration::from_millis(30);
        mouse.read().unwrap();
        handle.set(scenario);
        (mouse, journal, handle)
    }

    fn write(mouse: &mut Mouse, change: Change) -> Result<MouseDetails, ErrorCode> {
        match mouse.write(&change)?.details {
            Some(Details::Mouse(m)) => Ok(m),
            other => panic!("{other:?}"),
        }
    }

    fn button(button: MouseButton, action: ButtonAction) -> Change {
        Change::Button { button, action }
    }

    #[test]
    fn every_change_is_written_once_read_back_and_kept() {
        let key = ButtonAction::Key {
            modifiers: 3,
            usage: 0x10,
        };
        let changes = [
            Change::Stages {
                stages: vec![DPI, Dpi { x: 1600, y: 1600 }],
                active: 0,
            },
            Change::Polling { hz: 500 },
            Change::Idle { seconds: 600 },
            Change::LowThreshold { percent: 20 },
            button(MouseButton::Back, key),
        ];
        let (mut mouse, journal, _) = sim(Scenario::Ready);
        let mut last = None;
        for change in &changes {
            last = Some(write(&mut mouse, change.clone()).unwrap());
        }
        let m = last.unwrap();
        assert_eq!((m.dpi, m.active_stage), (Some(DPI), Some(0)));
        assert_eq!(
            (m.polling_hz, m.idle_seconds, m.low_percent),
            (Some(500), Some(600), Some(20))
        );
        assert_eq!(m.button(MouseButton::Back).unwrap().action, key);
        // Рівні - це дві команди: збережені рівні й діюче значення.
        assert_eq!(journal.counts().1, 6);
        // Свіже читання бачить те саме.
        let Details::Mouse(again) = mouse.read().unwrap().details else {
            panic!()
        };
        assert_eq!(again, m);
        // Повтор без змін нічого не записує.
        for change in changes {
            write(&mut mouse, change).unwrap();
        }
        assert_eq!(journal.counts().1, 6);
    }

    #[test]
    fn each_write_is_surrounded_by_reads() {
        let (mut mouse, journal, _) = sim(Scenario::Ready);
        let before = journal.entries().len();
        write(&mut mouse, Change::Polling { hz: 125 }).unwrap();
        let kinds: Vec<_> = journal.entries()[before..]
            .iter()
            .map(|e| e.access)
            .collect();
        use Access::{Read, Reply, Write};
        assert_eq!(kinds, [Read, Reply, Write, Reply, Read, Reply]);
    }

    #[test]
    fn a_failed_write_is_not_repeated() {
        for (scenario, error, writes) in [
            (Scenario::Refusing, ErrorCode::NotSupported, 1),
            (Scenario::Asleep, ErrorCode::Asleep, 0),
            (Scenario::Absent, ErrorCode::NotFound, 0),
            (Scenario::Busy, ErrorCode::Conflict, 0),
        ] {
            let (mut mouse, journal, _) = sim(scenario);
            let result = write(&mut mouse, Change::Polling { hz: 125 });
            assert_eq!((result, journal.counts().1), (Err(error), writes));
        }
    }

    #[test]
    fn left_click_never_disappears() {
        let (mut mouse, journal, _) = sim(Scenario::Ready);
        let left = ButtonAction::Click {
            button: Click::Left,
        };
        let off = button(MouseButton::Left, ButtonAction::Disabled);
        assert_eq!(write(&mut mouse, off.clone()), Err(ErrorCode::Invalid));
        assert_eq!(journal.counts().1, 0);
        // Коли лівий клік є деінде, ліву кнопку змінити можна.
        write(&mut mouse, button(MouseButton::Back, left)).unwrap();
        write(&mut mouse, off).unwrap();
    }

    #[test]
    fn original_buttons_come_back_byte_for_byte() {
        let (mut mouse, journal, _) = sim(Scenario::Ready);
        let Details::Mouse(original) = mouse.read().unwrap().details else {
            panic!()
        };
        write(
            &mut mouse,
            button(MouseButton::Back, ButtonAction::Disabled),
        )
        .unwrap();
        // Кнопка з дією, якої програма не розуміє, теж повертається.
        write(
            &mut mouse,
            button(MouseButton::Forward, ButtonAction::DpiUp),
        )
        .unwrap();
        let saved = original.buttons.clone();
        let m = write(&mut mouse, Change::RestoreButtons { saved }).unwrap();
        assert_eq!(m.buttons, original.buttons);
        // Записано лише дві змінені кнопки.
        assert_eq!(journal.counts().1, 4);
    }

    /// Каже "добре", але значення не змінює.
    struct Stubborn(Report);
    impl Transport for Stubborn {
        fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
            self.0 = *report;
            Ok(())
        }
        fn receive(&mut self) -> Result<Report, ErrorCode> {
            Ok(reply(&self.0, 2, &[1]))
        }
    }
    impl Port for Stubborn {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(Stubborn([0; 90])))
        }
    }

    #[test]
    fn an_accepted_but_ignored_write_is_reported() {
        let journal = Journal::default();
        let mut mouse = Mouse::new(Box::new(Stubborn([0; 90])), journal.clone(), Duration::ZERO);
        mouse.last = Some(MouseDetails::default());
        let result = write(&mut mouse, Change::Polling { hz: 500 });
        assert_eq!(
            (result, journal.counts().1),
            (Err(ErrorCode::NotApplied), 1)
        );
    }

    #[test]
    fn nothing_is_written_before_the_first_reading() {
        let journal = Journal::default();
        let handle = SimHandle::new(Scenario::Ready);
        let mut mouse = crate::mouse(journal.clone(), Some(handle));
        let same = mouse.write(&Change::Polling { hz: 1000 }).unwrap();
        assert!(!same.wrote);
        assert_eq!(journal.counts().1, 0);
        assert!(mouse.write(&Change::Polling { hz: 500 }).unwrap().wrote);
        assert!(journal.entries()[0].access == Access::Read);
    }

    /// Запис відбувся, а перечитати не вдалося: далі лівий клік рахуємо за свіжими даними.
    #[test]
    fn the_left_click_check_does_not_trust_data_from_before_a_failure() {
        let (mut mouse, _, handle) = sim(Scenario::Ready);
        let click = |button| ButtonAction::Click { button };
        write(&mut mouse, button(MouseButton::Back, click(Click::Left))).unwrap();
        let stale = mouse.last.clone();
        write(&mut mouse, button(MouseButton::Back, click(Click::Middle))).unwrap();
        mouse.last = stale;
        handle.set(Scenario::Asleep);
        assert!(mouse.read().is_err());
        let off = button(MouseButton::Left, ButtonAction::Disabled);
        assert_eq!(write(&mut mouse, off.clone()), Err(ErrorCode::Asleep));
        handle.set(Scenario::Ready);
        assert_eq!(write(&mut mouse, off), Err(ErrorCode::Invalid));
    }

    #[test]
    fn a_left_click_on_an_unconfirmed_top_button_does_not_count() {
        let (mut mouse, _, _) = sim(Scenario::Ready);
        let left = ButtonAction::Click {
            button: Click::Left,
        };
        write(&mut mouse, button(MouseButton::TopFront, left)).unwrap();
        let off = button(MouseButton::Left, ButtonAction::Disabled);
        assert_eq!(write(&mut mouse, off), Err(ErrorCode::Invalid));
    }
}
