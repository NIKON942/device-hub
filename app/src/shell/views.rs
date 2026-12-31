//! Вигляд блока, картки, меню та значка трею. Чисті функції: стан на вході, полотно на виході.

use super::canvas::{BLOCK, BODY, Canvas, Icon, SMALL, TITLE, text_width};
use super::palette::Palette;
use crate::hub::Snapshot;
use crate::system::local_time;
use hub_core::i18n::{t, tf};
use hub_core::settings::Lang;
use hub_core::{Cell, Connection, Details, DeviceKind, DeviceState, Link, Part};
use tiny_skia::Color;

pub const BLOCK_HEIGHT: f32 = 40.0;
const RADIUS: f32 = 6.0;
const CARD_RADIUS: f32 = 10.0;
const CARD_WIDTH: f32 = 350.0;
const MENU_WIDTH: f32 = 240.0;
/// Поле навколо картки, де лежить тінь.
pub const SHADOW: f32 = 20.0;
/// Майже прозорий: крізь повністю прозоре вікно проходять кліки.
fn catcher() -> Color {
    Color::from_rgba8(128, 128, 128, 1)
}

fn percent(cell: &Cell, lang: Lang) -> String {
    tf(
        lang,
        "battery.percent",
        &[("percent", &cell.percent.to_string())],
    )
}

fn is_low(cell: &Cell, snapshot: &Snapshot) -> bool {
    snapshot
        .settings
        .low_thresholds
        .first()
        .is_some_and(|t| cell.percent <= *t)
}

fn device(snapshot: &Snapshot, kind: DeviceKind) -> Option<&DeviceState> {
    snapshot.devices.iter().find(|d| d.kind == kind)
}

/// Блок: навушники, потім миша. Пристрій без відомого заряду не показуємо.
pub fn block(snapshot: &Snapshot, scale: f32, light: bool, hover: bool) -> Canvas {
    const PADDING: f32 = 10.0;
    const ICON: f32 = 18.0;
    let (palette, lang) = (Palette::get(light), snapshot.settings.language);
    let items: Vec<(Icon, String, Color)> = [
        (DeviceKind::Buds, Icon::Buds),
        (DeviceKind::Mouse, Icon::Mouse),
    ]
    .into_iter()
    .filter_map(|(kind, icon)| {
        let state = device(snapshot, kind)?;
        let cell = state.lowest()?;
        let color = match state.link {
            Link::Ready if is_low(&cell, snapshot) => palette.warn,
            Link::Ready => palette.text,
            // Дані старі: пристрій спить або не відповів.
            _ => palette.muted,
        };
        Some((icon, percent(&cell, lang), color))
    })
    .collect();
    let empty = t(lang, "block.empty");
    let width = if items.is_empty() {
        text_width(&empty, BLOCK) + 2.0 * PADDING
    } else {
        let inner: f32 = items
            .iter()
            .map(|(_, text, _)| ICON + 6.0 + text_width(text, BLOCK))
            .sum();
        inner + 12.0 * (items.len() - 1) as f32 + 2.0 * PADDING
    };
    let mut c = Canvas::new(width.ceil(), BLOCK_HEIGHT, scale);
    let back = if hover {
        Color::from_rgba8(136, 136, 136, 51)
    } else {
        catcher()
    };
    c.rounded(0.0, 0.0, width.ceil(), BLOCK_HEIGHT, RADIUS, back);
    if items.is_empty() {
        c.text(&empty, PADDING, 0.0, BLOCK_HEIGHT, BLOCK, palette.muted);
    }
    let mut x = PADDING;
    for (icon, text, color) in items {
        c.icon(icon, x, (BLOCK_HEIGHT - ICON) / 2.0, ICON, color);
        x += ICON + 6.0;
        c.text(&text, x, 0.0, BLOCK_HEIGHT, BLOCK, color);
        x += text_width(&text, BLOCK) + 12.0;
    }
    c
}

