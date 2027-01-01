//! Кодування команд S75 Pro. Лише байти, без введення-виведення.
//!
//! Кабель: пакети по 64 байти. Керівна команда - `04 <op>`, кількість пакетів даних у байтах 8-9,
//! дані закінчуються на `AA 55`. Донгл: кадри `команда, довжина, номер, 28 байтів, сума`, сеансу немає,
//! кожен кадр пишеться одразу.

use hub_core::change::{FN_KEY, LAST_EFFECT, LIGHT_MAX};
use hub_core::macros::{HEAD, MACRO_MEMORY, MAX_MACROS, STEP, TABLE};
use hub_core::{
    ErrorCode, KeyAction, KeyBind, KeyClick, KeyColor, KeyboardOptions, Lighting, Macro, MacroStep,
    Paint, Picture,
};
use serde::Deserialize;
use std::sync::OnceLock;

pub type Packet = [u8; 64];
pub type Frame = [u8; 32];

/// Дані кольорів і призначень: 9 пакетів, по 4 байти на клавішу.
pub const BLOCK: usize = 9 * 64;

/// Також знову вмикає власні призначення й макроси.
pub const BEGIN: u8 = 0x18;
/// Початок запису макросів. Доки не прийде `BEGIN`, власні призначення не діють (розбір 1.03).
pub const BEGIN_MACROS: u8 = 0x19;
pub const END: u8 = 0x02;
pub const APPLY: u8 = 0xF0;
pub const READ_COLORS: u8 = 0xF5;
/// Режим підсвітки, що показує власні кольори клавіш.
const PAINT_MODE: u8 = 0x80;
const BATTERY: u8 = 0x20;
const INFO: u8 = 0x02;
/// Дані одного кадру донгла.
const PART: usize = 28;

/// Усі команди запису, які вміє програма. Кожна, крім часу, пише у flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    Light = 0x13,
    Colors = 0x23,
    BaseKeys = 0x11,
    FnKeys = 0x27,
    Macros = 0x15,
    Options = 0x17,
    /// Час іде в годинник, а не в пам'ять, що зношується.
    Clock = 0x28,
}

impl Write {
    pub const ALL: [Write; 7] = [
        Write::Light,
        Write::Colors,
        Write::BaseKeys,
        Write::FnKeys,
        Write::Macros,
        Write::Options,
        Write::Clock,
    ];

    /// Та сама команда через донгл.
    pub fn over_dongle(self) -> u8 {
        match self {
            Write::Light => 0x05,
            Write::BaseKeys => 0x10,
            Write::FnKeys => 0x12,
            Write::Colors => 0x14,
            Write::Macros => 0x09,
            Write::Options => 0x07,
            Write::Clock => 0x0C,
        }
    }

    pub fn begin(self) -> u8 {
        match self {
            Write::Macros => BEGIN_MACROS,
            _ => BEGIN,
        }
    }

    /// Команда після "кінець". Макроси AULA Toolkit на ній і закінчує, а ми ще вертаємо призначення.
    pub fn last(self) -> Option<u8> {
        match self {
            Write::Macros => Some(BEGIN),
            // Драйвер AULA тут нічого не застосовує.
            Write::Options | Write::Clock => None,
            _ => Some(APPLY),
        }
    }
}

/// Що можна прочитати з пам'яті клавіатури через кабель. Команди взято з розбору прошивки 1.03
/// (`Aula_S75_Pro`, FIRMWARE_AUDIT, розділ 2.4), де вони лише читають. Інших кодів не надсилати.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Info = 0x05,
    BaseKeys = 0x10,
    Light = 0x12,
    Settings = 0x16,
    Colors = 0x22,
    FnKeys = 0x26,
    Macros = 0x14,
}

impl Stored {
    pub const ALL: [Stored; 7] = [
        Stored::Info,
        Stored::Light,
        Stored::Settings,
        Stored::Colors,
        Stored::BaseKeys,
        Stored::FnKeys,
        Stored::Macros,
    ];

    /// Скільки пакетів по 64 байти займає.
    pub fn count(self) -> u8 {
        match self {
            Stored::Info | Stored::Light | Stored::Settings => 1,
            Stored::Colors | Stored::BaseKeys | Stored::FnKeys => 9,
            // Більше за 48 прошивка не віддає.
            Stored::Macros => 48,
        }
    }
}

/// Скільки байтів останній кадр донгла записує поза блоком: 21 кадр по 28 байтів замість 576.
pub const SPILL: u32 = (PART * 21 - BLOCK) as u32;

/// Чи збігається прочитане із сумою байтів, яку клавіатура каже у відповіді на "кінець". Прошивка
/// додає до суми ще один пакет після потрібних: порожній або стертий, з самих `FF`. `next` - пакет
/// шару Fn: він лежить одразу за макросами. Після запису через донгл цей пакет починається з нулів,
/// якими доповнено останній кадр: блок закінчується раніше за нього.
pub fn is_whole(block: &[u8], end: &Packet, next: Option<&Packet>) -> bool {
    let bytes = |all: &[u8]| all.iter().map(|b| u32::from(*b)).sum::<u32>();
    let sum = bytes(block);
    let told = u32::from_le_bytes([end[4], end[5], end[6], end[7]]);
    (end[1], end[3]) == (END, 0x01) && {
        let signed = block.len() == BLOCK && block.ends_with(&[0xAA, 0x55]);
        let spill = if signed { SPILL } else { 0 };
        [0, 64, 64 - spill]
            .map(|erased| sum + erased * 0xFF)
            .contains(&told)
            || next.is_some_and(|n| sum + bytes(n) == told)
    }
}

/// Прошивка з блоку `Stored::Info`. `None`, якщо це не AULA S75 Pro.
pub fn stored_firmware(block: &[u8]) -> Option<u16> {
    let known = block.starts_with(&[0x40, 0x30]) && block.get(4..8)? == [0x45, 0x0C, 0x0A, 0x80];
    known.then(|| u16::from_le_bytes([block[8], block[9]]))
}

/// Останній пакет макросів. Із 49-го починається шар Fn, а прошивка його приймає і стирає.
pub const MACRO_PACKETS: usize = 48;
/// Через донгл пишемо лише першу сторінку пам'яті, 1 КБ: чи стирає прошивка наступні, коли межа
/// потрапляє всередину кадру, джерела не кажуть.
const RADIO_MACROS: usize = 1024 / PART;

/// Один запис: початок, команда, дані, кінець, застосувати.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub write: Write,
    pub data: Vec<Packet>,
    /// Скільки байтів із них - самі дані, без кінцевої мітки й порожнього місця. Лише для макросів.
    pub length: usize,
}

