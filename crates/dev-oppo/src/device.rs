use crate::protocol::{self, Query};
use buds_core::msg::{self, Inbound};
use buds_core::wire::Reassembler;
use hub_core::journal::{Access, Journal};
use hub_core::worker::Device;
use hub_core::{BudsDetails, Connection, Details, DeviceKind, ErrorCode, Reading};
use std::time::{Duration, Instant};

/// Відкритий канал. Закривається, коли значення зникає.
pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode>;
    /// Порожньо, якщо за короткий час нічого не прийшло.
    fn receive(&mut self) -> Result<Vec<u8>, ErrorCode>;
}

pub trait Port: Send {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode>;
}

const REPLY_TIME: Duration = Duration::from_secs(2);

pub struct Buds {
    port: Box<dyn Port>,
    journal: Journal,
    /// Пауза після з'єднання: одразу після нього перші кадри можуть загубитися.
    settle: Duration,
    reply_time: Duration,
}

impl Buds {
    pub fn new(port: Box<dyn Port>, journal: Journal, settle: Duration) -> Self {
        Self {
            port,
            journal,
            settle,
            reply_time: REPLY_TIME,
        }
    }
}

/// Одна розмова: канал відкрито, запити йдуть по черзі.
struct Talk<'a> {
    link: Box<dyn Transport>,
    journal: &'a Journal,
    frames: Reassembler,
    seq: u8,
    reply_time: Duration,
}

impl Talk<'_> {
    /// `Timeout`, якщо на цей запит навушники не відповіли: деякі моделі частину запитів мовчки минають.
    fn ask(&mut self, query: Query) -> Result<Inbound, ErrorCode> {
        self.seq = self.seq.wrapping_add(1);
        let message = query.message(self.seq);
        let bytes = protocol::encode(&message);
        // Другий захист після самого `Query`: запис не має дійти до навушників, доки його не дозволено.
        if !protocol::is_read(&message) {
            return Err(ErrorCode::NotSupported);
        }
        self.journal.add(DeviceKind::Buds, Access::Read, &bytes);
        self.link.send(&bytes)?;
        let start = Instant::now();
        while start.elapsed() < self.reply_time {
            let bytes = self.link.receive()?;
            if bytes.is_empty() {
                continue;
            }
            self.journal.add(DeviceKind::Buds, Access::Reply, &bytes);
            let mut answer = None;
            for reply in self.frames.push(&bytes) {
                // Решта - події, які навушники шлють самі. Відповідати на них означало б писати.
                if reply.cmd == query.reply_cmd() {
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
}

impl Device for Buds {
    fn kind(&self) -> DeviceKind {
        DeviceKind::Buds
    }

    /// Канал тримаємо лише на час читання, щоб він не заважав HeyMelody на телефоні.
    fn read(&mut self) -> Result<Reading, ErrorCode> {
        let link = self.port.open()?;
        std::thread::sleep(self.settle);
        let mut talk = Talk {
            link,
            journal: &self.journal,
            frames: Reassembler::default(),
            seq: 0,
            reply_time: self.reply_time,
        };
        talk.ask_optional(Query::Handshake)?;
        let Inbound::Battery(found) = talk.ask(Query::Battery)? else {
            return Err(ErrorCode::BadReply);
        };
        let product = match talk.ask_optional(Query::ProductId)? {
            Some(Inbound::ProductId(id)) => Some(buds_core::cmd::product_text(id)),
            _ => None,
        };
        let firmware = match talk.ask_optional(Query::Firmware)? {
            Some(Inbound::Firmware(parts)) => buds_core::cmd::firmware_text(&parts),
            _ => None,
        };
        let noise = match (&product, talk.ask_optional(Query::Noise)?) {
            (Some(product), Some(reply)) => protocol::noise(product, &reply),
            _ => None,
        };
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
            details: Details::Buds(BudsDetails { noise }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::sim::{Scenario, SimHandle};
    use hub_core::{NoiseMode, Part};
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
        assert_eq!(
            r.details,
            Details::Buds(BudsDetails {
                noise: Some(NoiseMode::Cancelling)
            })
        );
        assert_eq!(journal.counts(), (5, 0));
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
        assert_eq!(r.details, Details::Buds(BudsDetails { noise: None }));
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
                        let _ =
                            msg::decode(&m).map(|r| protocol::noise(protocol::ENCO_AIR2_PRO, &r));
                    }
                }
            }
        }
    }
}
