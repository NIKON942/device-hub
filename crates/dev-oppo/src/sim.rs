//! Імітація на рівні байтів каналу RFCOMM.

use crate::device::{Port, Transport};
use crate::protocol::{Query, encode};
use buds_core::wire::{Message, Reassembler};
use hub_core::ErrorCode;
use hub_core::sim::{Scenario, SimHandle};

pub struct SimPort(pub SimHandle);

impl Port for SimPort {
    fn open(&self) -> Result<Box<dyn Transport>, ErrorCode> {
        match self.0.get() {
            Scenario::Absent => Err(ErrorCode::NotFound),
            Scenario::Busy => Err(ErrorCode::ChannelBusy),
            scenario => Ok(Box::new(SimBuds {
                scenario,
                frames: Reassembler::default(),
                out: vec![],
            })),
        }
    }
}

struct SimBuds {
    scenario: Scenario,
    frames: Reassembler,
    out: Vec<u8>,
}

impl SimBuds {
    fn answer(&self, query: Query) -> Vec<u8> {
        match query {
            Query::Handshake => vec![0, 0xFF],
            Query::ProductId => vec![0, 0x10, 0x38, 0x06],
            Query::Firmware => {
                let text = b"1,2,119,2,2,119,3,2,104";
                [&[0, 3][..], text].concat()
            }
            Query::Battery if self.scenario == Scenario::Low => vec![0, 3, 1, 9, 2, 12, 3, 60],
            Query::Battery => vec![0, 3, 1, 80, 2, 75, 3, 60],
            Query::Noise => vec![0, 1, 1, 0x01],
        }
    }
}

impl Transport for SimBuds {
    fn send(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
        for asked in self.frames.push(bytes) {
            let query = Query::ALL
                .into_iter()
                .find(|q| q.message(asked.seq) == asked);
            // Незнайома команда означає помилку в програмі, а не в навушниках.
            let query = query.ok_or(ErrorCode::NotSupported)?;
            if self.scenario != Scenario::Asleep {
                let payload = self.answer(query);
                self.out.extend(encode(&Message {
                    cmd: query.reply_cmd(),
                    seq: asked.seq,
                    payload,
                }));
            }
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Vec<u8>, ErrorCode> {
        Ok(std::mem::take(&mut self.out))
    }
}
