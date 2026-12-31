//! Запити до навушників. Кадри й розбір відповідей - з `buds-core` (QuickBuds, GPL-3.0).

use buds_core::msg::{Anc, Inbound};
use buds_core::wire::{self, Message};
use buds_core::{cmd, types};
use hub_core::{Cell, NoiseMode, Part};

/// Product id моделі, для якої відома таблиця режимів шуму (docs/PROTOCOLS.md).
pub const ENCO_AIR2_PRO: &str = "063810";

/// Усі команди, які програма вміє надсилати навушникам. Команд запису й підписок тут немає.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    /// Знайомство: навушники відповідають переліком своїх команд.
    Handshake,
    ProductId,
    Firmware,
    Battery,
    Noise,
}

impl Query {
    pub const ALL: [Query; 5] = [
        Query::Handshake,
        Query::ProductId,
        Query::Firmware,
        Query::Battery,
        Query::Noise,
    ];

    pub fn message(self, seq: u8) -> Message {
        let (cmd, payload) = match self {
            Query::Handshake => cmd::handshake(),
            Query::ProductId => cmd::product_id(),
            Query::Firmware => cmd::firmware(),
            Query::Battery => return cmd::battery(),
            Query::Noise => cmd::anc_read(1, 1),
        };
        Message { cmd, seq, payload }
    }

    pub fn reply_cmd(self) -> u16 {
        self.message(0).cmd | 0x8000
    }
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
}
