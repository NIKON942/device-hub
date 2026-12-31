//! Теми: вбудовані з папки `themes/` і власні з налаштувань. Ті самі файли читає вікно.

use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// `theme` у налаштуваннях: світла або темна разом із Windows.
pub const SYSTEM: &str = "system";
/// Типові теми; ними ж замінюється видалена.
pub const LIGHT: &str = "light";
pub const DARK: &str = "dark";

pub const COLORS: [&str; 13] = [
    "bg",
    "panel",
    "line",
    "cap",
    "edge",
    "well",
    "text",
    "muted",
    "accent",
    "accent-edge",
    "on",
    "ok",
    "warn",
];
/// Менший контраст тексту вважаємо поганим.
pub const READABLE: f32 = 4.5;
const LONGEST_NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    /// Порожня у вбудованих: їхні назви лежать у перекладах, `theme.<id>`.
    #[serde(default)]
    pub name: String,
    pub dark: bool,
    /// Назва CSS-змінної без дефісів спереду -> `#rrggbb`.
    pub colors: BTreeMap<String, String>,
}

const FILES: [&str; 6] = [
    include_str!("../../../themes/light.json"),
    include_str!("../../../themes/ice.json"),
    include_str!("../../../themes/lilac.json"),
    include_str!("../../../themes/dark.json"),
    include_str!("../../../themes/night.json"),
    include_str!("../../../themes/graphite.json"),
];

pub fn built_in() -> &'static [Theme] {
    static ALL: OnceLock<Vec<Theme>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .map(|f| serde_json::from_str(f).expect("a built-in theme"))
            .to_vec()
    })
}

impl Theme {
    /// Червоний, зелений, синій. Чорний, якщо кольору немає: після `is_good` такого не буває.
    pub fn color(&self, name: &str) -> [u8; 3] {
        self.colors
            .get(name)
            .and_then(|c| parse(c))
            .unwrap_or_default()
    }

    /// Чи можна взяти цю власну тему.
    fn is_good(&self) -> bool {
        let id = &self.id;
        id != SYSTEM
            && !id.is_empty()
            && id.len() <= LONGEST_NAME
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && built_in().iter().all(|t| t.id != *id)
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= LONGEST_NAME
            && self.colors.len() == COLORS.len()
            && COLORS
                .iter()
                .all(|c| self.colors.get(*c).and_then(|v| parse(v)).is_some())
    }
}

