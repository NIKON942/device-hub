use crate::protocol::{Answer, Arguments, Query, Report, decode, is_read};
use hub_core::journal::{Access, Journal};
use hub_core::worker::Device;
use hub_core::{Cell, Connection, Details, DeviceKind, ErrorCode, MouseDetails, Part, Reading};
use std::time::{Duration, Instant};

/// Відкрите з'єднання з мишею.
pub trait Transport {
    fn send(&mut self, report: &Report) -> Result<(), ErrorCode>;
    fn receive(&mut self) -> Result<Report, ErrorCode>;
}

/// Те, що вміє знайти мишу та відкрити її.
pub trait Port: Send {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode>;
}

const DEADLINE: Duration = Duration::from_secs(2);
const MAX_PAUSE: Duration = Duration::from_millis(250);

pub struct Mouse {
    port: Box<dyn Port>,
    journal: Journal,
    reply_delay: Duration,
    deadline: Duration,
}

impl Mouse {
    pub fn new(port: Box<dyn Port>, journal: Journal, reply_delay: Duration) -> Self {
        Self {
            port,
            journal,
            reply_delay,
            deadline: DEADLINE,
        }
    }

    fn ask(&self, link: &mut dyn Transport, query: Query) -> Result<Arguments, ErrorCode> {
        let request = query.encode();
        // Другий захист після самого `Query`: запис не має дійти до миші, доки його не дозволено.
        if !is_read(&request) {
            return Err(ErrorCode::NotSupported);
        }
        self.journal.add(DeviceKind::Mouse, Access::Read, &request);
        link.send(&request)?;
        let start = Instant::now();
        let mut pause = self.reply_delay;
        let mut foreign = false;
        while start.elapsed() < self.deadline {
            std::thread::sleep(pause);
            pause = (pause * 8 / 5).clamp(Duration::from_millis(1), MAX_PAUSE);
            let reply = link.receive()?;
            let answer = decode(query, &reply);
            if answer != Answer::Pending {
                self.journal.add(DeviceKind::Mouse, Access::Reply, &reply);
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

/// Незрозуміла відповідь на другорядний запит не стирає решту прочитаного.
fn optional<T>(result: Result<T, ErrorCode>) -> Result<Option<T>, ErrorCode> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ErrorCode::NotSupported | ErrorCode::BadReply) => Ok(None),
        Err(other) => Err(other),
    }
}

impl Device for Mouse {
    fn kind(&self) -> DeviceKind {
        DeviceKind::Mouse
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        let mut link = self.port.open()?;
        let mut ask = |query| self.ask(link.as_mut(), query);
        // Заряд першим: якщо миша спить, далі не питаємо.
        let percent = ask(Query::Battery)?.battery_percent()?;
        let firmware = optional(ask(Query::Firmware).and_then(|a| a.firmware()))?;
        let dpi = optional(ask(Query::Dpi).and_then(|a| a.dpi()))?;
        let stages = optional(ask(Query::DpiStages).and_then(|a| a.stages()))?;
        let (stages, active_stage) = stages.unwrap_or_default();
        let polling_hz = optional(ask(Query::PollingRate).and_then(|a| a.polling_hz()))?;
        Ok(Reading {
            connection: Connection::Dongle,
            model: "DeathAdder V2 X HyperSpeed".into(),
            id: format!("{:04X}:{:04X}", crate::VID, crate::PID),
            firmware,
            // Батарейка змінна: "заряджається" миша не повідомляє.
            battery: percent
                .map(|percent| Cell {
                    part: Part::Single,
                    percent,
                    charging: None,
                })
                .into_iter()
                .collect(),
            details: Details::Mouse(MouseDetails {
                dpi,
                stages,
                active_stage,
                polling_hz,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::reply;
    use hub_core::sim::{Scenario, SimHandle};

    fn read(scenario: Scenario) -> (Result<Reading, ErrorCode>, Journal) {
        let journal = Journal::default();
        let mut mouse = crate::mouse(journal.clone(), Some(SimHandle::new(scenario)));
        mouse.deadline = Duration::from_millis(30);
        (mouse.read(), journal)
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
        assert_eq!(journal.counts(), (5, 0));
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
            Ok(reply(Query::Battery, 1, &[]))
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

    /// Миша знає лише заряд, на решту каже "не підтримується".
    struct OnlyBattery(Query);
    impl Transport for OnlyBattery {
        fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
            self.0 = Query::ALL
                .into_iter()
                .find(|q| q.encode() == *report)
                .unwrap();
            Ok(())
        }
        fn receive(&mut self) -> Result<Report, ErrorCode> {
            let status = if self.0 == Query::Battery { 2 } else { 5 };
            Ok(reply(self.0, status, &[0, 255]))
        }
    }
    impl Port for OnlyBattery {
        fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
            Ok(Box::new(OnlyBattery(Query::Battery)))
        }
    }

    #[test]
    fn unsupported_extras_do_not_hide_the_battery() {
        let mut mouse = Mouse::new(
            Box::new(OnlyBattery(Query::Battery)),
            Journal::default(),
            Duration::ZERO,
        );
        let r = mouse.read().unwrap();
        assert_eq!((r.battery[0].percent, r.firmware), (100, None));
        let Details::Mouse(m) = r.details else {
            panic!()
        };
        assert_eq!((m.dpi, m.stages.len(), m.polling_hz), (None, 0, None));
    }
}
