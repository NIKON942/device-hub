//! Кадри живої підсвітки: стовпчики під музику й анімації. Стовпчики та кольори перенесено з AULA
//! Toolkit (`liveLighting.ts`). Лише рахує: надсилає кадри `device`.

use hub_core::KeyColor;
use hub_core::live::{Animation, BANDS, Frame, Scheme};
use serde::Deserialize;
use std::sync::LazyLock;

const COLUMNS: usize = BANDS;
const ROWS: usize = 6;

struct Cell {
    key: u8,
    /// Стовпчик від низьких звуків, ряд знизу.
    column: usize,
    row: usize,
    /// Середина клавіші, від 0 до 1.
    x: f32,
    y: f32,
}

static CELLS: LazyLock<Vec<Cell>> = LazyLock::new(cells);

fn cells() -> Vec<Cell> {
    #[derive(Deserialize)]
    struct File {
        keys: Vec<Key>,
    }
    #[derive(Deserialize)]
    struct Key {
        code: u8,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    }
    let file: File = serde_json::from_str(include_str!("../../../layouts/aula-s75-pro.json"))
        .expect("the layout is checked by tests");
    let middle = |k: &Key| (k.x + k.w / 2.0, k.y + k.h / 2.0);
    let range = |of: fn((f32, f32)) -> f32| {
        let all = file.keys.iter().map(|k| of(middle(k)));
        let (low, high) = all.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        (low, (high - low).max(1.0))
    };
    let ((x0, width), (y0, height)) = (range(|m| m.0), range(|m| m.1));
    let cell = |k: &Key| {
        let (x, y) = middle(k);
        let (x, y) = ((x - x0) / width, (y - y0) / height);
        Cell {
            key: k.code,
            column: ((x * COLUMNS as f32) as usize).min(COLUMNS - 1),
            row: ROWS - 1 - (y * (ROWS - 1) as f32).round() as usize,
            x,
            y,
        }
    };
    file.keys.iter().map(cell).collect()
}

/// Колір із круга: `hue` у градусах.
fn hue(hue: f32) -> [u8; 3] {
    let part = |n: f32| {
        let k = (n + hue / 60.0).rem_euclid(6.0);
        let v = 1.0 - k.min(4.0 - k).clamp(0.0, 1.0);
        (v * 255.0).round() as u8
    };
    [part(5.0), part(3.0), part(1.0)]
}

fn dim(color: [u8; 3], by: f32) -> [u8; 3] {
    color.map(|v| (f32::from(v) * by.clamp(0.0, 1.0)).round() as u8)
}

fn paint(color: impl Fn(&Cell) -> [u8; 3]) -> Frame {
    let one = |c: &Cell| KeyColor {
        key: c.key,
        color: color(c),
    };
    CELLS.iter().map(one).collect()
}

/// Усі клавіші темні.
pub fn dark() -> Frame {
    paint(|_| [0; 3])
}

/// Стовпчики за гучністю смуг, від 0 до 1. `time` - секунди.
pub fn bars(levels: &[f32; BANDS], scheme: Scheme, time: f32, light: f32) -> Frame {
    let turning = hue((time * 36.0) % 360.0);
    if scheme == Scheme::Pulse {
        let loud = levels.iter().sum::<f32>() / COLUMNS as f32;
        return paint(|_| dim(turning, (loud * 1.6).min(1.0) * light));
    }
    paint(|c| {
        let height = (levels[c.column].clamp(0.0, 1.0) * ROWS as f32).round() as usize;
        if c.row >= height {
            return [0; 3];
        }
        let across = c.column as f32 / COLUMNS as f32 * 300.0;
        let color = match scheme {
            Scheme::Traffic if c.row == ROWS - 1 => [255, 0, 0],
            Scheme::Traffic if c.row >= ROWS - 3 => [255, 200, 0],
            Scheme::Traffic => [0, 255, 0],
            Scheme::Rainbow => hue(across),
            Scheme::Gradient => hue(200.0 + c.row as f32 / (ROWS - 1) as f32 * 120.0),
            Scheme::Cycle => turning,
            Scheme::Color(color) => color,
            Scheme::Pulse => unreachable!("handled above"),
        };
        dim(color, light)
    })
}

