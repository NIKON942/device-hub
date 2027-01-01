//! Вигляд блока, картки, меню та значка трею. Чисті функції: стан на вході, полотно на виході.

use super::canvas::{BLOCK, BODY, Canvas, Icon, SMALL, TITLE, text_width};
use super::palette::Palette;
use crate::hub::{Snapshot, WriteState};
use crate::system::local_time;
use hub_core::i18n::{device_name, t, tf};
use hub_core::settings::{Lang, PopupButtons, PopupData, PopupDevice};
use hub_core::{
    Cell, Change, Connection, Details, DeviceId, DeviceKind, DeviceState, Glow, Link, NoiseMode,
    Part,
};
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

fn ids(snapshot: &Snapshot) -> Vec<DeviceId> {
    snapshot.devices.iter().map(|d| d.device).collect()
}

fn device(snapshot: &Snapshot, device: DeviceId) -> Option<&DeviceState> {
    snapshot.devices.iter().find(|d| d.device == device)
}

/// Заряд словами, кожен навушник окремо. Кейс сюди не входить.
fn levels(state: &DeviceState, lang: Lang) -> Vec<String> {
    let cells = state.battery.iter().filter(|c| c.part != Part::Case);
    cells
        .map(|cell| {
            let level = percent(cell, lang);
            let side = match cell.part {
                Part::Left => "battery.left",
                Part::Right => "battery.right",
                Part::Single | Part::Case => return level,
            };
            format!("{} {level}", t(lang, side))
        })
        .collect()
}

/// Через кабель клавіатура заряду не віддає: тоді видно лише, що вона під'єднана.
fn on_cable(state: &DeviceState) -> bool {
    state.connection == Some(Connection::Cable)
}

const ICON: f32 = 18.0;

/// Частина блока: значок або число біля нього.
enum Piece {
    Icon(Icon),
    Level(String),
}

impl Piece {
    fn width(&self) -> f32 {
        match self {
            // Навушник - ліва або права половина значка пари.
            Piece::Icon(Icon::LeftBud | Icon::RightBud) => ICON / 2.0,
            Piece::Icon(_) => ICON,
            Piece::Level(text) => text_width(text, BLOCK),
        }
    }

    fn draw(&self, c: &mut Canvas, x: f32, color: Color) {
        let top = (BLOCK_HEIGHT - ICON) / 2.0;
        match self {
            Piece::Icon(Icon::RightBud) => {
                c.icon(Icon::RightBud, x - ICON / 2.0, top, ICON, color);
            }
            Piece::Icon(icon) => c.icon(*icon, x, top, ICON, color),
            Piece::Level(text) => c.text(text, x, 0.0, BLOCK_HEIGHT, BLOCK, color),
        }
    }
}

/// Що намалювати для пристрою зліва направо. Порожньо - пристрою в блоці немає.
fn pieces(state: &DeviceState, snapshot: &Snapshot, palette: &Palette) -> Vec<(Piece, Color)> {
    let color = |low: bool| match (state.link, low) {
        (Link::Ready, true) => palette.warn,
        (Link::Ready, false) => palette.text,
        // Дані старі: пристрій спить або не відповів.
        _ => palette.muted,
    };
    let icon = match state.device.kind {
        DeviceKind::Keyboard if on_cable(state) => {
            return vec![(Piece::Icon(Icon::Keyboard), color(false))];
        }
        DeviceKind::Keyboard => Icon::Keyboard,
        // У навушників значок свій для кожного боку.
        DeviceKind::Mouse | DeviceKind::Buds => Icon::Mouse,
    };
    let mut all = Vec::new();
    // Кейс у блоці не показуємо. Навушник поза зв'язком заряду не віддає, тож його тут немає.
    for cell in state.battery.iter().filter(|c| c.part != Part::Case) {
        let level = Piece::Level(percent(cell, snapshot.settings.language));
        let pair = match cell.part {
            Part::Left => [level, Piece::Icon(Icon::LeftBud)],
            Part::Right => [Piece::Icon(Icon::RightBud), level],
            Part::Single | Part::Case => [Piece::Icon(icon), level],
        };
        let color = color(is_low(cell, snapshot));
        all.extend(pair.map(|piece| (piece, color)));
    }
    all
}

/// Проміжок перед частиною: половини значка пари стоять впритул.
fn gap(before: Option<&(Piece, Color)>, piece: &Piece) -> f32 {
    match (before, piece) {
        (None, _) | (Some((Piece::Icon(_), _)), Piece::Icon(_)) => 0.0,
        _ => 6.0,
    }
}