impl Session {
    /// Усі пакети по порядку.
    pub fn packets(&self) -> Vec<Packet> {
        let mut header = command(self.write as u8, self.data.len() as u8);
        // Так робить драйвер AULA. За розбором прошивка на цей байт не зважає.
        header[2] = u8::from(self.write == Write::Options);
        let mut all = vec![command(self.write.begin(), 0), header];
        all.extend(&self.data);
        all.push(command(END, 0));
        all.extend(self.write.last().map(|op| command(op, 0)));
        all
    }

    /// Те саме, поділене на частини: початок, команда, дані, кінець і, якщо є, остання команда.
    pub fn parts(&self) -> (Packet, Packet, &[Packet], Packet, Option<Packet>) {
        let all = self.packets();
        let end = 2 + self.data.len();
        (
            all[0],
            all[1],
            &self.data,
            all[end],
            all.get(end + 1).copied(),
        )
    }

    /// Чи це бокова підсвітка, а не ефект.
    pub fn is_side(&self) -> bool {
        self.write == Write::Light && [SIDE_ON, SIDE_OFF].contains(&self.data[0][0])
    }

    /// Скільки кадрів донгла займуть макроси: формула драйвера AULA.
    fn macro_frames(&self) -> usize {
        self.length / PART
            + if self.length.is_multiple_of(PART) {
                1
            } else {
                2
            }
    }

    /// Чи можна це надіслати донглом.
    pub fn fits_radio(&self) -> bool {
        self.write != Write::Macros || self.macro_frames() <= RADIO_MACROS
    }

    /// Те саме кадрами донгла. Номер кадру задає місце в пам'яті, а меж прошивка не перевіряє: більший
    /// за 20 стер би сусідні дані. Тому блок завжди рівно один, 21 кадр, а межу макросів перевірено
    /// вище.
    pub fn frames(&self) -> Vec<Frame> {
        let command = self.write.over_dongle();
        let all = self.data.concat();
        if matches!(self.write, Write::Light | Write::Options | Write::Clock) {
            let mut part = [0; 16];
            part[..14].copy_from_slice(&all[..14]);
            part[14..].copy_from_slice(&[0xAA, 0x55]);
            return vec![frame(command, 0, &part)];
        }
        if self.write == Write::Macros {
            assert!(self.fits_radio());
            let count = self.macro_frames();
            let mut image = all[..self.length].to_vec();
            image.resize(count * PART, 0);
            image[count * PART - 2..].copy_from_slice(&[0xAA, 0x55]);
            let part = |(i, p): (usize, &[u8])| {
                let mut f = frame(command, i as u8, p);
                if i == count - 1 {
                    f[1] = (self.length % PART) as u8;
                    seal(&mut f);
                }
                f
            };
            return image.chunks(PART).enumerate().map(part).collect();
        }
        assert_eq!(all.len(), BLOCK);
        let parts = all.chunks(PART).enumerate();
        parts.map(|(i, p)| frame(command, i as u8, p)).collect()
    }
}

pub fn command(op: u8, count: u8) -> Packet {
    let mut p = [0; 64];
    (p[0], p[1], p[8]) = (0x04, op, count);
    p
}

fn light(l: &Lighting) -> Session {
    let mut p = [0; 64];
    let [r, g, b] = l.color;
    p[..4].copy_from_slice(&[l.mode, r, g, b]);
    p[8..12].copy_from_slice(&[u8::from(l.colorful), l.brightness, l.speed, l.direction]);
    p[62..].copy_from_slice(&[0xAA, 0x55]);
    Session {
        write: Write::Light,
        data: vec![p],
        length: 64,
    }
}

/// Стільки байтів параметрів має зміст, решта - порожнє місце й мітка.
pub const OPTIONS: usize = 14;

/// Команда живої підсвітки. Діє лише в оперативній пам'яті, без початку й "застосувати".
pub const LIVE: u8 = 0x20;
pub const LIVE_PACKETS: u8 = 8;

/// Кадр живої підсвітки: клавіші поспіль по 4 байти, решта - нулі, мітки в кінці немає.
pub fn live(frame: &[KeyColor]) -> Result<Vec<Packet>, ErrorCode> {
    let mut all = vec![[0; 64]; LIVE_PACKETS.into()];
    let cells = all.as_flattened_mut().as_chunks_mut::<4>().0;
    if frame.len() > cells.len() {
        return Err(ErrorCode::Invalid);
    }
    for (cell, c) in cells.iter_mut().zip(frame) {
        let index = index(c.key).ok_or(ErrorCode::Invalid)?;
        *cell = [index, c.color[0], c.color[1], c.color[2]];
    }
    Ok(all)
}

/// Скільки байтів екрана клавіатура приймає за раз.
pub const CHUNK: usize = 4096;
const SCREEN: u8 = 0x72;
/// Заголовок картинки: кількість кадрів і затримки по два мілісекунди.
const SCREEN_HEAD: usize = 256;

/// Команда, що відкриває запис екрана: кількість шматків по `CHUNK` - два байти.
pub fn screen_header(image: &[u8]) -> Packet {
    let [low, high] = ((image.len() / CHUNK) as u16).to_le_bytes();
    let mut p = command(SCREEN, low);
    (p[2], p[9]) = (1, high);
    p
}

/// Чи підтвердила клавіатура, що записала шматок (`FIRMWARE_AUDIT`, розділ 2.2).
pub fn is_chunk_saved(reply: &[u8]) -> bool {
    reply.starts_with(&[0x01, 0x5A, 0x02])
}

/// Пам'ять екрана: заголовок, кадри поспіль, решта останнього шматка - `FF`.
pub fn screen_image(picture: &Picture) -> Result<Vec<u8>, ErrorCode> {
    // Довша картинка зайшла б на заводські.
    if !picture.is_good() {
        return Err(ErrorCode::Invalid);
    }
    let size = SCREEN_HEAD + picture.pixels.len();
    let mut image = vec![0xFF; size.next_multiple_of(CHUNK)];
    image[0] = picture.delays.len() as u8;
    for (to, delay) in image[1..SCREEN_HEAD].iter_mut().zip(&picture.delays) {
        *to = delay.div_ceil(2).min(0xFF) as u8;
    }
    image[SCREEN_HEAD..size].copy_from_slice(&picture.pixels);
    Ok(image)
}

fn short(write: Write, p: Packet) -> Vec<Session> {
    let data = vec![p];
    vec![Session {
        write,
        data,
        length: 64,
    }]
}