fn parse(color: &str) -> Option<[u8; 3]> {
    let hex = color.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// Контраст двох кольорів за WCAG, від 1 до 21.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let light = |c: [u8; 3]| {
        let [r, g, b] = c.map(|v| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Settings {
    pub fn find_theme(&self, id: &str) -> Option<&Theme> {
        built_in().iter().chain(&self.themes).find(|t| t.id == id)
    }

    fn standard(dark: bool) -> &'static Theme {
        let id = if dark { DARK } else { LIGHT };
        built_in().iter().find(|t| t.id == id).expect("standard")
    }

    fn of_kind(&self, dark: bool) -> &Theme {
        let id = if dark {
            &self.dark_theme
        } else {
            &self.light_theme
        };
        self.find_theme(id)
            .unwrap_or_else(|| Settings::standard(dark))
    }

    /// Тема вікна, картки й меню.
    pub fn window_theme(&self, windows_is_light: bool) -> &Theme {
        self.find_theme(&self.theme)
            .unwrap_or_else(|| self.of_kind(!windows_is_light))
    }

    /// Тема для написів просто на панелі завдань. Її тло вибирає Windows, тому світла панель бере
    /// світлу тему, хоч би яка була у вікна, а нечитабельні кольори замінюються типовими.
    pub fn bar_theme(&self, bar_is_light: bool) -> &Theme {
        let chosen = self.window_theme(bar_is_light);
        let theme = if chosen.dark == bar_is_light {
            self.of_kind(!bar_is_light)
        } else {
            chosen
        };
        // Приблизний колір панелі: точний залежить від шпалер.
        let bar = if bar_is_light {
            [0xE9, 0xEE, 0xF3]
        } else {
            [0x1D, 0x23, 0x29]
        };
        let good = ["text", "muted", "warn"]
            .iter()
            .all(|c| contrast(theme.color(c), bar) >= READABLE);
        if good {
            theme
        } else {
            Settings::standard(!bar_is_light)
        }
    }

    /// Після видалення теми її місце займає типова того самого виду.
    pub(crate) fn tidy_themes(&mut self) {
        let mut seen: Vec<String> = vec![];
        self.themes.retain(|t| {
            let good = t.is_good() && !seen.contains(&t.id);
            seen.push(t.id.clone());
            good
        });
        for theme in &mut self.themes {
            theme.name = theme.name.trim().to_owned();
        }
        let fits = |id: &str, dark| self.find_theme(id).is_some_and(|t| t.dark == dark);
        let (light, dark) = (fits(&self.light_theme, false), fits(&self.dark_theme, true));
        if !light {
            LIGHT.clone_into(&mut self.light_theme);
        }
        if !dark {
            DARK.clone_into(&mut self.dark_theme);
        }
        if self.theme != SYSTEM && self.find_theme(&self.theme).is_none() {
            SYSTEM.clone_into(&mut self.theme);
        }
    }

    /// Зміна тем з інтерфейсу: або все правильне, або відмова.
    pub fn accept_themes(&mut self, old: &Settings) -> bool {
        // Вибрану тему щойно видалено.
        if self.theme != SYSTEM
            && self.find_theme(&self.theme).is_none()
            && let Some(gone) = old.find_theme(&self.theme)
        {
            self.theme = Settings::standard(gone.dark).id.clone();
        }
        for (id, dark) in [(&mut self.light_theme, false), (&mut self.dark_theme, true)] {
            if old.themes.iter().any(|t| t.id == *id) && self.themes.iter().all(|t| t.id != *id) {
                *id = Settings::standard(dark).id.clone();
            }
        }
        let mut tidy = self.clone();
        tidy.tidy_themes();
        let same = |s: &Settings| {
            (
                s.theme.clone(),
                s.light_theme.clone(),
                s.dark_theme.clone(),
                s.themes.len(),
            )
        };
        same(&tidy) == same(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(id: &str, dark: bool) -> Theme {
        Theme {
            id: id.into(),
            name: " Моя ".into(),
            ..Settings::standard(dark).clone()
        }
    }

    #[test]
    fn built_in_themes_are_complete_and_readable() {
        let count = |dark| built_in().iter().filter(|t| t.dark == dark).count();
        assert_eq!((count(false), count(true)), (3, 3));
        for t in built_in() {
            assert_eq!(t.colors.len(), COLORS.len(), "{}", t.id);
            assert!(COLORS.iter().all(|c| parse(&t.colors[*c]).is_some()));
            for (ink, backs) in [
                ("text", &["panel", "bg", "cap"][..]),
                ("muted", &["panel", "bg", "cap"]),
                ("on", &["accent"]),
                ("ok", &["panel"]),
                ("warn", &["panel"]),
            ] {
                for back in backs {
                    let c = contrast(t.color(ink), t.color(back));
                    assert!(c >= READABLE, "{} {ink} {back} {c}", t.id);
                }
            }
            // Жодна вбудована тема не потребує заміни на панелі завдань.
            let s = Settings {
                theme: t.id.clone(),
                ..Settings::default()
            };
            assert_eq!(s.bar_theme(!t.dark).id, t.id);
        }
        assert_eq!(contrast([0; 3], [255; 3]).round(), 21.0);
    }

    #[test]
    fn system_mode_has_its_own_light_and_dark_theme() {
        let mut s = Settings {
            light_theme: "ice".into(),
            dark_theme: "night".into(),
            ..Settings::default()
        };
        assert_eq!(s.window_theme(true).id, "ice");
        assert_eq!(s.window_theme(false).id, "night");
        // Вибрана вручну стосується вікна; на світлій панелі темна тема була б нечитабельна.
        s.theme = "graphite".into();
        assert_eq!(s.window_theme(true).id, "graphite");
        assert_eq!(s.bar_theme(false).id, "graphite");
        assert_eq!(s.bar_theme(true).id, "ice");
    }

    #[test]
    fn unreadable_colors_never_reach_the_taskbar() {
        let mut pale = own("pale", false);
        pale.colors.insert("text".into(), "#ffffff".into());
        let s = Settings {
            theme: "pale".into(),
            themes: vec![pale],
            ..Settings::default()
        };
        assert_eq!(s.window_theme(true).id, "pale");
        assert_eq!(s.bar_theme(true).id, LIGHT);
    }

    #[test]
    fn bad_and_missing_themes_are_replaced() {
        let mut half = own("half", true);
        half.colors.remove("text");
        let mut red = own("red", true);
        red.colors.insert("text".into(), "red".into());
        let mut s = Settings {
            theme: "gone".into(),
            light_theme: "night".into(),
            dark_theme: "mine".into(),
            themes: vec![
                own("mine", true),
                own("mine", true),
                own("light", false),
                half,
                red,
            ],
            ..Settings::default()
        };
        s.tidy();
        assert_eq!((s.theme.as_str(), s.light_theme.as_str()), (SYSTEM, LIGHT));
        assert_eq!((s.dark_theme.as_str(), s.themes.len()), ("mine", 1));
        assert_eq!(s.themes[0].name, "Моя");
    }

    #[test]
    fn deleting_a_chosen_theme_brings_the_standard_one_of_its_kind() {
        let old = Settings {
            theme: "mine".into(),
            dark_theme: "mine".into(),
            themes: vec![own("mine", true)],
            ..Settings::default()
        };
        let mut next = Settings {
            themes: vec![],
            ..old.clone()
        };
        assert!(next.accept_themes(&old));
        assert_eq!(
            (next.theme.as_str(), next.dark_theme.as_str()),
            (DARK, DARK)
        );
        for bad in [
            Settings {
                theme: "neon".into(),
                ..Settings::default()
            },
            Settings {
                light_theme: "night".into(),
                ..Settings::default()
            },
            Settings {
                themes: vec![own("light", false)],
                ..Settings::default()
            },
        ] {
            assert!(!bad.clone().accept_themes(&old), "{bad:?}");
        }
    }
}
