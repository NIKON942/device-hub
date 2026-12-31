//! Кольори рідного блока, картки й меню: та сама тема, що й у вікні.

use hub_core::themes::Theme;
use tiny_skia::Color;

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

impl From<&Theme> for Palette {
    fn from(theme: &Theme) -> Self {
        let color = |name| {
            let [r, g, b] = theme.color(name);
            Color::from_rgba8(r, g, b, 255)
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
}
