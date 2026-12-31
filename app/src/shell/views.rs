//! Вигляд блока, картки, меню та значка трею. Чисті функції: стан на вході, полотно на виході.

use super::canvas::{BLOCK, BODY, Canvas, Icon, SMALL, TITLE, text_width};
use super::palette::Palette;
use crate::hub::{Snapshot, WriteState};
use crate::system::local_time;
use hub_core::i18n::{t, tf};
use hub_core::settings::Lang;
use hub_core::{Cell, Change, Connection, Details, DeviceKind, DeviceState, Link, NoiseMode, Part};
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
    /// Зробити активним рівень DPI за його місцем.
    Stage(usize),
    Noise(NoiseMode),
    Connect,
    Disconnect,
    Refresh,
    Quit,
}

impl Action {
    /// Зміна пристрою та сторінка, де про неї можна спитати. `None` - дія самої програми.
    pub fn change(self, snapshot: &Snapshot) -> Option<(Change, &'static str)> {
        let buds = DeviceKind::Buds.id();
        Some(match self {
            Action::Stage(active) => {
                let Some(Details::Mouse(m)) = &device(snapshot, DeviceKind::Mouse)?.details else {
                    return None;
                };
                let stages = m.stages.clone();
                (Change::Stages { stages, active }, DeviceKind::Mouse.id())
            }
            Action::Noise(mode) => (Change::Noise { mode }, buds),
            Action::Connect => (Change::Connect, buds),
            Action::Disconnect => (Change::Disconnect, buds),
            Action::Open(_) | Action::Refresh | Action::Quit => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Card,
    Menu,
}

/// Те, що можна вибрати: місце всередині панелі.
pub struct Item {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    pub action: Action,
    look: Look,
}

enum Look {
    /// Пункт меню.
    Line(String),
    /// Рядок картки з назвою пристрою.
    Device(DeviceKind),
    /// Клавіша; натиснута - вибране значення.
    Key { label: String, pressed: bool },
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

const KEY: f32 = 28.0;
const KEY_LINE: f32 = 34.0;
const KEY_GAP: f32 = 5.0;

pub fn panel(popup: Popup, snapshot: &Snapshot) -> Panel {
    let lang = snapshot.settings.language;
    let (width, padding) = match popup {
        Popup::Card => (CARD_WIDTH, CARD_PADDING),
        Popup::Menu => (MENU_WIDTH, MENU_PADDING),
    };
    let mut items = Vec::new();
    let mut top = padding;
    let row = |top, height, action, look| Item {
        left: padding,
        top,
        width: width - 2.0 * padding,
        height,
        action,
        look,
    };
    match popup {
        Popup::Menu => {
            for (text, action) in MENU {
                items.push(row(top, MENU_ROW, action, Look::Line(t(lang, text))));
                top += MENU_ROW;
            }
        }
        Popup::Card => {
            for kind in DeviceKind::ALL {
                items.push(row(
                    top,
                    CARD_ROW,
                    Action::Open(kind.id()),
                    Look::Device(kind),
                ));
                top += CARD_ROW;
                for keys in device(snapshot, kind).map_or(vec![], |d| card_keys(d, lang)) {
                    let step = (width - 32.0 + KEY_GAP) / keys.len() as f32;
                    for (i, (label, pressed, action)) in keys.into_iter().enumerate() {
                        items.push(Item {
                            left: 16.0 + i as f32 * step,
                            top,
                            width: step - KEY_GAP,
                            height: KEY,
                            action,
                            look: Look::Key { label, pressed },
                        });
                    }
                    top += KEY_LINE;
                }
            }
        }
    }
    Panel {
        width,
        height: top + padding,
        items,
    }
}

type Key = (String, bool, Action);

/// Прозорість із голосом лише показуємо: чи підтримують її ці навушники, не підтверджено.
const OFFERED: [NoiseMode; 3] = [
    NoiseMode::Cancelling,
    NoiseMode::Off,
    NoiseMode::Transparency,
];

/// Клавіші під рядком пристрою, по лініях.
fn card_keys(state: &DeviceState, lang: Lang) -> Vec<Vec<Key>> {
    let connect = |key, action| vec![(t(lang, key), false, action)];
    match (&state.details, state.link) {
        (Some(Details::Mouse(m)), Link::Ready) if !m.stages.is_empty() => {
            let stage = |(i, s): (usize, &hub_core::Dpi)| {
                (s.x.to_string(), m.active_stage == Some(i), Action::Stage(i))
            };
            vec![m.stages.iter().enumerate().map(stage).collect()]
        }
        (Some(Details::Buds(b)), Link::Ready) => {
            let mut lines = Vec::new();
            if b.noise.is_some() {
                let key = |m: &NoiseMode| {
                    let label = t(lang, &format!("noise.{}", m.id()));
                    (label, b.noise == Some(*m), Action::Noise(*m))
                };
                lines.extend(OFFERED.chunks(2).map(|c| c.iter().map(key).collect()));
            }
            lines.push(connect("buds.disconnect", Action::Disconnect));
            lines
        }
        (_, Link::Absent) if state.kind == DeviceKind::Buds => {
            vec![connect("buds.connect", Action::Connect)]
        }
        _ => vec![],
    }
}

impl Panel {
    /// Який рядок під точкою вікна разом із полем тіні.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x - SHADOW, y - SHADOW);
        self.items.iter().position(|i| {
            (i.left..i.left + i.width).contains(&x) && (i.top..i.top + i.height).contains(&y)
        })
    }
}

pub fn popup(
    popup: Popup,
    snapshot: &Snapshot,
    scale: f32,
    light: bool,
    hover: Option<usize>,
) -> Canvas {
    let (panel, palette) = (panel(popup, snapshot), Palette::get(light));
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
        let (left, top, hover) = (SHADOW + item.left, SHADOW + item.top, hover == Some(i));
        let (w, h) = (item.width, item.height);
        if hover && !matches!(item.look, Look::Key { .. }) {
            c.rounded(left, top, w, h, RADIUS, palette.line);
        }
        match &item.look {
            Look::Line(text) => c.text(text, SHADOW + 15.0, top, h, BODY, palette.text),
            Look::Device(kind) => {
                if let Some(state) = device(snapshot, *kind) {
                    card_row(&mut c, state, snapshot, &palette, top);
                }
            }
            Look::Key { label, pressed } => {
                let (cap, edge, text, down) = if *pressed {
                    (palette.accent, palette.accent_edge, palette.on, 1.0)
                } else {
                    (palette.cap, palette.edge, palette.text, 0.0)
                };
                if hover {
                    // Та сама обводка, що й фокус клавіатури у вікні.
                    c.rounded(
                        left - 2.0,
                        top - 2.0,
                        w + 4.0,
                        h + 5.0,
                        RADIUS + 2.0,
                        palette.accent,
                    );
                    c.rounded(
                        left - 1.0,
                        top - 1.0,
                        w + 2.0,
                        h + 3.0,
                        RADIUS + 1.0,
                        palette.panel,
                    );
                }
                c.rounded(left, top + 2.0, w, h, RADIUS, edge);
                c.rounded(left, top + down, w, h, RADIUS, cap);
                let middle = left + (w - text_width(label, BODY)) / 2.0;
                c.text(label, middle, top + down, h, BODY, text);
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
    let (detail, color) = match snapshot.writes.get(&state.kind).map(|w| w.state) {
        Some(WriteState::Failed) => (t(lang, "write.failedShort"), palette.warn),
        Some(WriteState::Pending) => (t(lang, "write.pending"), palette.muted),
        _ => (card_detail(state, lang), palette.muted),
    };
    c.text(&detail, left, top + 25.0, 16.0, SMALL, color);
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
            Box::new(dev_oppo::buds(journal.clone(), mode.sim(DeviceKind::Buds))),
            Box::new(dev_aula::keyboard(
                journal,
                false,
                None,
                mode.sim(DeviceKind::Keyboard),
            )),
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
            writes: Default::default(),
            hotkeys_taken: vec![],
            ringing: false,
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
            let mut s = snapshot("mouse,buds,keyboard", lang);
            if let Some(Details::Mouse(m)) = &mut s.devices[0].details {
                m.stages.iter_mut().for_each(|s| s.x = 14000);
            }
            for item in panel(Popup::Card, &s).items {
                if let Look::Key { label, .. } = &item.look {
                    assert!(text_width(label, BODY) + 8.0 <= item.width, "{label}");
                }
            }
            for key in ["write.failedShort", "write.pending"] {
                assert!(text_width(&t(lang, key), SMALL) <= CARD_WIDTH - 32.0);
            }
            for (key, _) in MENU {
                assert!(text_width(&t(lang, key), BODY) <= MENU_WIDTH - 30.0);
            }
        }
    }

    #[test]
    fn rows_answer_to_clicks() {
        let s = snapshot("mouse,buds,keyboard", Lang::Uk);
        let menu = panel(Popup::Menu, &s);
        assert_eq!(menu.hit(SHADOW + 20.0, SHADOW + 10.0), Some(0));
        assert_eq!(menu.items[3].action, Action::Quit);
        assert_eq!(menu.hit(5.0, SHADOW + 10.0), None);
        assert_eq!(menu.hit(SHADOW + 20.0, 5.0), None);
    }

    #[test]
    fn card_keys_change_the_device_they_belong_to() {
        let actions = |s: &Snapshot| -> Vec<Action> {
            let all = panel(Popup::Card, s).items;
            all.into_iter().map(|i| i.action).collect()
        };
        let s = snapshot("mouse,buds,keyboard", Lang::Uk);
        let all = actions(&s);
        // Три рядки, п'ять рівнів, три режими та "Відключити".
        assert_eq!(all.len(), 12);
        let stage = Action::Stage(1).change(&s).unwrap();
        assert!(
            matches!(stage, (Change::Stages { active: 1, stages }, "mouse") if stages.len() == 5)
        );
        assert!(all.contains(&Action::Noise(NoiseMode::Transparency)));
        // Сонну мишу не змінюємо, від'єднані навушники можна лише під'єднати.
        let s = snapshot("mouse:asleep,buds:absent", Lang::Uk);
        assert_eq!(
            actions(&s),
            [
                Action::Open("mouse"),
                Action::Open("buds"),
                Action::Connect,
                Action::Open("keyboard")
            ]
        );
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
