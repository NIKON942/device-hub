//! Імітація на рівні байтів: справжні кодування й розбір працюють так само, як із мишею.

use crate::device::{Port, Transport};
use crate::protocol::{Query, Report, reply};
use hub_core::ErrorCode;
use hub_core::sim::{Scenario, SimHandle};

pub struct SimPort(pub SimHandle);

impl Port for SimPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        match self.0.get() {
            Scenario::Absent => Err(ErrorCode::NotFound),
            scenario => Ok(Box::new(SimMouse {
                scenario,
                last: None,
            })),
        }
    }
}

struct SimMouse {
    scenario: Scenario,
    last: Option<Query>,
}

const STAGES: [u16; 5] = [400, 800, 1600, 3200, 6400];

impl Transport for SimMouse {
    fn send(&mut self, report: &Report) -> Result<(), ErrorCode> {
        self.last = Query::ALL.into_iter().find(|q| q.encode() == *report);
        // Незнайома команда означає помилку в програмі, а не в миші.
        self.last.map(|_| ()).ok_or(ErrorCode::NotSupported)
    }

    fn receive(&mut self) -> Result<Report, ErrorCode> {
        let query = self.last.ok_or(ErrorCode::Io)?;
        match self.scenario {
            Scenario::Asleep => return Ok(reply(query, 4, &[])),
            Scenario::Busy => {
                let other = if query == Query::Dpi {
                    Query::Battery
                } else {
                    Query::Dpi
                };
                return Ok(reply(other, 2, &[]));
            }
            _ => {}
        }
        let data = match query {
            Query::Firmware => vec![1, 4],
            Query::Battery => vec![
                0,
                if self.scenario == Scenario::Low {
                    20
                } else {
                    163
                },
            ],
            Query::Dpi => vec![0, 0x06, 0x40, 0x06, 0x40, 0, 0],
            Query::PollingRate => vec![1],
            Query::DpiStages => {
                let mut data = vec![1, 3, STAGES.len() as u8];
                for (i, dpi) in STAGES.iter().enumerate() {
                    let [high, low] = dpi.to_be_bytes();
                    data.extend([i as u8 + 1, high, low, high, low, 0, 0]);
                }
                data
            }
        };
        Ok(reply(query, 2, &data))
    }
}