/// Блок: навушники, миші, клавіатури. Бездротовий пристрій без відомого заряду не показуємо.
/// `island` - округлий острівець із власним тлом, для панелі Smooth.
pub fn block(
    snapshot: &Snapshot,
    scale: f32,
    palette: &Palette,
    hover: bool,
    island: bool,
) -> Canvas {
    // В острівця кути круглі, тому вміст далі від країв.
    let padding = if island { 16.0 } else { 10.0 };
    /// Від пристрою до розділювача з кожного боку.
    const APART: f32 = 10.0;
    const DIVIDER: (f32, f32) = (1.0, 16.0);
    let lang = snapshot.settings.language;
    let order = [DeviceKind::Buds, DeviceKind::Mouse, DeviceKind::Keyboard];
    let items: Vec<Vec<(Piece, Color)>> = order
        .into_iter()
        .flat_map(|kind| snapshot.devices.iter().filter(move |d| d.kind == kind))
        .map(|d| pieces(d, snapshot, palette))
        .filter(|item| !item.is_empty())
        .collect();
    let empty = t(lang, "block.empty");
    let width = if items.is_empty() {
        text_width(&empty, BLOCK) + 2.0 * padding
    } else {
        let one = |item: &Vec<(Piece, Color)>| -> f32 {
            let before = std::iter::once(None).chain(item.iter().map(Some));
            item.iter()
                .zip(before)
                .map(|((piece, _), before)| gap(before, piece) + piece.width())
                .sum()
        };
        let inner: f32 = items.iter().map(one).sum();
        let dividers = (items.len() - 1) as f32 * (2.0 * APART + DIVIDER.0);
        inner + dividers + 2.0 * padding
    };
    let mut c = Canvas::new(width.ceil(), BLOCK_HEIGHT, scale);
    let (w, h) = (width.ceil(), BLOCK_HEIGHT);
    let radius = if island { h / 2.0 } else { RADIUS };
    if island {
        let (mut back, mut edge) = (palette.panel, palette.text);
        back.apply_opacity(0.8);
        edge.apply_opacity(0.12);
        c.rounded(0.0, 0.0, w, h, radius, back);
        c.ring(0.0, 0.0, w, h, radius, edge);
    }
    if hover {
        let over = Color::from_rgba8(136, 136, 136, 51);
        c.rounded(0.0, 0.0, w, h, radius, over);
    } else if !island {
        c.rounded(0.0, 0.0, w, h, radius, catcher());
    }
    if items.is_empty() {
        c.text(&empty, padding, 0.0, BLOCK_HEIGHT, BLOCK, palette.muted);
    }
    let mut x = padding;
    // Межі теми на панелі завдань губляться: на темній вони майже чорні.
    let mut divider = palette.muted;
    divider.apply_opacity(0.45);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            let (width, height) = DIVIDER;
            let top = (BLOCK_HEIGHT - height) / 2.0;
            x += APART;
            c.rounded(x, top, width, height, 0.0, divider);
            x += width + APART;
        }
        let mut before = None;
        for part in item {
            let (piece, color) = part;
            x += gap(before, piece);
            piece.draw(&mut c, x, *color);
            x += piece.width();
            before = Some(part);
        }
    }
    c
}

/// Те саме словами: підказка в треї та назва вікна блока для екранних читачів.
pub fn summary(snapshot: &Snapshot) -> String {
    let lang = snapshot.settings.language;
    let all = ids(snapshot);
    let parts: Vec<String> = snapshot
        .devices
        .iter()
        .filter_map(|d| {
            let name = device_name(lang, d.device, &all);
            if on_cable(d) {
                return Some(tf(lang, "tray.cable", &[("device", &name)]));
            }
            let level = levels(d, lang).join(" ");
            let values = [("device", name.as_str()), ("level", level.as_str())];
            (!level.is_empty()).then(|| tf(lang, "tray.level", &values))
        })
        .collect();
    let name = t(lang, "app.name");
    if parts.is_empty() {
        name
    } else {
        format!("{name}: {}", parts.join(", "))
    }
}

/// Сторінка вікна.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Devices,
    Settings,
    Device(DeviceId),
}