/// Параметри поверх прочитаних байтів `raw`: решта лишається, якою була.
pub fn options(o: &KeyboardOptions, raw: Option<&[u8]>) -> Result<Vec<Session>, ErrorCode> {
    let windows = o.lock_windows.ok_or(ErrorCode::Invalid)?;
    let mut p = [0; 64];
    match raw.and_then(|r| r.first_chunk::<OPTIONS>()) {
        Some(known) if !is_erased(known) => p[..OPTIONS].copy_from_slice(known),
        _ => p[1] = 1,
    }
    p[2..5].copy_from_slice(&[windows.into(), o.lock_alt_f4.into(), windows.into()]);
    (p[6], p[8]) = (o.sleep, o.response);
    p[62..].copy_from_slice(&[0xAA, 0x55]);
    Ok(short(Write::Options, p))
}

fn is_erased(p: &[u8]) -> bool {
    p.iter().all(|b| *b == 0xFF) || p.iter().all(|b| *b == 0)
}

/// `None`, якщо там щось не те, що пише драйвер AULA. Ще не записані параметри - не помилка.
pub fn stored_options(p: &Packet) -> Option<KeyboardOptions> {
    if is_erased(p) {
        return Some(KeyboardOptions {
            lock_windows: Some(false),
            lock_alt_f4: false,
            sleep: 0xFF,
            response: 0xFF,
        });
    }
    let flags = p[2..6].iter().all(|b| *b <= 1);
    // Записане донглом коротше, тож і мітка ближче.
    let whole = p[62..] == [0xAA, 0x55] || p[OPTIONS..][..2] == [0xAA, 0x55];
    (flags && whole).then(|| KeyboardOptions {
        lock_windows: (p[2] == p[4]).then_some(p[2] == 1),
        lock_alt_f4: p[3] == 1,
        sleep: p[6],
        response: p[8],
    })
}

/// Місцевий час: рік від 2000, місяць, день, година, хвилина, секунда, день тижня від неділі.
pub fn clock([year, month, day, hour, minute, second, weekday]: [u8; 7]) -> Vec<Session> {
    let mut p = [0; 64];
    p[..11].copy_from_slice(&[
        0, 1, 0x5A, year, month, day, hour, minute, second, 0, weekday,
    ]);
    p[62..].copy_from_slice(&[0xAA, 0x55]);
    short(Write::Clock, p)
}

/// Коди нижньої й бокової підсвітки. Інших не надсилати: 0x21-0x23 на справжній клавіатурі лише
/// вмикають її, а решти джерела не описують.
const SIDE_ON: u8 = 0x20;
const SIDE_OFF: u8 = 0x24;

/// Та сама команда, що й ефект, але прошивка бере з даних лише перший байт. Кабелем вона при цьому
/// стирає збережений ефект, тож після неї завжди треба `put_back`.
pub fn side(on: bool) -> Session {
    let mut p = [0; 64];
    p[0] = if on { SIDE_ON } else { SIDE_OFF };
    p[62..].copy_from_slice(&[0xAA, 0x55]);
    Session {
        write: Write::Light,
        data: vec![p],
        length: 64,
    }
}

/// Повертає прочитаний ефект байт у байт. `None`, якщо повертати нічого.
pub fn put_back(light: &Packet) -> Option<Session> {
    let nothing = stored_light(light) == Glowing::Nothing || light[0] >> 4 == SIDE_ON >> 4;
    (!nothing).then(|| Session {
        write: Write::Light,
        data: vec![*light],
        length: 64,
    })
}

pub fn effect(l: &Lighting) -> Vec<Session> {
    vec![light(l)]
}

/// Спершу режим власних кольорів, потім самі кольори, як у драйвера AULA.
pub fn paint(p: &Paint) -> Result<Vec<Session>, ErrorCode> {
    let mode = Lighting {
        mode: PAINT_MODE,
        color: [255; 3],
        colorful: false,
        brightness: p.brightness,
        speed: 0,
        direction: 0,
    };
    let mut cells = Vec::new();
    for c in &p.colors {
        let index = index(c.key).ok_or(ErrorCode::Invalid)?;
        cells.push((index, [index, c.color[0], c.color[1], c.color[2]]));
    }
    Ok(vec![light(&mode), block(Write::Colors, &cells)])
}

pub fn keys(write: Write, binds: &[KeyBind]) -> Result<Vec<Session>, ErrorCode> {
    let mut cells = Vec::new();
    for b in binds {
        let index = index(b.key)
            .filter(|_| b.key != FN_KEY)
            .ok_or(ErrorCode::Invalid)?;
        cells.push((index, action(b.action)));
    }
    Ok(vec![block(write, &cells)])
}

fn block(write: Write, cells: &[(u8, [u8; 4])]) -> Session {
    let mut all = [0; BLOCK];
    for (index, bytes) in cells {
        let at = usize::from(*index) * 4;
        all[at..at + 4].copy_from_slice(bytes);
    }
    all[BLOCK - 2..].copy_from_slice(&[0xAA, 0x55]);
    let (packets, _) = all.as_chunks::<64>();
    Session {
        write,
        data: packets.to_vec(),
        length: BLOCK,
    }
}

fn action(a: KeyAction) -> [u8; 4] {
    match a {
        KeyAction::Disabled => [0x05, 0x03, 0, 0],
        // Модифікатор як клавіша - це його біт.
        KeyAction::Key { modifiers, usage } if (0xE0..=0xE7).contains(&usage) => {
            [0x02, modifiers | 1 << (usage - 0xE0), 0, 0]
        }
        KeyAction::Key { modifiers, usage } => [0x02, modifiers, usage, 0],
        KeyAction::Media { usage } => {
            let [low, high] = usage.to_le_bytes();
            [0x03, low, high, 0]
        }
        KeyAction::Mouse { click } => {
            let [a, b] = match click {
                KeyClick::Left => [0x01, 0x01],
                KeyClick::Right => [0x01, 0x02],
                KeyClick::Middle => [0x01, 0x04],
                KeyClick::Double => [0x01, 0x03],
                KeyClick::ScrollUp => [0x03, 0x01],
                KeyClick::ScrollDown => [0x03, 0xFF],
                KeyClick::Back => [0x01, 0x08],
                KeyClick::Forward => [0x01, 0x10],
            };
            [0x01, a, b, 0]
        }
        // Режим 1 з одним повтором: і драйвер AULA, і розбір прошивки читають це як "один раз".
        KeyAction::Macro { index } => [0x06, index, 1, 1],
        KeyAction::Other { raw } => raw,
    }
}