/// Те саме словами: підказка в треї та назва вікна блока для екранних читачів.
pub fn summary(snapshot: &Snapshot) -> String {
    let lang = snapshot.settings.language;
    let parts: Vec<String> = snapshot
        .devices
        .iter()
        .filter_map(|d| {
            let (name, level) = (
                t(lang, &format!("device.{}", d.kind.id())),
                d.lowest()?.percent.to_string(),
            );
            Some(tf(
                lang,
                "tray.level",
                &[("device", &name), ("percent", &level)],
            ))
        })
        .collect();
    let name = t(lang, "app.name");
    if parts.is_empty() {
        name
    } else {
        format!("{name}: {}", parts.join(", "))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Відкрити вікно на сторінці.
    Open(&'static str),
    Refresh,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Card,
    Menu,
}

/// Рядок, який можна вибрати: верх і висота всередині панелі.
pub struct Item {
    pub top: f32,
    pub height: f32,
    pub action: Action,
}

pub struct Panel {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

const MENU: [(&str, Action); 4] = [
    ("action.open", Action::Open("devices")),
    ("action.refresh", Action::Refresh),
    ("action.settings", Action::Open("settings")),
    ("action.quit", Action::Quit),
];
const MENU_ROW: f32 = 34.0;
const CARD_ROW: f32 = 48.0;
const CARD_PADDING: f32 = 8.0;
const MENU_PADDING: f32 = 5.0;

pub fn panel(popup: Popup) -> Panel {
    let (width, padding, row, actions) = match popup {
        Popup::Card => (
            CARD_WIDTH,
            CARD_PADDING,
            CARD_ROW,
            DeviceKind::ALL.map(|k| Action::Open(k.id())).to_vec(),
        ),
        Popup::Menu => (
            MENU_WIDTH,
            MENU_PADDING,
            MENU_ROW,
            MENU.map(|(_, a)| a).to_vec(),
        ),
    };
    let height = actions.len() as f32 * row + 2.0 * padding;
    let items = actions
        .into_iter()
        .enumerate()
        .map(|(i, action)| Item {
            top: padding + i as f32 * row,
            height: row,
            action,
        })
        .collect();
    Panel {
        width,
        height,
        items,
    }
}

impl Panel {
    /// Який рядок під точкою вікна разом із полем тіні.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x - SHADOW, y - SHADOW);
        let inside = (0.0..self.width).contains(&x);
        self.items
            .iter()
            .position(|i| inside && (i.top..i.top + i.height).contains(&y))
    }
}

pub fn popup(
    popup: Popup,
    snapshot: &Snapshot,
    scale: f32,
    light: bool,
    hover: Option<usize>,
) -> Canvas {
    let (panel, palette, lang) = (
        panel(popup),
        Palette::get(light),
        snapshot.settings.language,
    );
    let (w, h) = (panel.width, panel.height);
    let mut c = Canvas::new(w + 2.0 * SHADOW, h + 2.0 * SHADOW, scale);
    // Тінь 0 6px 16px: кілька шарів, що разом дають м'який край.
    for i in 0..12 {
        let grow = 13.0 - i as f32;
        let layer = (
            SHADOW - grow,
            SHADOW - grow + 6.0,
            w + 2.0 * grow,
            h + 2.0 * grow,
        );
        c.rounded(
            layer.0,
            layer.1,
            layer.2,
            layer.3,
            CARD_RADIUS + grow,
            Color::from_rgba8(0, 0, 0, 4),
        );
    }
    c.rounded(
        SHADOW - 1.0,
        SHADOW - 1.0,
        w + 2.0,
        h + 2.0,
        CARD_RADIUS + 1.0,
        palette.edge,
    );
    c.rounded(SHADOW, SHADOW, w, h, CARD_RADIUS, palette.panel);
    for (i, item) in panel.items.iter().enumerate() {
        let top = SHADOW + item.top;
        if hover == Some(i) {
            let side = if popup == Popup::Card {
                CARD_PADDING
            } else {
                MENU_PADDING
            };
            c.rounded(
                SHADOW + side,
                top,
                w - 2.0 * side,
                item.height,
                RADIUS,
                palette.line,
            );
        }
        match popup {
            Popup::Menu => c.text(
                &t(lang, MENU[i].0),
                SHADOW + 15.0,
                top,
                item.height,
                BODY,
                palette.text,
            ),
            Popup::Card => {
                if let Some(state) = device(snapshot, DeviceKind::ALL[i]) {
                    card_row(&mut c, state, snapshot, &palette, top);
                }
            }
        }
    }
    c
}

fn card_row(c: &mut Canvas, state: &DeviceState, snapshot: &Snapshot, palette: &Palette, top: f32) {
    let lang = snapshot.settings.language;
    let (left, right) = (SHADOW + 16.0, SHADOW + CARD_WIDTH - 16.0);
    let name = state
        .model
        .clone()
        .unwrap_or_else(|| t(lang, &format!("device.{}", state.kind.id())));
    c.text(&name, left, top + 6.0, 18.0, TITLE, palette.text);
    c.text(
        &card_detail(state, lang),
        left,
        top + 25.0,
        16.0,
        SMALL,
        palette.muted,
    );
    let color = match state.lowest() {
        Some(cell) if is_low(&cell, snapshot) => palette.warn,
        _ => palette.text,
    };
    c.text_right(
        &card_battery(state, lang),
        right,
        top + 6.0,
        18.0,
        BODY,
        color,
    );
}

fn card_battery(state: &DeviceState, lang: Lang) -> String {
    let cells = state.battery.iter().map(|cell| {
        let part = match cell.part {
            Part::Single => return percent(cell, lang),
            Part::Left => "battery.left",
            Part::Right => "battery.right",
            Part::Case => "battery.case",
        };
        format!("{} {}", t(lang, part), percent(cell, lang))
    });
    cells.collect::<Vec<_>>().join(", ")
}

fn card_detail(state: &DeviceState, lang: Lang) -> String {
    let link = match state.link {
        Link::Unknown => "link.unknown",
        Link::Absent => "link.absent",
        Link::Failed => "link.failed",
        Link::Asleep => "link.asleep",
        Link::Ready => return ready_detail(state, lang),
    };
    let link = t(lang, link);
    match state.read_at.and_then(local_time) {
        Some(time) => format!("{link}. {}", tf(lang, "read.old", &[("time", &time)])),
        None => link,
    }
}

fn ready_detail(state: &DeviceState, lang: Lang) -> String {
    let connection = state.connection.map(|c| match c {
        Connection::Dongle => t(lang, "connection.dongle"),
        Connection::Cable => t(lang, "connection.cable"),
        Connection::Bluetooth => t(lang, "connection.bluetooth"),
    });
    let value = match &state.details {
        Some(Details::Mouse(m)) => m.dpi.map(|d| format!("{} {}", t(lang, "mouse.dpi"), d.x)),
        Some(Details::Buds(b)) => b.noise.map(|n| t(lang, &format!("noise.{}", n.id()))),
        Some(Details::Keyboard(_)) | None => None,
    };
    let kind = || t(lang, &format!("device.{}", state.kind.id()));
    let parts = [value.or_else(|| Some(kind())), connection];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Значок трею: лінії кольору тексту, щоб його було видно на панелі будь-якої теми.
pub fn tray_icon(size: i32, light: bool) -> Canvas {
    let mut c = Canvas::new(size as f32, size as f32, 1.0);
    c.icon(Icon::Hub, 0.0, 0.0, size as f32, Palette::get(light).text);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::settings::Settings;
    use hub_core::sim::Mode;
    use hub_core::worker::Device;

    fn snapshot(sim: &str, language: Lang) -> Snapshot {
        let mode = Mode::parse(sim).unwrap();
        let journal = hub_core::journal::Journal::default();
        let mut all: Vec<Box<dyn Device>> = vec![
            Box::new(dev_razer::mouse(
                journal.clone(),
                mode.sim(DeviceKind::Mouse),
            )),
            Box::new(dev_oppo::buds(journal, mode.sim(DeviceKind::Buds))),
            Box::new(dev_aula::keyboard(false, mode.sim(DeviceKind::Keyboard))),
        ];
        let devices = all.iter_mut().map(|d| {
            let mut state = DeviceState::new(d.kind());
            state.apply(d.read(), 1_800_000_000);
            state
        });
        let settings = Settings {
            language,
            ..Settings::default()
        };
        Snapshot {
            devices: devices.collect(),
            settings,
            autostart: false,
            conflicts: vec![],
            sim: None,
        }
    }

    #[test]
    fn block_shows_only_devices_with_a_level() {
        let width = |sim| {
            block(&snapshot(sim, Lang::Uk), 1.0, true, false)
                .pixels
                .width()
        };
        assert!(width("mouse,buds,keyboard") > width("mouse"));
        assert_eq!(width("mouse"), width("mouse,keyboard"));
        assert!(width("none") > 0);
    }

    #[test]
    fn words_for_the_tray() {
        let uk = summary(&snapshot("mouse,buds", Lang::Uk));
        assert_eq!(uk, "Device Hub: Миша 64%, Навушники 75%");
        assert_eq!(summary(&snapshot("none", Lang::En)), "Device Hub");
    }

    #[test]
    fn card_texts() {
        let s = snapshot("mouse,buds,keyboard:absent", Lang::Uk);
        let detail: Vec<_> = s.devices.iter().map(|d| card_detail(d, Lang::Uk)).collect();
        assert_eq!(
            detail,
            [
                "DPI 1600, донгл 2.4 ГГц",
                "Шумозаглушення, Bluetooth",
                "Не під'єднано"
            ]
        );
        assert_eq!(
            card_battery(&s.devices[1], Lang::Uk),
            "Л 80%, П 75%, Кейс 60%"
        );
    }

    /// Найдовші можливі рядки картки не наїжджають один на одного й не виходять за край.
    #[test]
    fn card_texts_fit() {
        for lang in [Lang::Uk, Lang::En] {
            for mut state in snapshot("mouse,buds,keyboard", lang).devices {
                state.battery.iter_mut().for_each(|c| c.percent = 100);
                let title = text_width(state.model.as_deref().unwrap(), TITLE);
                let room = CARD_WIDTH - 32.0;
                assert!(
                    title + 8.0 + text_width(&card_battery(&state, lang), BODY) <= room,
                    "{state:?}"
                );
                for link in [Link::Ready, Link::Asleep, Link::Failed] {
                    state.link = link;
                    assert!(
                        text_width(&card_detail(&state, lang), SMALL) <= room,
                        "{state:?}"
                    );
                }
            }
            for (key, _) in MENU {
                assert!(text_width(&t(lang, key), BODY) <= MENU_WIDTH - 30.0);
            }
        }
    }

    #[test]
    fn rows_answer_to_clicks() {
        let menu = panel(Popup::Menu);
        assert_eq!(menu.hit(SHADOW + 20.0, SHADOW + 10.0), Some(0));
        assert_eq!(menu.items[3].action, Action::Quit);
        assert_eq!(menu.hit(5.0, SHADOW + 10.0), None);
        assert_eq!(menu.hit(SHADOW + 20.0, 5.0), None);
    }

    /// Малюнки для перевірки очима: `cargo test -p device-hub pictures -- --ignored`.
    #[test]
    #[ignore = "writes pictures to target/pictures"]
    fn pictures() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/pictures");
        std::fs::create_dir_all(&folder).unwrap();
        for (name, light) in [("light", true), ("dark", false)] {
            let s = snapshot("mouse:low,buds,keyboard", Lang::Uk);
            let save = |what: &str, c: Canvas| {
                let back = if light {
                    Color::from_rgba8(233, 238, 243, 255)
                } else {
                    Color::from_rgba8(29, 35, 41, 255)
                };
                let mut under =
                    tiny_skia::Pixmap::new(c.pixels.width(), c.pixels.height()).unwrap();
                under.fill(back);
                let paint = tiny_skia::PixmapPaint::default();
                under.draw_pixmap(
                    0,
                    0,
                    c.pixels.as_ref(),
                    &paint,
                    tiny_skia::Transform::identity(),
                    None,
                );
                under
                    .save_png(folder.join(format!("{what}-{name}.png")))
                    .unwrap();
            };
            save("block", block(&s, 2.0, light, true));
            save("card", popup(Popup::Card, &s, 2.0, light, Some(1)));
            save("menu", popup(Popup::Menu, &s, 2.0, light, Some(0)));
            save("tray", tray_icon(32, light));
        }
    }
}
