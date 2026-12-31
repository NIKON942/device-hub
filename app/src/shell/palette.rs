//! Кольори рідного блока, картки й меню: ті самі CSS-змінні, що й у вікні.

use std::sync::OnceLock;
use tiny_skia::Color;

const TOKENS: &str = include_str!("../../../ui/src/tokens.css");

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub line: Color,
    pub edge: Color,
    pub cap: Color,
    pub accent: Color,
    pub accent_edge: Color,
    pub on: Color,
    pub text: Color,
    pub muted: Color,
    pub warn: Color,
}

impl Palette {
    pub fn get(light: bool) -> Palette {
        static BOTH: OnceLock<[Palette; 2]> = OnceLock::new();
        BOTH.get_or_init(|| {
            let (light, dark) = TOKENS
                .split_once("[data-theme=\"dark\"]")
                .expect("both themes");
            [parse(light), parse(dark)]
        })[usize::from(!light)]
    }
}

fn parse(css: &str) -> Palette {
    let color = |name: &str| {
        let start = css
            .find(&format!("--{name}: #"))
            .unwrap_or_else(|| panic!("--{name}"))
            + name.len()
            + 5;
        let n = u32::from_str_radix(&css[start..start + 6], 16).expect("six hex digits");
        Color::from_rgba8((n >> 16) as u8, (n >> 8) as u8, n as u8, 255)
    };
    Palette {
        bg: color("bg"),
        panel: color("panel"),
        line: color("line"),
        edge: color("edge"),
        cap: color("cap"),
        accent: color("accent"),
        accent_edge: color("accent-edge"),
        on: color("on"),
        text: color("text"),
        muted: color("muted"),
        warn: color("warn"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        let f = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.red()) + 0.7152 * f(c.green()) + 0.0722 * f(c.blue())
    }

    #[test]
    fn values_come_from_the_css_and_are_readable() {
        assert_eq!(
            Palette::get(true).warn,
            Color::from_rgba8(0x87, 0x46, 0x00, 255)
        );
        assert_eq!(
            Palette::get(false).panel,
            Color::from_rgba8(0x21, 0x2C, 0x26, 255)
        );
        for p in [Palette::get(true), Palette::get(false)] {
            for ink in [p.text, p.muted, p.warn] {
                let (a, b) = (luminance(ink), luminance(p.panel));
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
            }
        }
    }
}