/// Дія з чотирьох байтів пам'яті. Усе, що не кодується назад точно так само, лишається сирим: запис
/// шару поверне ці байти на місце.
fn parsed(raw: [u8; 4]) -> KeyAction {
    const CLICKS: [KeyClick; 8] = [
        KeyClick::Left,
        KeyClick::Right,
        KeyClick::Middle,
        KeyClick::Double,
        KeyClick::ScrollUp,
        KeyClick::ScrollDown,
        KeyClick::Back,
        KeyClick::Forward,
    ];
    let known = match raw {
        [0x05, ..] => Some(KeyAction::Disabled),
        [0x02, 0, 0, _] | [0x03, 0, 0, _] => None,
        [0x02, modifiers, usage, _] => Some(KeyAction::Key { modifiers, usage }),
        [0x03, low, high, _] => Some(KeyAction::Media {
            usage: u16::from_le_bytes([low, high]),
        }),
        [0x06, index, 1, 1] if usize::from(index) < MAX_MACROS => Some(KeyAction::Macro { index }),
        _ => CLICKS
            .map(|click| KeyAction::Mouse { click })
            .into_iter()
            .find(|a| action(*a) == raw),
    };
    known
        .filter(|a| action(*a) == raw)
        .unwrap_or(KeyAction::Other { raw })
}

/// Чи блок на своєму місці: записаний закінчується міткою, у незаписаному немає нічого. Загублений
/// пакет зсунув би призначення на інші, теж справжні клавіші.
fn is_aligned(block: &[u8]) -> bool {
    let blank = |b: u8| block.iter().all(|v| *v == b);
    block.len() == BLOCK && (block.ends_with(&[0xAA, 0x55]) || blank(0) || blank(0xFF))
}

fn step(s: MacroStep) -> [u8; STEP] {
    match s {
        MacroStep::Down { key } => [0, 0, key, 0xB0],
        MacroStep::Up { key } => [0, 0, key, 0x30],
        MacroStep::Press { button } => [0, 0, button, 0x90],
        MacroStep::Release { button } => [0, 0, button, 0x10],
        MacroStep::Pause { ms } => {
            let [low, high] = ms.to_le_bytes();
            [low, high, 0, 0x50]
        }
        MacroStep::Other { raw } => raw,
    }
}

fn parsed_step(raw: [u8; STEP]) -> MacroStep {
    match raw {
        [0, 0, key, 0xB0] => MacroStep::Down { key },
        [0, 0, key, 0x30] => MacroStep::Up { key },
        [0, 0, button, 0x90] => MacroStep::Press { button },
        [0, 0, button, 0x10] => MacroStep::Release { button },
        [low, high, 0, 0x50] => MacroStep::Pause {
            ms: u16::from_le_bytes([low, high]),
        },
        raw => MacroStep::Other { raw },
    }
}

/// Усі макроси: таблиця зі зміщеннями, тоді самі кроки. Повтори розгорнуто.
pub fn macros(all: &[Macro]) -> Result<Vec<Session>, ErrorCode> {
    let mut image = vec![0; TABLE];
    if all.len() > MAX_MACROS {
        return Err(ErrorCode::Invalid);
    }
    for (i, m) in all.iter().enumerate() {
        let steps = m.played().ok_or(ErrorCode::Invalid)?;
        let entry = &mut image[i * 4..i * 4 + 4];
        if steps.is_empty() {
            entry.fill(0xFF);
            continue;
        }
        let at = image.len();
        image[i * 4..i * 4 + 2].copy_from_slice(&(at as u16).to_le_bytes());
        image.extend((steps.len() as u16).to_le_bytes());
        image.extend([0; HEAD - 2]);
        image.extend(steps.into_iter().flat_map(step));
        if image.len() > MACRO_MEMORY {
            return Err(ErrorCode::Invalid);
        }
    }
    let length = image.len();
    let count = length / 64 + if length.is_multiple_of(64) { 1 } else { 2 };
    assert!(count <= MACRO_PACKETS);
    image.resize(count * 64, 0);
    image[count * 64 - 2..].copy_from_slice(&[0xAA, 0x55]);
    Ok(vec![Session {
        write: Write::Macros,
        data: image.as_chunks::<64>().0.to_vec(),
        length,
    }])
}

/// Кроки макросів за місцями з прочитаної пам'яті. `None`, якщо таблиця не така, як пише драйвер
/// AULA: макроси мають лежати поспіль одразу за нею. Тоді ні показати їх чесно, ні записати поверх.
pub fn stored_macros(block: &[u8]) -> Option<Vec<Vec<MacroStep>>> {
    let entries = block.get(..TABLE)?.as_chunks::<4>().0;
    let mut slots = vec![vec![]; MAX_MACROS];
    let mut next = TABLE;
    let mut used: Vec<(usize, usize)> = vec![];
    for (i, entry) in entries.iter().enumerate().filter(|(_, e)| !is_blank(*e)) {
        let [low, high, 0, 0] = *entry else {
            return None;
        };
        used.push((u16::from_le_bytes([low, high]).into(), i));
    }
    used.sort_unstable();
    for (at, i) in used {
        let [low, high, 0, 0, 0, 0, 0, 0] = *block.get(at..)?.first_chunk::<HEAD>()? else {
            return None;
        };
        let end = at + HEAD + usize::from(u16::from_le_bytes([low, high])) * STEP;
        // Макрос без кроків - теж порожнє місце: так його записує web-driver.
        if at != next || end > MACRO_MEMORY {
            return None;
        }
        let steps = block.get(at + HEAD..end)?.as_chunks::<STEP>().0;
        slots[i] = steps.iter().copied().map(parsed_step).collect();
        next = end;
    }
    while slots.last().is_some_and(Vec::is_empty) {
        slots.pop();
    }
    Some(slots)
}

/// Чи це той самий шар: порядок і різні записи однієї дії нічого не міняють.
pub fn same_binds(a: &[KeyBind], b: &[KeyBind]) -> bool {
    let plain = |list: &[KeyBind]| {
        let mut all: Vec<_> = list.iter().map(|b| (b.key, action(b.action))).collect();
        all.sort_unstable();
        all
    };
    plain(a) == plain(b)
}

/// Комірка, у яку нічого не записано: нулі або стерта пам'ять.
fn is_blank(cell: &[u8]) -> bool {
    cell == [0; 4] || cell == [0xFF; 4]
}