/// Псевдовипадкове число від 0 до 1, те саме для тих самих `a` і `b`.
fn noise(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x % 10_000) as f32 / 10_000.0
}

/// `time` - секунди, вже з урахуванням швидкості.
pub fn animation(what: Animation, color: [u8; 3], time: f32, light: f32) -> Frame {
    let half = |v: f32| 0.5 + 0.5 * v.sin();
    match what {
        Animation::Wave => {
            paint(|c| dim(hue((c.x * 240.0 - time * 60.0).rem_euclid(360.0)), light))
        }
        Animation::Breathe => paint(|_| dim(color, half(time * 1.6).powi(2) * light)),
        // Кола від середини клавіатури.
        Animation::Ripple => paint(|c| {
            let far = ((c.x - 0.5) * 2.5).hypot(c.y - 0.5);
            dim(color, half(far * 7.0 - time * 3.0).powi(3) * light)
        }),
        // У кожного стовпчика своя крапля.
        Animation::Rain => paint(|c| {
            let column = c.column as u32;
            let run = time * 0.7 + noise(column, 1) * 5.0;
            let speed = 0.7 + noise(column, run as u32) * 0.6;
            let head = run.fract() * speed * 2.2;
            let behind = head - c.y;
            let tail = if behind < 0.0 {
                0.0
            } else {
                1.0 - behind * 1.8
            };
            dim(color, tail * light)
        }),
        // Кожна клавіша спалахує у свій час.
        Animation::Stars => paint(|c| {
            let run = time * 0.8 + noise(c.key.into(), 7) * 10.0;
            let lit = noise(c.key.into(), run as u32) > 0.75;
            let glow = (run.fract() * std::f32::consts::PI).sin();
            dim(color, if lit { glow * light } else { 0.0 })
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(frame: &Frame, key: u8) -> [u8; 3] {
        frame.iter().find(|c| c.key == key).unwrap().color
    }

    #[test]
    fn bars_grow_from_the_bottom() {
        let mut levels = [0.0; BANDS];
        assert!(
            bars(&levels, Scheme::Traffic, 0.0, 1.0)
                .iter()
                .all(|c| c.color == [0; 3])
        );
        levels[0] = 0.5;
        let frame = bars(&levels, Scheme::Traffic, 0.0, 1.0);
        // Лівий Ctrl унизу світить, Esc угорі - ні, права половина темна.
        assert_eq!(color(&frame, 0xE0), [0, 255, 0]);
        assert_eq!(color(&frame, 0x29), [0; 3]);
        assert_eq!(color(&frame, 0x4F), [0; 3]);
        levels[0] = 1.0;
        let frame = bars(&levels, Scheme::Traffic, 0.0, 0.5);
        assert_eq!(color(&frame, 0x29), [128, 0, 0]);
    }

    #[test]
    fn every_frame_has_every_key_once() {
        let all = [
            Animation::Wave,
            Animation::Breathe,
            Animation::Ripple,
            Animation::Rain,
            Animation::Stars,
        ];
        let keys: Vec<u8> = dark().iter().map(|c| c.key).collect();
        assert!(keys.len() > 78 && keys.len() <= 128);
        for what in all {
            let mut seen = std::collections::BTreeSet::new();
            for step in 0..40 {
                let frame = animation(what, [255, 0, 0], step as f32 * 0.1, 1.0);
                assert_eq!(frame.iter().map(|c| c.key).collect::<Vec<_>>(), keys);
                seen.insert(format!("{frame:?}"));
                let off = animation(what, [255, 0, 0], step as f32 * 0.1, 0.0);
                assert_eq!(off, dark());
            }
            assert!(seen.len() > 20, "{what:?} stands still");
        }
        assert_eq!(
            (hue(0.0), hue(120.0), hue(240.0)),
            ([255, 0, 0], [0, 255, 0], [0, 0, 255])
        );
    }
}