impl Page {
    /// Назва, за якою сторінку знаходить `App.tsx`.
    pub fn name(self) -> String {
        match self {
            Page::Devices => "devices".into(),
            Page::Settings => "settings".into(),
            Page::Device(id) => id.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Відкрити вікно на сторінці.
    Open(Page),
    /// Зробити активним рівень DPI за його місцем.
    Stage(DeviceId, usize),
    Polling(DeviceId, u16),
    Noise(DeviceId, NoiseMode),
    Connect(DeviceId),
    Disconnect(DeviceId),
    Refresh,
    Quit,
}

impl Action {
    /// Зміна та її пристрій: на його сторінці про неї можна спитати. `None` - дія самої програми.
    pub fn change(self, snapshot: &Snapshot) -> Option<(DeviceId, Change)> {
        Some(match self {
            Action::Stage(id, active) => {
                let Some(Details::Mouse(m)) = &device(snapshot, id)?.details else {
                    return None;
                };
                let stages = m.stages.clone();
                (id, Change::Stages { stages, active })
            }
            Action::Polling(id, hz) => (id, Change::Polling { hz }),
            Action::Noise(id, mode) => (id, Change::Noise { mode }),
            Action::Connect(id) => (id, Change::Connect),
            Action::Disconnect(id) => (id, Change::Disconnect),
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
    Device(DeviceId),
    /// Клавіша; натиснута - вибране значення.
    Key { label: String, pressed: bool },
    /// Клавіша, яка чекає на пристрій і не натискається.
    Waiting(String),
}

pub struct Panel {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

const MENU: [(&str, Action); 4] = [
    ("action.open", Action::Open(Page::Devices)),
    ("action.refresh", Action::Refresh),
    ("action.settings", Action::Open(Page::Settings)),
    ("action.quit", Action::Quit),
];
const MENU_ROW: f32 = 34.0;
const CARD_ROW: f32 = 48.0;
/// Рядок без другого рядка тексту.
const CARD_LINE: f32 = 34.0;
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
            for (state, chosen) in shown(snapshot) {
                let id = state.device;
                let height = match detail(state, chosen, lang) {
                    Some(_) => CARD_ROW,
                    None => CARD_LINE,
                };
                items.push(row(
                    top,
                    height,
                    Action::Open(Page::Device(id)),
                    Look::Device(id),
                ));
                top += height;
                for keys in card_keys(state, &chosen.buttons, lang) {
                    let step = (width - 32.0 + KEY_GAP) / keys.len() as f32;
                    let busy = is_pending(snapshot, id);
                    for (i, (label, pressed, action)) in keys.into_iter().enumerate() {
                        items.push(Item {
                            left: 16.0 + i as f32 * step,
                            top,
                            width: step - KEY_GAP,
                            height: KEY,
                            action,
                            look: match action {
                                Action::Connect(_) | Action::Disconnect(_) if busy => {
                                    Look::Waiting(label)
                                }
                                _ => Look::Key { label, pressed },
                            },
                        });
                    }
                    top += KEY_LINE;
                }
            }
            if items.is_empty() {
                let look = Look::Line(t(lang, "popup.empty"));
                items.push(row(top, MENU_ROW, Action::Open(Page::Settings), look));
                top += MENU_ROW;
            }
        }
    }
    Panel {
        width,
        height: top + padding,
        items,
    }
}

fn is_pending(snapshot: &Snapshot, id: DeviceId) -> bool {
    let write = snapshot.writes.get(&id);
    write.is_some_and(|w| w.state == WriteState::Pending)
}

type Key = (String, bool, Action);

/// Прозорість із голосом лише показуємо: чи підтримують її ці навушники, не підтверджено.
const OFFERED: [NoiseMode; 3] = [
    NoiseMode::Cancelling,
    NoiseMode::Off,
    NoiseMode::Transparency,
];

const RATES: [u16; 3] = [125, 500, 1000];

/// Пристрої панелі у вибраному порядку.
fn shown(snapshot: &Snapshot) -> impl Iterator<Item = (&DeviceState, &PopupDevice)> {
    let list = snapshot.settings.popup.iter().filter(|d| d.shown);
    list.filter_map(|d| Some((device(snapshot, d.device)?, d)))
}

/// Клавіші під рядком пристрою, по лініях.
fn card_keys(state: &DeviceState, chosen: &[PopupButtons], lang: Lang) -> Vec<Vec<Key>> {
    let id = state.device;
    let connect = |key, action| vec![vec![(t(lang, key), false, action)]];
    let lines = |buttons: &PopupButtons| match (buttons, &state.details, state.link) {
        (PopupButtons::Dpi, Some(Details::Mouse(m)), Link::Ready) if !m.stages.is_empty() => {
            let stage = |(i, s): (usize, &hub_core::Dpi)| {
                (
                    s.x.to_string(),
                    m.active_stage == Some(i),
                    Action::Stage(id, i),
                )
            };
            vec![m.stages.iter().enumerate().map(stage).collect()]
        }
        (PopupButtons::Polling, Some(Details::Mouse(m)), Link::Ready) => {
            let rate = |hz: u16| {
                let label = tf(lang, "mouse.hz", &[("hz", &hz.to_string())]);
                (label, m.polling_hz == Some(hz), Action::Polling(id, hz))
            };
            vec![RATES.map(rate).to_vec()]
        }
        (PopupButtons::Noise, Some(Details::Buds(b)), Link::Ready) if b.noise.is_some() => {
            let key = |m: &NoiseMode| {
                let label = t(lang, &format!("noise.{}", m.id()));
                (label, b.noise == Some(*m), Action::Noise(id, *m))
            };
            let pairs = OFFERED.chunks(2);
            pairs.map(|c| c.iter().map(key).collect()).collect()
        }
        (PopupButtons::Connect, _, Link::Ready) => {
            connect("buds.disconnect", Action::Disconnect(id))
        }
        (PopupButtons::Connect, _, Link::Absent) => connect("buds.connect", Action::Connect(id)),
        _ => vec![],
    };
    chosen.iter().flat_map(lines).collect()
}

impl Item {
    /// Що зробить натискання. `None` - попереднє ще не завершилося.
    pub fn press(&self) -> Option<Action> {
        (!matches!(self.look, Look::Waiting(_))).then_some(self.action)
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
    palette: &Palette,
    hover: Option<usize>,
) -> Canvas {
    let panel = panel(popup, snapshot);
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
        if hover && !matches!(item.look, Look::Key { .. } | Look::Waiting(_)) {
            c.rounded(left, top, w, h, RADIUS, palette.line);
        }
        if hover && matches!(item.look, Look::Key { .. } | Look::Waiting(_)) {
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
        match &item.look {
            Look::Line(text) => c.text(text, SHADOW + 15.0, top, h, BODY, palette.text),
            Look::Device(kind) => {
                if let Some(state) = device(snapshot, *kind) {
                    card_row(&mut c, state, snapshot, palette, top, h);
                }
            }
            Look::Waiting(label) => {
                c.rounded(left, top + 2.0, w, h, RADIUS, palette.edge);
                c.rounded(left, top, w, h, RADIUS, palette.cap);
                let middle = left + (w - text_width(label, BODY)) / 2.0;
                c.text(label, middle, top, h, BODY, palette.muted);
            }
            Look::Key { label, pressed } => {
                let (cap, edge, text, down) = if *pressed {
                    (palette.accent, palette.accent_edge, palette.on, 1.0)
                } else {
                    (palette.cap, palette.edge, palette.text, 0.0)
                };
                c.rounded(left, top + 2.0, w, h, RADIUS, edge);
                c.rounded(left, top + down, w, h, RADIUS, cap);
                let middle = left + (w - text_width(label, BODY)) / 2.0;
                c.text(label, middle, top + down, h, BODY, text);
            }
        }
    }
    c
}

fn card_row(
    c: &mut Canvas,
    state: &DeviceState,
    snapshot: &Snapshot,
    palette: &Palette,
    top: f32,
    height: f32,
) {
    let lang = snapshot.settings.language;
    let Some((_, chosen)) = shown(snapshot).find(|(s, _)| s.device == state.device) else {
        return;
    };
    let (left, right) = (SHADOW + 16.0, SHADOW + CARD_WIDTH - 16.0);
    let name = state
        .model
        .clone()
        .unwrap_or_else(|| t(lang, &format!("device.{}", state.kind.id())));
    let detail = detail(state, chosen, lang);
    // Без другого рядка назва стоїть посередині.
    let line = if detail.is_some() {
        18.0
    } else {
        height - 12.0
    };
    c.text(&name, left, top + 6.0, line, TITLE, palette.text);
    if let Some(detail) = &detail {
        let (detail, color) = match snapshot.writes.get(&state.device).map(|w| w.state) {
            Some(WriteState::Failed) => (&t(lang, "write.failedShort"), palette.warn),
            Some(WriteState::Pending) => (&t(lang, "write.pending"), palette.muted),
            _ => (detail, palette.muted),
        };
        c.text(detail, left, top + 25.0, 16.0, SMALL, color);
    }
    let (level, known) = card_level(state, chosen, detail.is_some(), lang);
    let color = match state.lowest() {
        _ if !known => palette.muted,
        Some(cell) if is_low(&cell, snapshot) => palette.warn,
        _ => palette.text,
    };
    c.text_right(&level, right, top + 6.0, line, BODY, color);
}

/// Заряд праворуч і чи це справді число. Пристрій, якого не видно, а сказати про це більше ніде,
/// каже свій стан замість заряду.
fn card_level(
    state: &DeviceState,
    chosen: &PopupDevice,
    has_detail: bool,
    lang: Lang,
) -> (String, bool) {
    let short = match state.link {
        Link::Failed => "link.failedShort",
        other => link_key(other),
    };
    if !has_detail && !matches!(state.link, Link::Ready | Link::Asleep) {
        return (t(lang, short), false);
    }
    if !chosen.data.contains(&PopupData::Battery) {
        return (String::new(), false);
    }
    if !state.battery.is_empty() {
        return (card_battery(state, lang), true);
    }
    let why = match (state.link, state.connection) {
        (Link::Ready, Some(Connection::Cable)) => "battery.cable",
        (Link::Ready, _) => "battery.none",
        // Чому заряду немає, каже другий рядок.
        _ if has_detail => return (String::new(), false),
        _ => short,
    };
    (t(lang, why), false)
}

fn link_key(link: Link) -> &'static str {
    match link {
        Link::Unknown => "link.unknown",
        Link::Absent => "link.absent",
        Link::Failed => "link.failed",
        Link::Asleep => "link.asleep",
        Link::Ready => "link.ready",
    }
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

/// Другий рядок: вибрані дані, а коли пристрою не видно - його стан. Під кнопками рядок є завжди:
/// у ньому видно, чим закінчився запис.
fn detail(state: &DeviceState, chosen: &PopupDevice, lang: Lang) -> Option<String> {
    if chosen.data.iter().all(|d| *d == PopupData::Battery) && chosen.buttons.is_empty() {
        return None;
    }
    let link = t(lang, link_key(state.link));
    if state.link != Link::Ready {
        return Some(match state.read_at.and_then(local_time) {
            Some(time) => format!("{link}. {}", tf(lang, "read.old", &[("time", &time)])),
            None => link,
        });
    }
    let value = |data: &PopupData| match (data, &state.details) {
        (PopupData::Connection, _) => state.connection.map(|c| match c {
            Connection::Dongle => t(lang, "connection.dongle"),
            Connection::Cable => t(lang, "connection.cable"),
            Connection::Bluetooth => t(lang, "connection.bluetooth"),
        }),
        (PopupData::Dpi, Some(Details::Mouse(m))) => {
            m.dpi.map(|d| format!("{} {}", t(lang, "mouse.dpi"), d.x))
        }
        (PopupData::Polling, Some(Details::Mouse(m))) => m
            .polling_hz
            .map(|hz| tf(lang, "mouse.hz", &[("hz", &hz.to_string())])),
        (PopupData::Noise, Some(Details::Buds(b))) => {
            b.noise.map(|n| t(lang, &format!("noise.{}", n.id())))
        }
        (PopupData::Equalizer, Some(Details::Buds(b))) => b
            .equalizer
            .map(|e| t(lang, &format!("equalizer.{}", e.id()))),
        (PopupData::Lighting, Some(Details::Chroma(c))) => match (c.glow, &c.effect) {
            (Some(Glow::Paint), _) => Some(t(lang, "light.own")),
            (Some(Glow::Effect), Some(e)) => Some(t(lang, &format!("chroma.{}", e.mode.id()))),
            _ => None,
        },
        (PopupData::Lighting, Some(Details::Keyboard(k))) => match (k.glow, &k.effect) {
            (Some(Glow::Paint), _) => Some(t(lang, "light.own")),
            (Some(Glow::Effect), Some(e)) => Some(t(lang, &format!("effect.{}", e.mode))),
            _ => None,
        },
        _ => None,
    };
    let parts: Vec<_> = chosen.data.iter().filter_map(value).collect();
    Some(if parts.is_empty() {
        link
    } else {
        parts.join(", ")
    })
}

/// Значок трею: лінії кольору тексту, щоб його було видно на панелі будь-якої теми.
pub fn tray_icon(size: i32, palette: &Palette) -> Canvas {
    let mut c = Canvas::new(size as f32, size as f32, 1.0);
    c.icon(Icon::Hub, 0.0, 0.0, size as f32, palette.text);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::settings::Settings;
    use hub_core::sim::Mode;

    fn snapshot(sim: &str, language: Lang) -> Snapshot {
        let mode = Mode::parse(sim).unwrap();
        let devices = hub_devices::find(&mode, &[], &Default::default())
            .into_iter()
            .map(|id| {
                let context = hub_devices::Context {
                    journal: Default::default(),
                    mode: mode.clone(),
                    folder: None,
                    seen: false,
                    progress: None,
                    quiet: false,
                };
                let mut state = DeviceState::new(id);
                let reading = hub_devices::open(id, context).unwrap().read();
                state.apply(reading, 1_800_000_000);
                state
            });
        let mut settings = Settings {
            language,
            ..Settings::default()
        };
        let devices: Vec<_> = devices.collect();
        devices.iter().for_each(|d| settings.include(d.device));
        Snapshot {
            devices,
            settings,
            autostart: false,
            conflicts: vec![],
            sim: None,
            writes: Default::default(),
            helpers_taken: vec![],
            launch_failed: false,
            hotkeys_taken: vec![],
            wheel_state: Default::default(),
            autohotkey: false,
            ringing: false,
            progress: Default::default(),
            live_state: Default::default(),
            version: "0.0.0",
            portable: false,
        }
    }

    fn palette(id: &str) -> Palette {
        Settings::default().find_theme(id).unwrap().into()
    }

    #[test]
    fn block_shows_the_keyboard_and_each_earbud() {
        let light = palette("light");
        let width = |s: &Snapshot| block(s, 1.0, &light, false, false).pixels.width();
        let sim = |sim| width(&snapshot(sim, Lang::Uk));
        assert!(sim("none") > 0);
        // Кабель - самий значок, бездротова - ще й заряд, без клавіатури місця не займає.
        let mouse = sim("mouse");
        assert_eq!(sim("mouse,keyboard:absent"), mouse);
        assert!(sim("mouse,keyboard") > mouse);
        assert!(sim("mouse,keyboard:bluetooth") > sim("mouse,keyboard"));
        // Другий навушник додає своє число, кейс - ні.
        let mut s = snapshot("buds", Lang::Uk);
        let both = width(&s);
        let buds = s.devices.iter_mut().find(|d| d.device == DeviceId::ENCO);
        let battery = &mut buds.unwrap().battery;
        battery.retain(|c| c.part != Part::Case);
        assert_eq!(battery.len(), 2);
        assert_eq!(width(&s), both);
        let buds = s.devices.iter_mut().find(|d| d.device == DeviceId::ENCO);
        buds.unwrap().battery.pop();
        assert!(width(&s) < both);
    }

    /// Число стоїть з того боку, де навушник; без зв'язку зникає і число, і половина значка.
    #[test]
    fn each_earbud_has_its_own_side() {
        let mut s = snapshot("buds:low", Lang::Uk);
        let colors = palette("light");
        let look = |s: &Snapshot| -> Vec<String> {
            let buds = device(s, DeviceId::ENCO).unwrap();
            let name = |(piece, color): (Piece, Color)| {
                let low = if color == colors.warn { "!" } else { "" };
                match piece {
                    Piece::Icon(Icon::LeftBud) => format!("left{low}"),
                    Piece::Icon(Icon::RightBud) => format!("right{low}"),
                    Piece::Icon(_) => "other".into(),
                    Piece::Level(text) => text + low,
                }
            };
            pieces(buds, s, &colors).into_iter().map(name).collect()
        };
        let set = |s: &mut Snapshot, levels: &[(Part, u8)]| {
            let buds = s.devices.iter_mut().find(|d| d.device == DeviceId::ENCO);
            buds.unwrap().battery = levels
                .iter()
                .map(|(part, percent)| Cell {
                    part: *part,
                    percent: *percent,
                    charging: Some(false),
                })
                .collect();
        };
        set(
            &mut s,
            &[(Part::Left, 80), (Part::Right, 5), (Part::Case, 3)],
        );
        assert_eq!(look(&s), ["80%", "left", "right!", "5%!"]);
        set(&mut s, &[(Part::Left, 80), (Part::Case, 60)]);
        assert_eq!(look(&s), ["80%", "left"]);
        set(&mut s, &[(Part::Right, 75)]);
        assert_eq!(look(&s), ["right", "75%"]);
        set(&mut s, &[(Part::Case, 60)]);
        assert!(look(&s).is_empty());
    }

    /// Доки заряду не прочитано, самий значок означав би кабель.
    #[test]
    fn a_wireless_keyboard_without_a_level_is_hidden() {
        let mut s = snapshot("mouse,keyboard:bluetooth", Lang::Uk);
        let id = DeviceId::S75;
        let keyboard = s.devices.iter_mut().find(|d| d.device == id).unwrap();
        assert_eq!(keyboard.connection, Some(Connection::Bluetooth));
        assert!(!keyboard.battery.is_empty());
        keyboard.battery.clear();
        assert_eq!(summary(&s), "Device Hub: Миша 64%");
    }

    #[test]
    fn five_devices_are_all_shown() {
        let five = "mouse,buds,keyboard,huntsman,k235";
        let s = snapshot(five, Lang::Uk);
        let text = "Device Hub: Миша 64%, Навушники Л 80% П 75%, S75 Pro через кабель, \
                    Huntsman Mini через кабель, K235 70%";
        assert_eq!(summary(&s), text);
        let rows = panel(Popup::Card, &s).items.len();
        assert_eq!((s.devices.len(), rows), (5, 5));
        let light = palette("light");
        let width = |sim| {
            block(&snapshot(sim, Lang::Uk), 1.0, &light, false, false)
                .pixels
                .width()
        };
        let widths = ["mouse,buds,keyboard", "mouse,buds,keyboard,huntsman", five].map(width);
        assert!(widths[0] < widths[1] && widths[1] < widths[2], "{widths:?}");
    }

    #[test]
    fn words_for_the_tray() {
        let uk = summary(&snapshot("mouse,buds", Lang::Uk));
        assert_eq!(uk, "Device Hub: Миша 64%, Навушники Л 80% П 75%");
        let en = summary(&snapshot("mouse,keyboard", Lang::En));
        assert_eq!(en, "Device Hub: Mouse 64%, Keyboard on cable");
        assert_eq!(summary(&snapshot("none", Lang::En)), "Device Hub");
    }

    /// Усе, що взагалі можна ввімкнути.
    fn full(mut s: Snapshot) -> Snapshot {
        for d in &mut s.settings.popup {
            let (data, buttons) = PopupDevice::choices(d.device);
            (d.data, d.buttons) = (data.to_vec(), buttons.to_vec());
        }
        s
    }

    fn details(s: &Snapshot) -> Vec<Option<String>> {
        let lang = s.settings.language;
        shown(s)
            .map(|(d, chosen)| detail(d, chosen, lang))
            .collect()
    }

    #[test]
    fn only_the_battery_by_default() {
        let s = snapshot("mouse,buds,keyboard:absent", Lang::Uk);
        assert_eq!(details(&s), [None, None, None]);
        let levels: Vec<_> = shown(&s)
            .map(|(d, chosen)| card_level(d, chosen, false, Lang::Uk).0)
            .collect();
        assert_eq!(levels, ["64%", "Л 80%, П 75%, Кейс 60%", "Не під'єднано"]);
        let all = panel(Popup::Card, &s).items;
        assert!(all.iter().all(|i| matches!(i.look, Look::Device(_))));
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn chosen_data_order_and_devices() {
        let mut s = full(snapshot("mouse,buds,keyboard:absent", Lang::Uk));
        let line = |text: &str| Some(text.to_owned());
        assert_eq!(
            details(&s),
            [
                line("DPI 1600, 1000 Гц, донгл 2.4 ГГц"),
                line("Шумозаглушення, Природний баланс, Bluetooth"),
                line("Не під'єднано")
            ]
        );
        s.settings.popup.reverse();
        s.settings.popup[1].shown = false;
        s.settings.popup[2].buttons.clear();
        let actions: Vec<_> = panel(Popup::Card, &s)
            .items
            .iter()
            .map(|i| i.action)
            .collect();
        assert_eq!(
            actions,
            [
                Action::Open(Page::Device(DeviceId::S75)),
                Action::Open(Page::Device(DeviceId::DEATHADDER))
            ]
        );
        s.settings.popup.iter_mut().for_each(|d| d.shown = false);
        assert_eq!(
            panel(Popup::Card, &s).items[0].action,
            Action::Open(Page::Settings)
        );
    }

    /// Найдовші можливі рядки картки не наїжджають один на одного й не виходять за край.
    #[test]
    fn card_texts_fit() {
        let room = CARD_WIDTH - 32.0;
        for lang in [Lang::Uk, Lang::En] {
            let mut s = full(snapshot(
                "mouse,buds,keyboard,huntsman,huntsman-jp,k235",
                lang,
            ));
            for state in &mut s.devices {
                state.battery.iter_mut().for_each(|c| c.percent = 100);
                match &mut state.details {
                    Some(Details::Mouse(m)) => {
                        m.stages.iter_mut().for_each(|s| s.x = 14000);
                        m.dpi = Some(hub_core::Dpi { x: 14000, y: 14000 });
                    }
                    Some(Details::Buds(b)) => b.noise = Some(NoiseMode::TransparencyVoice),
                    Some(Details::Keyboard(k)) => k.glow = Some(Glow::Paint),
                    Some(Details::Chroma(c)) => c.glow = Some(Glow::Paint),
                    Some(Details::Basic) | None => {}
                }
            }
            for link in [
                Link::Ready,
                Link::Asleep,
                Link::Failed,
                Link::Absent,
                Link::Unknown,
            ] {
                s.devices.iter_mut().for_each(|d| d.link = link);
                for (state, chosen) in shown(&s) {
                    let title = text_width(state.model.as_deref().unwrap(), TITLE);
                    for has_detail in [true, false] {
                        let level = card_level(state, chosen, has_detail, lang).0;
                        assert!(title + 8.0 + text_width(&level, BODY) <= room, "{state:?}");
                    }
                    let detail = detail(state, chosen, lang).unwrap();
                    assert!(text_width(&detail, SMALL) <= room, "{detail}");
                }
                for item in panel(Popup::Card, &s).items {
                    if let Look::Key { label, .. } = &item.look {
                        assert!(text_width(label, BODY) + 8.0 <= item.width, "{label}");
                    }
                }
            }
            for key in ["write.failedShort", "write.pending"] {
                assert!(text_width(&t(lang, key), SMALL) <= room);
            }
            assert!(text_width(&t(lang, "popup.empty"), BODY) <= room);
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
        let s = full(snapshot("mouse,buds,keyboard", Lang::Uk));
        let all = actions(&s);
        // Три рядки, п'ять рівнів, три частоти, три режими та "Відключити".
        assert_eq!(all.len(), 15);
        assert!(matches!(
            Action::Polling(DeviceId::DEATHADDER, 500).change(&s),
            Some((DeviceId::DEATHADDER, Change::Polling { hz: 500 }))
        ));
        let stage = Action::Stage(DeviceId::DEATHADDER, 1).change(&s).unwrap();
        assert!(
            matches!(stage, (DeviceId::DEATHADDER, Change::Stages { active: 1, stages }) if stages.len() == 5)
        );
        assert!(all.contains(&Action::Noise(DeviceId::ENCO, NoiseMode::Transparency)));
        // Сонну мишу не змінюємо, від'єднані навушники можна лише під'єднати.
        let s = full(snapshot("mouse:asleep,buds:absent", Lang::Uk));
        assert_eq!(
            actions(&s),
            [
                Action::Open(Page::Device(DeviceId::DEATHADDER)),
                Action::Open(Page::Device(DeviceId::ENCO)),
                Action::Connect(DeviceId::ENCO),
                Action::Open(Page::Device(DeviceId::S75))
            ]
        );
    }

    /// Поки навушники відключаються, друге натискання нічого не робить.
    #[test]
    fn the_connect_key_waits_for_the_device() {
        let mut s = full(snapshot("buds", Lang::Uk));
        let pressed = |s: &Snapshot| -> Vec<Action> {
            let all = panel(Popup::Card, s).items;
            all.iter().filter_map(Item::press).collect()
        };
        let off = Action::Disconnect(DeviceId::ENCO);
        assert!(pressed(&s).contains(&off));
        let status = crate::hub::WriteStatus {
            state: WriteState::Pending,
            error: None,
        };
        s.writes.insert(DeviceId::ENCO, status);
        assert!(!pressed(&s).contains(&off));
        assert!(pressed(&s).contains(&Action::Noise(DeviceId::ENCO, NoiseMode::Off)));
    }

    /// Малюнки для перевірки очима: `cargo test -p device-hub pictures -- --ignored`.
    #[test]
    #[ignore = "writes pictures to target/pictures"]
    fn pictures() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/pictures");
        std::fs::create_dir_all(&folder).unwrap();
        for theme in hub_core::themes::built_in() {
            let (name, light, colors) = (&theme.id, !theme.dark, &Palette::from(theme));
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
            save("island", block(&s, 2.0, colors, false, true));
            save("island-hover", block(&s, 2.0, colors, true, true));
            save("block", block(&s, 2.0, colors, true, false));
            let low = snapshot("mouse,buds:low,keyboard:bluetooth", Lang::Uk);
            save("block-wireless", block(&low, 2.0, colors, false, false));
            for (what, lost) in [("block-left", Part::Right), ("block-right", Part::Left)] {
                let mut one = s.clone();
                for d in &mut one.devices {
                    d.battery.retain(|c| c.part != lost);
                }
                save(what, block(&one, 2.0, colors, false, false));
            }
            save("card", popup(Popup::Card, &s, 2.0, colors, Some(1)));
            save(
                "card-full",
                popup(Popup::Card, &full(s.clone()), 2.0, colors, Some(1)),
            );
            let five = snapshot("mouse,buds,keyboard,huntsman,k235", Lang::Uk);
            save("block-five", block(&five, 2.0, colors, false, false));
            save(
                "card-five",
                popup(Popup::Card, &full(five), 2.0, colors, None),
            );
            save("menu", popup(Popup::Menu, &s, 2.0, colors, Some(0)));
            save("tray", tray_icon(32, colors));
        }
    }
}