/// Комірки блоку за клавішами. `None`, якщо щось записано поза клавішами, які програма знає: такий
/// блок не можна ні показати чесно, ні записати, нічого не втративши.
fn cells(block: &[u8]) -> Option<Vec<(u8, u8, [u8; 4])>> {
    let (all, []) = block.as_chunks::<4>() else {
        return None;
    };
    // В останній комірці лежить кінцева мітка.
    let (_, all) = all.split_last().filter(|_| is_aligned(block))?;
    let mut found = vec![];
    for (at, cell) in all.iter().enumerate().filter(|(_, c)| !is_blank(*c)) {
        let (key, index) = layout().iter().find(|(_, i)| usize::from(*i) == at)?;
        found.push((*key, *index, *cell));
    }
    found.sort_unstable();
    Some(found)
}

/// Призначення з прочитаного шару.
pub fn stored_binds(block: &[u8]) -> Option<Vec<KeyBind>> {
    let bind = |(key, _, raw): (u8, u8, [u8; 4])| {
        (key != FN_KEY).then(|| KeyBind {
            key,
            action: parsed(raw),
        })
    };
    cells(block)?.into_iter().map(bind).collect()
}

/// Збережені кольори клавіш. Темних у списку немає.
pub fn stored_colors(block: &[u8]) -> Option<Vec<KeyColor>> {
    // Номер у кожної комірки свій, тож і "порожня" з номером - це темна клавіша.
    let (all, []) = block.as_chunks::<4>() else {
        return None;
    };
    if !is_aligned(block) {
        return None;
    }
    let mut colors = vec![];
    for (key, index) in layout() {
        let cell = all[usize::from(*index)];
        if is_blank(&cell) {
            continue;
        }
        let [number, color @ ..] = cell;
        if number != *index {
            return None;
        }
        if color != [0; 3] {
            colors.push(KeyColor { key: *key, color });
        }
    }
    colors.sort_unstable_by_key(|c| c.key);
    Some(colors)
}

/// Що з підсвітки збережено останнім.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glowing {
    Effect(Lighting),
    /// Власні кольори з цією яскравістю.
    Paint(u8),
    /// Ще не записували.
    Nothing,
    /// Незнайомий режим або значення: лише самі байти.
    Odd([u8; 14]),
}

/// Підсвітка, останній раз записана з комп'ютера.
pub fn stored_light(p: &Packet) -> Glowing {
    if [0, 0xFF].iter().any(|b| p.iter().all(|v| v == b)) {
        return Glowing::Nothing;
    }
    let l = Lighting {
        mode: p[0],
        color: [p[1], p[2], p[3]],
        colorful: p[8] != 0,
        brightness: p[9],
        speed: p[10],
        direction: p[11],
    };
    let sane = l.brightness <= LIGHT_MAX && l.speed <= LIGHT_MAX && l.direction <= 3;
    match l.mode {
        PAINT_MODE if sane => Glowing::Paint(l.brightness),
        0..=LAST_EFFECT if sane => Glowing::Effect(l),
        _ => Glowing::Odd(*p.first_chunk().expect("a packet")),
    }
}

/// Кольори всіх клавіш із прочитаного блоку. `None`, якщо хоч одна клавіша не на своєму місці.
/// Клавіша без кольору може прийти й без номера: самі нулі, як у нашому записі.
pub fn colors(block: &[u8; BLOCK]) -> Option<Vec<KeyColor>> {
    let mut signed = false;
    let one = |&(key, index): &(u8, u8)| {
        let at = usize::from(index) * 4;
        let quad = &block[at..at + 4];
        signed |= index != 0 && quad[0] == index;
        (quad[0] == index || quad == [0; 4]).then(|| KeyColor {
            key,
            color: [quad[1], quad[2], quad[3]],
        })
    };
    let all = layout().iter().map(one).collect();
    if signed { all } else { None }
}

fn frame(command: u8, number: u8, part: &[u8]) -> Frame {
    let mut f = [0; 32];
    (f[0], f[1], f[2]) = (command, part.len() as u8, number);
    f[3..3 + part.len()].copy_from_slice(part);
    seal(&mut f);
    f
}

fn seal(f: &mut Frame) {
    f[31] = f[..31].iter().fold(0, |sum: u8, b| sum.wrapping_add(*b));
}

pub fn battery_request() -> Frame {
    frame(BATTERY, 0, &[0])
}

/// Хто на зв'язку з донглом (`Aula_S75_Pro`, `read_device_info`).
pub fn info_request() -> Frame {
    frame(INFO, 0, &[])
}

/// Прошивка клавіатури, якщо це саме S75 Pro. `None` - інша клавіатура або незрозуміла відповідь.
pub fn info(reply: &Frame) -> Option<u16> {
    let word = |at: usize| u16::from_le_bytes([reply[at], reply[at + 1]]);
    (is_echo(&info_request(), reply) && (word(7), word(9)) == crate::CABLE).then(|| word(11))
}

/// Клавіатура підтверджує кадр, повертаючи його команду, довжину й номер.
pub fn is_echo(sent: &Frame, reply: &Frame) -> bool {
    sent[..3] == reply[..3]
}

/// Відсотки з відповіді донгла. `None`, якщо це відповідь на інше або заряд ще невідомий.
pub fn battery(reply: &Frame) -> Option<u8> {
    let known = is_echo(&battery_request(), reply) && reply[3] != 0;
    known.then(|| reply[3].min(100))
}

fn index(key: u8) -> Option<u8> {
    layout().iter().find(|(k, _)| *k == key).map(|(_, i)| *i)
}

#[cfg(test)]
pub fn fn_index() -> u8 {
    index(FN_KEY).expect("Fn")
}

