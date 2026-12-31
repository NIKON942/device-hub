//! Коли сповіщати про низький заряд: один раз на кожен поріг.

use crate::{DeviceId, DeviceState, Link};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// На стільки заряд має піднятися над порогом, щоб той спрацював знову. Без цього коливання на
/// межі (20, 21, 20) сповіщало б щоразу.
const REARM: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LowBattery {
    pub device: DeviceId,
    pub percent: u8,
}

#[derive(Default)]
pub struct LowBatteryWatch {
    fired: BTreeMap<DeviceId, BTreeSet<u8>>,
}

impl LowBatteryWatch {
    /// Новий стан пристрою. Повертає сповіщення, якщо перетнуто поріг, про який ще не казали.
    /// Кілька порогів, перетнутих одразу, дають одне сповіщення.
    pub fn update(&mut self, state: &DeviceState, thresholds: &[u8]) -> Option<LowBattery> {
        if state.link != Link::Ready {
            return None;
        }
        let cell = state.lowest()?;
        let fired = self.fired.entry(state.device).or_default();
        fired.retain(|t| cell.percent < t.saturating_add(REARM));
        if cell.charging == Some(true) {
            return None;
        }
        let mut news = false;
        for t in thresholds.iter().filter(|t| cell.percent <= **t) {
            news |= fired.insert(*t);
        }
        news.then_some(LowBattery {
            device: state.device,
            percent: cell.percent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, Part};

    fn state(percent: u8, charging: Option<bool>) -> DeviceState {
        let mut s = DeviceState::new(DeviceId::DEATHADDER);
        s.link = Link::Ready;
        s.battery = vec![Cell {
            part: Part::Single,
            percent,
            charging,
        }];
        s
    }

    fn run(levels: &[u8]) -> Vec<u8> {
        let mut w = LowBatteryWatch::default();
        levels
            .iter()
            .filter_map(|p| w.update(&state(*p, None), &[20, 10]))
            .map(|a| a.percent)
            .collect()
    }

    #[test]
    fn once_per_threshold() {
        assert_eq!(run(&[30, 21, 20, 19, 18, 11, 10, 9, 3]), [20, 10]);
    }

    #[test]
    fn jitter_does_not_repeat_but_recharge_rearms() {
        assert_eq!(run(&[20, 21, 20, 24, 20]), [20]);
        assert_eq!(run(&[20, 100, 20]), [20, 20]);
    }

    #[test]
    fn two_thresholds_at_once_give_one_message() {
        assert_eq!(run(&[8, 7]), [8]);
    }

    #[test]
    fn silent_while_charging_or_asleep() {
        let mut w = LowBatteryWatch::default();
        assert_eq!(w.update(&state(5, Some(true)), &[20]), None);
        let mut asleep = state(5, None);
        asleep.link = Link::Asleep;
        assert_eq!(w.update(&asleep, &[20]), None);
        assert!(w.update(&state(5, Some(false)), &[20]).is_some());
    }
}