/// HID usage клавіші та її місце в блоках. Для кольорів і призначень воно на S75 Pro однакове.
pub fn layout() -> &'static [(u8, u8)] {
    #[derive(Deserialize)]
    struct File {
        keys: Vec<Key>,
    }
    #[derive(Deserialize)]
    struct Key {
        code: u8,
        index: u8,
    }
    static LAYOUT: OnceLock<Vec<(u8, u8)>> = OnceLock::new();
    LAYOUT.get_or_init(|| {
        let file: File = serde_json::from_str(include_str!("../../../layouts/aula-s75-pro.json"))
            .expect("built-in layout");
        file.keys.iter().map(|k| (k.code, k.index)).collect()
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    pub fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Записано драйвером AULA Toolkit: `scripts/aula-fixtures.mjs`.
    pub fn toolkit() -> Value {
        serde_json::from_str(include_str!("../tests/toolkit.json")).unwrap()
    }

    /// Приклад і пакети, які для нього надсилає AULA Toolkit.
    pub fn cases<T: DeserializeOwned>(name: &str) -> Vec<(T, Vec<String>)> {
        let all = toolkit()[name].as_array().unwrap().clone();
        assert!(!all.is_empty());
        all.into_iter()
            .map(|c| {
                (
                    serde_json::from_value(c["input"].clone()).unwrap(),
                    serde_json::from_value(c["packets"].clone()).unwrap(),
                )
            })
            .collect()
    }

    fn sent(sessions: &[Session]) -> Vec<String> {
        sessions
            .iter()
            .flat_map(Session::packets)
            .map(|p| hex(&p))
            .collect()
    }

    #[test]
    fn the_side_light_matches_the_toolkit() {
        for (on, packets) in cases::<bool>("side") {
            assert_eq!(sent(&[side(on)]), packets);
        }
        // Донглом джерела розходяться в байті довжини: беремо той, який 1.10 вже приймає для ефекту.
        assert_eq!(side(false).frames()[0][..4], [0x05, 16, 0, 0x24]);
        let stored = effect(&cases::<Lighting>("effects")[0].0)[0].data[0];
        assert_eq!(put_back(&stored).unwrap().data, [stored]);
        for none in [[0; 64], [0xFF; 64], side(true).data[0]] {
            assert_eq!(put_back(&none), None);
        }
    }

    /// Записане драйвером AULA читається назад тим самим.
    #[test]
    fn stored_blocks_read_back_as_written() {
        for (l, _) in cases::<Lighting>("effects") {
            assert_eq!(stored_light(&effect(&l)[0].data[0]), Glowing::Effect(l));
        }
        for (p, _) in cases::<Paint>("paints") {
            let sessions = paint(&p).unwrap();
            let light = stored_light(&sessions[0].data[0]);
            assert_eq!(light, Glowing::Paint(p.brightness));
            let mut lit = p.colors.clone();
            lit.retain(|c| c.color != [0; 3]);
            lit.sort_by_key(|c| c.key);
            assert_eq!(stored_colors(&sessions[1].data.concat()), Some(lit));
        }
        for (name, write) in [("base", Write::BaseKeys), ("fn", Write::FnKeys)] {
            for (binds, _) in cases::<Vec<KeyBind>>(name) {
                let block = keys(write, &binds).unwrap()[0].data.concat();
                assert!(same_binds(&stored_binds(&block).unwrap(), &binds));
            }
        }
    }

    #[test]
    fn unknown_actions_keep_their_bytes() {
        let index = |key| usize::from(super::index(key).unwrap()) * 4;
        let mut block = [0xFF; BLOCK];
        block[BLOCK - 2..].copy_from_slice(&[0xAA, 0x55]);
        let odd = [
            [6, 1, 2, 3],
            [6, 1, 0, 1],
            [6, 100, 1, 1],
            [2, 0, 0, 0],
            [3, 0, 0, 0],
            [2, 1, 4, 9],
            [5, 9, 0, 0],
        ];
        for (key, raw) in (4..).zip(odd) {
            block[index(key)..][..4].copy_from_slice(&raw);
        }
        let binds = stored_binds(&block).unwrap();
        let raw: Vec<_> = binds.iter().map(|b| b.action).collect();
        assert_eq!(raw, odd.map(|raw| KeyAction::Other { raw }));
        let again = keys(Write::FnKeys, &binds).unwrap()[0].data.concat();
        for (key, raw) in (4..).zip(odd) {
            assert_eq!(again[index(key)..][..4], raw);
        }
        // Записане на Fn або поза клавішами шару зберегти нічим, тож і писати поверх не можна.
        let fn_cell = index(FN_KEY);
        let free = (0..BLOCK / 4 - 1)
            .find(|i| layout().iter().all(|(_, at)| usize::from(*at) != *i))
            .unwrap();
        for at in [fn_cell, free * 4] {
            let mut block = [0; BLOCK];
            block[at] = 2;
            block[BLOCK - 2..].copy_from_slice(&[0xAA, 0x55]);
            assert_eq!(stored_binds(&block), None);
        }
    }

    /// Один пакет загубився, замість останнього прийшов стертий: клавіші з'їхали б на 16 місць.
    #[test]
    fn a_shifted_layer_is_not_trusted() {
        let bind = KeyBind {
            key: 0x2C,
            action: KeyAction::Media { usage: 0xCD },
        };
        let good = keys(Write::FnKeys, &[bind]).unwrap()[0].data.concat();
        assert!(stored_binds(&good).is_some());
        for filler in [0, 0xFF] {
            let mut shifted = good[64..].to_vec();
            shifted.extend([filler; 64]);
            assert_eq!(stored_binds(&shifted), None);
        }
        let mut late = vec![0x04, 0xF0, 0, 0x01];
        late.resize(64, 0);
        late.extend(&good[..BLOCK - 64]);
        assert_eq!(stored_binds(&late), None);
        // Сума - точна або зі стертим пакетом, а не будь-яка між ними.
        let sum: u32 = good.iter().map(|b| u32::from(*b)).sum();
        // Третє число прочитано з клавіатури після запису через донгл: 52 стерті байти.
        let cases = [
            (0, true),
            (0x3FC0, true),
            (0x33CC, true),
            (255, false),
            (0x3FBF, false),
            (0x33CB, false),
        ];
        for (more, whole) in cases {
            let mut end = command(END, 0);
            end[3] = 1;
            end[4..8].copy_from_slice(&(sum + more).to_le_bytes());
            assert_eq!(is_whole(&good, &end, None), whole, "{more}");
        }
    }

    #[test]
    fn erased_memory_is_empty() {
        for blank in [0, 0xFF] {
            let block = [blank; BLOCK];
            assert_eq!(stored_binds(&block), Some(vec![]));
            assert_eq!(stored_colors(&block), Some(vec![]));
        }
        assert_eq!(stored_light(&[0xFF; 64]), Glowing::Nothing);
        let mut odd = [0; 64];
        odd[0] = 77;
        assert!(matches!(stored_light(&odd), Glowing::Odd([77, 0, ..])));
        assert_eq!(stored_binds(&[0; 64]), None);
    }

    #[test]
    fn effects_match_the_toolkit() {
        for (l, packets) in cases::<Lighting>("effects") {
            assert_eq!(sent(&effect(&l)), packets, "{l:?}");
        }
    }

    #[test]
    fn colors_match_the_toolkit() {
        for (p, packets) in cases::<Paint>("paints") {
            assert_eq!(sent(&paint(&p).unwrap()), packets, "{p:?}");
        }
    }

    #[test]
    fn keymaps_match_the_toolkit() {
        for (name, write) in [("base", Write::BaseKeys), ("fn", Write::FnKeys)] {
            for (binds, packets) in cases::<Vec<KeyBind>>(name) {
                assert_eq!(sent(&keys(write, &binds).unwrap()), packets, "{binds:?}");
            }
        }
    }

    #[test]
    fn options_and_the_clock_match_the_toolkit() {
        let ours = |o: &KeyboardOptions| options(o, None).unwrap();
        for (o, packets) in cases::<KeyboardOptions>("options") {
            assert_eq!(sent(&ours(&o)), packets, "{o:?}");
            assert_eq!(stored_options(&ours(&o)[0].data[0]), Some(o));
        }
        for (o, frames) in over_dongle::<KeyboardOptions>("options") {
            assert_eq!(framed(&ours(&o)), frames, "{o:?}");
        }
        for (time, packets) in cases::<[u8; 7]>("clock") {
            assert_eq!(sent(&clock(time)), packets, "{time:?}");
        }
        for (time, frames) in over_dongle::<[u8; 7]>("clock") {
            assert_eq!(framed(&clock(time)), frames, "{time:?}");
        }
    }

    #[test]
    fn only_its_own_answer_confirms_a_chunk() {
        assert!(is_chunk_saved(&[0x01, 0x5A, 0x02, 0, 0]));
        for other in [&[][..], &[0x01], &[0x01, 0x5A, 0x03], &[0, 0, 0, 0]] {
            assert!(!is_chunk_saved(other));
        }
    }

    #[test]
    fn live_frames_match_the_toolkit() {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../tests/toolkit.json")).unwrap();
        // Той самий вигаданий кадр, що й у скрипті: колір залежить від місця клавіші.
        let mut frame = crate::live::dark();
        for (i, c) in frame.iter_mut().enumerate() {
            c.color = [i as u8, 255 - i as u8, 7];
        }
        let ours: Vec<String> = live(&frame).unwrap().iter().map(|p| hex(p)).collect();
        let theirs: Vec<String> = serde_json::from_value(all["live"].clone()).unwrap();
        // Команда, кадр, кінець.
        assert_eq!(theirs[0], hex(&command(LIVE, LIVE_PACKETS)));
        assert_eq!(theirs[1..9], ours);
        assert_eq!(theirs[9], hex(&command(END, 0)));
        assert_eq!(theirs.len(), 10);
    }

    #[test]
    fn the_screen_matches_the_toolkit() {
        #[derive(serde::Deserialize)]
        struct Case {
            delays: Vec<u16>,
            header: String,
            size: usize,
            head: String,
            sum: u32,
            chunks: usize,
        }
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../tests/toolkit.json")).unwrap();
        let cases: Vec<Case> = serde_json::from_value(all["screen"].clone()).unwrap();
        assert_eq!(cases.len(), 3);
        for c in cases {
            let size = c.delays.len() * hub_core::screen::FRAME;
            // Той самий вигаданий малюнок, що й у скрипті.
            let pixels = (0..size).map(|i| (i % 251) as u8).collect();
            let picture = Picture {
                delays: c.delays,
                pixels: std::sync::Arc::new(pixels),
            };
            let image = screen_image(&picture).unwrap();
            assert_eq!((image.len(), image.len() / CHUNK), (c.size, c.chunks));
            assert_eq!(hex(&screen_header(&image)), c.header);
            assert_eq!(hex(&image[..512]), c.head);
            let sum = image
                .iter()
                .fold(0u32, |s, b| s.wrapping_mul(31).wrapping_add(u32::from(*b)));
            assert_eq!(sum, c.sum);
            // Заводські картинки починаються там, де закінчується пам'ять на 16 МБ.
            assert!(0x75_0000 + image.len() <= 0x100_0000);
        }
    }

    #[test]
    fn unknown_option_bytes_are_kept() {
        let mut raw = [0; 64];
        raw[..9].copy_from_slice(&[0, 1, 1, 0, 0, 1, 2, 7, 4]);
        raw[62..].copy_from_slice(&[0xAA, 0x55]);
        let read = stored_options(&raw).unwrap();
        // Заборонено щось одне, а що саме, джерела кажуть по-різному.
        assert_eq!((read.lock_windows, read.sleep, read.response), (None, 2, 4));
        assert!(options(&read, Some(&raw)).is_err());
        let wanted = KeyboardOptions {
            lock_windows: Some(false),
            ..read
        };
        let sent = options(&wanted, Some(&raw)).unwrap()[0].data[0];
        raw[2] = 0;
        assert_eq!(sent, raw);
        raw[3] = 9;
        assert_eq!(stored_options(&raw), None);
        assert_eq!(stored_options(&[0xFF; 64]).unwrap().sleep, 0xFF);
    }

    /// Після кінця запису AULA Toolkit зупиняється, а ми ще вертаємо власні призначення.
    #[test]
    fn macros_match_the_toolkit_and_read_back() {
        for (all, packets) in cases::<Vec<Macro>>("macros") {
            let sessions = macros(&all).unwrap();
            let mut ours = sent(&sessions);
            assert_eq!(ours.pop(), Some(hex(&command(BEGIN, 0))));
            assert_eq!(ours, packets, "{all:?}");
            assert!(ours.len() <= 3 + MACRO_PACKETS);
            let mut memory = sessions[0].data.concat();
            memory.resize(MACRO_PACKETS * 64, 0xFF);
            let steps: Vec<_> = all.iter().map(|m| m.steps.clone()).collect();
            assert_eq!(stored_macros(&memory), Some(steps));
        }
        let mut tried = 0;
        for (all, frames) in over_dongle::<Vec<Macro>>("macros") {
            let sessions = macros(&all).unwrap();
            if sessions[0].fits_radio() {
                tried += 1;
                assert_eq!(framed(&sessions), frames, "{all:?}");
            } else {
                assert!(frames.len() > 36);
            }
        }
        assert_eq!(tried, 5);
    }

    #[test]
    fn repeats_are_unrolled_and_the_fn_layer_stays_out_of_reach() {
        let steps = vec![MacroStep::Down { key: 4 }, MacroStep::Up { key: 4 }];
        let of = |repeat| Macro {
            name: "x".into(),
            steps: steps.clone(),
            repeat,
        };
        let memory = macros(&[of(3)]).unwrap()[0].data.concat();
        assert_eq!(stored_macros(&memory).unwrap()[0], steps.repeat(3));
        // 325 повторів по два кроки - рівно 48 пакетів, далі вже чужа пам'ять.
        assert_eq!(macros(&[of(325)]).unwrap()[0].data.len(), MACRO_PACKETS);
        assert_eq!(macros(&[of(326)]), Err(ErrorCode::Invalid));
        assert_eq!(macros(&vec![of(1); 101]), Err(ErrorCode::Invalid));
    }

    #[test]
    fn a_strange_macro_table_is_not_trusted() {
        let one = Macro {
            name: String::new(),
            steps: vec![MacroStep::Other { raw: [1, 2, 3, 4] }; 5],
            repeat: 1,
        };
        let good = macros(&[one.clone(), one.clone()]).unwrap()[0]
            .data
            .concat();
        // Невідомий крок лишається сирим і читається назад тим самим.
        assert_eq!(stored_macros(&good).unwrap()[1], one.steps);
        for blank in [0, 0xFF] {
            assert_eq!(stored_macros(&[blank; 48 * 64]), Some(vec![]));
        }
        // Зсув таблиці, ненульове поле, задовгий макрос, дірка між макросами.
        for (at, value) in [(0, 0x91), (2, 1), (400, 0xFF), (402, 1), (4, 0xAD)] {
            let mut bad = good.clone();
            bad[at] = value;
            assert_eq!(stored_macros(&bad), None, "{at}");
        }
        assert_eq!(stored_macros(&good[64..]), None);
    }

    /// Кадри донгла для тих самих прикладів.
    fn over_dongle<T: DeserializeOwned>(name: &str) -> Vec<(T, Vec<String>)> {
        let all = toolkit()[name].as_array().unwrap().clone();
        let get = |c: &Value| {
            (
                serde_json::from_value(c["input"].clone()).unwrap(),
                serde_json::from_value(c["frames"].clone()).unwrap(),
            )
        };
        all.iter().map(get).collect()
    }

    fn framed(sessions: &[Session]) -> Vec<String> {
        let frames = sessions.iter().flat_map(Session::frames);
        frames.map(|f| hex(&f)).collect()
    }

    #[test]
    fn dongle_frames_match_the_toolkit() {
        for (l, frames) in over_dongle::<Lighting>("effects") {
            assert_eq!(framed(&effect(&l)), frames, "{l:?}");
        }
        for (p, frames) in over_dongle::<Paint>("paints") {
            assert_eq!(framed(&paint(&p).unwrap()), frames, "{p:?}");
        }
        for (name, write) in [("base", Write::BaseKeys), ("fn", Write::FnKeys)] {
            for (binds, frames) in over_dongle::<Vec<KeyBind>>(name) {
                assert_eq!(framed(&keys(write, &binds).unwrap()), frames, "{binds:?}");
            }
        }
    }

    /// Номер понад 20 стер би в клавіатурі чужу сторінку пам'яті.
    #[test]
    fn dongle_frames_stay_inside_their_page() {
        for write in [Write::Colors, Write::BaseKeys, Write::FnKeys] {
            let frames = block(write, &[(143 - 1, [9; 4])]).frames();
            let numbers: Vec<u8> = frames.iter().map(|f| f[2]).collect();
            assert_eq!(numbers, (0..=20).collect::<Vec<u8>>());
            assert_eq!(
                (frames[20][1], &frames[20][15..19]),
                (16, &[0, 0, 0xAA, 0x55][..])
            );
        }
    }

    #[test]
    fn only_this_keyboard_is_recognised() {
        let mut reply = info_request();
        assert_eq!(
            (hex(&reply), info(&reply)),
            (format!("02{}02", "00".repeat(30)), None)
        );
        // Мітка, VID, PID, прошивка: `PROTOCOL.md`, команда 02.
        reply[3..13].copy_from_slice(&[0x40, 0x30, 0, 0, 0x45, 0x0C, 0x0A, 0x80, 0x10, 0x01]);
        assert_eq!(info(&reply), Some(0x0110));
        reply[9] = 0x0B;
        assert_eq!(info(&reply), None);
    }

    #[test]
    fn reads_match_the_toolkit() {
        let toolkit = toolkit();
        assert_eq!(hex(&command(READ_COLORS, 9)), toolkit["readColors"]);
        assert_eq!(hex(&command(END, 0)), toolkit["end"]);
        assert_eq!(hex(&battery_request()), toolkit["battery"]);
    }

    #[test]
    fn layout_matches_the_toolkit() {
        let theirs: Vec<[u8; 3]> = serde_json::from_value(toolkit()["layout"].clone()).unwrap();
        let ours: Vec<[u8; 3]> = layout().iter().map(|&(k, i)| [k, i, i]).collect();
        assert_eq!(ours, theirs);
        assert_eq!(ours.len(), 80);
    }

    #[test]
    fn fn_and_unknown_keys_are_never_written() {
        let bind = |key| KeyBind {
            key,
            action: KeyAction::Disabled,
        };
        for key in [FN_KEY, 0x00, 0x46] {
            assert_eq!(
                keys(Write::FnKeys, &[bind(4), bind(key)]),
                Err(ErrorCode::Invalid)
            );
        }
    }

    #[test]
    fn colors_come_back_from_a_block() {
        let (p, _) = cases::<Paint>("paints").pop().unwrap();
        let sessions = paint(&p).unwrap();
        let mut block: [u8; BLOCK] = sessions[1].data.concat().try_into().unwrap();
        assert_eq!(colors(&block), Some(p.colors));
        assert_eq!(colors(&[0; BLOCK]), None);
        // Частина клавіш без кольору й без номера.
        let mut partial = [0; BLOCK];
        let (key, index) = layout()[1];
        let at = usize::from(index) * 4;
        partial[at..at + 4].copy_from_slice(&[index, 1, 2, 3]);
        let read = colors(&partial).unwrap();
        let lit: Vec<_> = read.iter().filter(|c| c.color != [0; 3]).collect();
        assert_eq!((read.len(), lit.len(), lit[0].key), (80, 1, key));
        block.rotate_right(4);
        assert_eq!(colors(&block), None);
    }

    #[test]
    fn battery_from_a_reply() {
        let mut reply = battery_request();
        assert_eq!(battery(&reply), None);
        reply[3] = 73;
        assert_eq!(battery(&reply), Some(73));
        reply[3] = 130;
        assert_eq!(battery(&reply), Some(100));
        reply[0] = 0x05;
        assert_eq!(battery(&reply), None);
    }
}
