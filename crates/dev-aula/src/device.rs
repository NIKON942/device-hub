//! Порядок обміну з клавіатурою: що й коли надсилати, коли зупинитися.

use crate::copy::Copy;
use crate::live;
use crate::protocol::{
    self, BLOCK, END, Frame, Glowing, Packet, READ_COLORS, Session, Stored, Write,
};
use crate::{CABLE, DONGLES};
use hub_core::bluetooth::Nearby;
use hub_core::journal::{Access, Journal};
use hub_core::live::Frame as Lights;
use hub_core::worker::{Device, Written};
use hub_core::{
    Cell, Change, Connection, Details, DeviceId, ErrorCode, Glow, KeyAction, KeyBind, KeyColor,
    KeyboardDetails, KeyboardOptions, Layer, Lighting, Macro, MacroStep, Paint, Part, Picture,
    Reading, WriteKind,
};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usb {
    pub id: (u16, u16),
    /// REV із Windows, двійково-десяткове: `0x0110` - прошивка 1.10.
    pub release: u16,
}

pub trait Cable {
    fn send(&mut self, packet: &Packet) -> Result<(), ErrorCode>;
    fn receive(&mut self) -> Result<Packet, ErrorCode>;
}

pub trait Port: Send {
    /// Усі пристрої USB. Клавіатурі нічого не надсилається.
    fn list(&self) -> Result<Vec<Usb>, ErrorCode>;
    /// Чи запущено програму, що говорить із клавіатурою. Наша команда посеред її запису могла б
    /// завершити його раніше часу, тому тоді мовчимо зовсім.
    fn is_taken(&self) -> bool;
    fn cable(&self) -> Result<Box<dyn Cable + Send>, ErrorCode>;
    /// Окремий канал екрана: лише кабель. Відкриття нічого не надсилає.
    fn screen(&self) -> Result<Box<dyn Screen>, ErrorCode>;
    /// Канал донгла, на якому клавіатура відповіла на цей запит читання, і сама відповідь.
    /// `None` - не відповіла.
    fn radio(&self, request: &Frame) -> Result<Option<Answered>, ErrorCode>;
    /// Клавіатура під'єднана через Bluetooth. Каже це Windows, самій клавіатурі нічого не йде.
    fn bluetooth(&self) -> Option<Nearby>;
}

/// Канал, яким картинка йде на екран.
pub trait Screen {
    /// Надсилає шматок і чекає, доки клавіатура його збереже. Повертає її підтвердження.
    fn send(&mut self, chunk: &[u8]) -> Result<Vec<u8>, ErrorCode>;
}

/// Відкритий канал донгла й перша відповідь на ньому.
pub type Answered = (Box<dyn Radio>, Frame);

pub trait Radio {
    /// Надсилає кадр один раз. `None` - клавіатура його не підтвердила.
    fn ask(&mut self, frame: &Frame) -> Result<Option<Frame>, ErrorCode>;
}

/// Паузи, без яких клавіатура губить пакети (`aula04Driver.ts`).
#[derive(Clone, Copy)]
pub struct Pace {
    /// Перед кожним пакетом запису й перед читанням відповіді.
    write: Duration,
    read: Duration,
    block: Duration,
    /// Доки нові кольори з'являться на клавішах.
    settle: Duration,
    /// Між кадрами донгла й після зміни режиму (`aula04Driver.ts`, `aula_s75pro.py`).
    frame: Duration,
    mode: Duration,
    /// Через стільки тиші клавіатура сама кидає обірваний запис екрана: 2 секунди (розбір 1.03).
    abandon: Duration,
    /// Довкола відповідей живої підсвітки, між її пакетами й перед повтором.
    live: Duration,
    packet: Duration,
    busy: Duration,
    /// Скільки після живого кадру не писати в пам'ять. Команди запису стирають сторінку одразу, а
    /// позначка живого режиму (лічильник `0x32` у розборі 1.03, одиниці невідомі) могла б відвести
    /// їхні дані в кольори. Беремо найдовше можливе, із запасом.
    lit: Duration,
}

impl Pace {
    pub const REAL: Pace = Pace {
        write: Duration::from_millis(35),
        read: Duration::from_millis(10),
        block: Duration::from_millis(2),
        settle: Duration::from_millis(300),
        frame: Duration::from_millis(2),
        mode: Duration::from_millis(50),
        abandon: Duration::from_millis(2200),
        live: Duration::from_millis(5),
        packet: Duration::from_millis(2),
        busy: Duration::from_millis(20),
        lit: Duration::from_millis(5200),
    };
    /// Без пауз, крім тих, які тест вимірює.
    #[cfg(test)]
    pub const TIMED: Pace = Pace {
        abandon: Duration::from_millis(60),
        lit: Duration::from_millis(120),
        ..Pace::NONE
    };
    pub const NONE: Pace = Pace {
        write: Duration::ZERO,
        read: Duration::ZERO,
        block: Duration::ZERO,
        settle: Duration::ZERO,
        frame: Duration::ZERO,
        mode: Duration::ZERO,
        abandon: Duration::ZERO,
        live: Duration::ZERO,
        packet: Duration::ZERO,
        busy: Duration::ZERO,
        lit: Duration::ZERO,
    };
}

/// Скільки разів надіслати керівну команду, доки клавіатура каже "зайнята": сама команда й два
/// повтори (CLAUDE.md, правило 5). Пакети даних не повторюємо ніколи.
const TRIES: u8 = 3;
const ACCEPTED: u8 = 0x01;
const BUSY: u8 = 0xFF;
/// За меншої яскравості клавіатура може віддавати вже притемнені кольори.
const FULL: u8 = hub_core::change::LIGHT_MAX;
/// Ефект "Статичний".
const STATIC: u8 = 1;

pub struct Keyboard {
    port: Box<dyn Port>,
    journal: Journal,
    /// Цю клавіатуру вже бачили через кабель.
    seen: bool,
    copy: Copy,
    pace: Pace,
    /// Кольори, прочитані після під'єднання кабелю або на прохання власника.
    shown: Vec<KeyColor>,
    /// Тоді ж підсвітка була не такою, як записано.
    elsewhere: bool,
    /// Пам'ять прочитано після під'єднання кабелю.
    fresh: bool,
    /// Власник просить прочитати наново те, що вже відомо.
    again: bool,
    /// Скільки разів після під'єднання ще спробувати прочитати макроси.
    macro_tries: u8,
    /// Те саме для параметрів.
    option_tries: u8,
    /// Через кабель нічого не надсилати.
    quiet: bool,
    /// Прошивка, про яку клавіатура сказала через донгл. Питаємо раз на під'єднання.
    radio_firmware: Option<Option<u16>>,
    /// Як клавіатура була під'єднана під час останнього читання.
    connection: Option<Connection>,
    /// Скільки відсотків картинки вже на екрані. `None` - нічого не записується.
    progress: Box<dyn Fn(Option<u8>) + Send>,
    /// Канал, яким ідуть кадри живої підсвітки: відкривати його щоразу надто довго.
    stream: Option<Box<dyn Cable + Send>>,
    /// Коли востаннє перевіряли, чи клавіатуру не взяла інша програма.
    looked: Option<Instant>,
    /// Коли надіслано останній живий кадр.
    lit: Option<Instant>,
    /// Той самий кадр: поки він свіжий, клавіші світять ним, і питати клавіатуру не треба.
    lights: Lights,
    /// Коли кадр обірвався: доти, доки клавіатура його не забуде, їй нічого не надсилаємо.
    stray: Option<Instant>,
    /// Скільки разів поспіль на кадр відповіли "зайнята".
    refused: u32,
}

/// Чому запис не вдався і чи встигла клавіатура почати його.
struct Failure {
    error: ErrorCode,
    started: bool,
}

impl Keyboard {
    pub(crate) fn new(
        port: Box<dyn Port>,
        journal: Journal,
        seen: bool,
        copy: Copy,
        pace: Pace,
    ) -> Self {
        Self {
            port,
            journal,
            seen,
            copy,
            pace,
            shown: vec![],
            elsewhere: false,
            fresh: false,
            again: false,
            macro_tries: 0,
            option_tries: 0,
            quiet: false,
            radio_firmware: None,
            connection: None,
            progress: Box::new(|_| {}),
            stream: None,
            looked: None,
            lit: None,
            lights: vec![],
            stray: None,
            refused: 0,
        }
    }

    pub fn on_progress(mut self, tell: impl Fn(Option<u8>) + Send + 'static) -> Self {
        self.progress = Box::new(tell);
        self
    }

    /// Обірвані записи, після яких читати не можна. Екрана це не стосується: його запис клавіатура
    /// кидає сама, а в пам'яті налаштувань він нічого не лишає.
    fn is_broken(&self) -> bool {
        breaks(&self.copy.now)
    }

    /// Поки кабелю немає, клавіатуру могли змінити деінде: після нього прочитаємо знову.
    fn unplugged(&mut self) {
        self.shown.clear();
        self.elsewhere = false;
        self.fresh = false;
        self.again = false;
    }

    /// Для діагностики: Device Hub може працювати поруч, а черга команд діє лише всередині однієї
    /// програми. Тому через кабель така клавіатура мовчить, а копії не змінює.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    fn log(&self, access: Access, bytes: &[u8]) {
        self.journal.add(DeviceId::S75, access, bytes);
    }

    fn details(&self) -> Details {
        Details::Keyboard(KeyboardDetails {
            confirmed: self.seen,
            shown: self.shown.clone(),
            elsewhere: self.elsewhere,
            ..self.copy.now.clone()
        })
    }

    /// Керівна команда та її відповідь.
    fn ask(
        &self,
        cable: &mut dyn Cable,
        packet: &Packet,
        access: Access,
        pause: Duration,
    ) -> Result<Packet, ErrorCode> {
        sleep(pause);
        self.log(access, packet);
        cable.send(packet)?;
        sleep(pause);
        let reply = cable.receive()?;
        self.log(Access::Reply, &reply);
        Ok(reply)
    }

    /// Кольори, які клавіші показують зараз. Під час ефекту це один його кадр.
    fn read_colors(&self) -> Result<Vec<KeyColor>, ErrorCode> {
        let mut cable = self.port.cable()?;
        self.colors_from(cable.as_mut(), self.pace.read, true)
    }

    /// `noted` - записати обмін у журнал. Живий вигляд читає щомиті й витіснив би з нього решту.
    fn colors_from(
        &self,
        cable: &mut dyn Cable,
        pause: Duration,
        noted: bool,
    ) -> Result<Vec<KeyColor>, ErrorCode> {
        let block = self.lamps_from(cable, pause, noted)?;
        protocol::colors(&block).ok_or(ErrorCode::BadReply)
    }

    /// Відповідь про всі світлодіоди як є, разом із тими, що не під клавішами. Лише для діагностики.
    pub fn lamps(&self) -> Result<[u8; BLOCK], ErrorCode> {
        if self.port.is_taken() || self.is_broken() {
            return Err(ErrorCode::Conflict);
        }
        let mut cable = self.port.cable()?;
        let block = self.lamps_from(cable.as_mut(), self.pace.read, true)?;
        // Зсунутий блок назвав би чужі номери.
        protocol::colors(&block).ok_or(ErrorCode::BadReply)?;
        Ok(block)
    }

    fn lamps_from(
        &self,
        cable: &mut dyn Cable,
        pause: Duration,
        noted: bool,
    ) -> Result<[u8; BLOCK], ErrorCode> {
        let ask = |cable: &mut dyn Cable, packet: &Packet| {
            if noted {
                return self.ask(cable, packet, Access::Read, pause);
            }
            cable.send(packet)?;
            sleep(pause);
            cable.receive()
        };
        let request = protocol::command(READ_COLORS, (BLOCK / 64) as u8);
        let reply = ask(cable, &request)?;
        let mut block = [0; BLOCK];
        let mut result = if (reply[1], reply[3]) == (READ_COLORS, ACCEPTED) {
            Ok(())
        } else {
            Err(ErrorCode::BadReply)
        };
        if result.is_ok() {
            for part in block.as_chunks_mut::<64>().0 {
                sleep(self.pace.block);
                match cable.receive() {
                    Ok(packet) => *part = packet,
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            if noted {
                self.log(Access::Reply, &block);
            }
        }
        // Читання завжди закриваємо, навіть невдале: так робить і драйвер AULA.
        let end = ask(cable, &protocol::command(END, 0));
        result.and(end)?;
        Ok(block)
    }

    /// Читає збережене в пам'яті клавіатури. Лише через кабель і лише команди з `Stored`.
    pub fn stored(&self, what: Stored) -> Result<Vec<u8>, ErrorCode> {
        if self.port.is_taken() || self.is_broken() {
            return Err(ErrorCode::Conflict);
        }
        self.recall_block(what)
    }

    /// Те саме без перевірки на обірваний запис: одразу після свого, повністю закритого.
    fn recall_block(&self, what: Stored) -> Result<Vec<u8>, ErrorCode> {
        // До суми макросів клавіатура додає початок шару Fn, тож без нього її не звірити.
        let next = match what {
            Stored::Macros => self.recall_block(Stored::FnKeys)?.first_chunk().copied(),
            _ => None,
        };
        let mut cable = self.port.cable()?;
        let pause = self.pace.write;
        let request = protocol::command(what as u8, what.count());
        let mut first = self.ask(cable.as_mut(), &request, Access::Read, pause)?;
        // Одразу після запису клавіатура ще може бути зайнята.
        for _ in 1..TRIES {
            if first[..2] != request[..2] || first[3] != BUSY {
                break;
            }
            first = self.ask(cable.as_mut(), &request, Access::Read, pause)?;
        }
        let echo = first[..2] == request[..2];
        if echo && first[3] != ACCEPTED {
            // Клавіатура команди не прийняла, тож і закривати нічого.
            let refused = first[3] == BUSY;
            return Err(if refused {
                ErrorCode::NotSupported
            } else {
                ErrorCode::BadReply
            });
        }
        // Відкриття каналу вже прочитало один звіт, тому прошивка 1.03 пропускає підтвердження й
        // одразу віддає дані (`FIRMWARE_AUDIT`, розділ 2.5).
        let mut block = if echo { vec![] } else { first.to_vec() };
        let mut result = Ok(());
        while block.len() < usize::from(what.count()) * 64 {
            sleep(pause);
            match cable.receive() {
                Ok(packet) => block.extend(packet),
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.log(Access::Reply, &block);
        let end = protocol::command(END, 0);
        let end = self.ask(cable.as_mut(), &end, Access::Read, pause);
        result?;
        if protocol::is_whole(&block, &end?, next.as_ref()) {
            Ok(block)
        } else {
            Err(ErrorCode::BadReply)
        }
    }

    fn radio(&self, request: &Frame) -> Result<Answered, ErrorCode> {
        self.log(Access::Read, request);
        let (radio, reply) = self.port.radio(request)?.ok_or(ErrorCode::Asleep)?;
        self.log(Access::Reply, &reply);
        Ok((radio, reply))
    }

    fn read_battery(&mut self) -> Result<u8, ErrorCode> {
        let (_, reply) = self.radio(&protocol::battery_request())?;
        let percent = protocol::battery(&reply).ok_or(ErrorCode::BadReply)?;
        if self.radio_firmware.is_none() {
            // Дрібниця для сторінки "Про пристрій", тож без неї теж добре.
            let known = self.radio(&protocol::info_request()).ok();
            self.radio_firmware = Some(known.and_then(|(_, reply)| protocol::info(&reply)));
        }
        Ok(percent)
    }

    /// Канал для запису. Такий самий донгл мають інші клавіатури, тож щоразу питаємо, чи це S75 Pro.
    fn own_radio(&self) -> Result<Box<dyn Radio>, ErrorCode> {
        let (radio, reply) = self.radio(&protocol::info_request())?;
        protocol::info(&reply).ok_or(ErrorCode::NeedCable)?;
        Ok(radio)
    }

    /// Кожен кадр одразу пише в пам'ять і має бути підтверджений. Без підтвердження далі не йдемо й
    /// нічого не повторюємо.
    fn send_radio(&self, radio: &mut dyn Radio, sessions: &[Session]) -> Result<(), Failure> {
        let mut left: usize = sessions.iter().map(|s| s.frames().len()).sum();
        // Навіть невдале надсилання могло дійти: Windows інколи віддає помилку вже після передачі.
        let started = true;
        for session in sessions {
            for frame in session.frames() {
                self.log(Access::Write, &frame);
                let reply = radio
                    .ask(&frame)
                    .map_err(|error| Failure { error, started })?;
                left -= 1;
                let Some(reply) = reply else {
                    // Останній кадр надіслано, загубитися могла й сама відповідь.
                    let error = if left == 0 {
                        ErrorCode::Unconfirmed
                    } else {
                        ErrorCode::Asleep
                    };
                    return Err(Failure { error, started });
                };
                self.log(Access::Reply, &reply);
                sleep(match session.write {
                    Write::Light => self.pace.mode,
                    _ => self.pace.frame,
                });
            }
        }
        Ok(())
    }

    /// Команда запису з повтором, доки клавіатура зайнята.
    fn order(&self, cable: &mut dyn Cable, packet: &Packet) -> Result<(), ErrorCode> {
        for _ in 0..TRIES {
            let reply = self.ask(cable, packet, Access::Write, self.pace.write)?;
            match reply[3] {
                ACCEPTED if reply[1] == packet[1] => return Ok(()),
                BUSY => {}
                _ => return Err(ErrorCode::BadReply),
            }
        }
        Err(ErrorCode::Refused)
    }

    fn run(&self, cable: &mut dyn Cable, session: &Session) -> Result<(), Failure> {
        let (begin, header, data, end, last) = session.parts();
        let failed = |started| move |error| Failure { error, started };
        // Відмова на початку нічого не змінює, а втрачена відповідь може означати, що запис почато.
        self.order(cable, &begin).map_err(|error| Failure {
            error,
            started: error != ErrorCode::Refused,
        })?;
        self.order(cable, &header).map_err(failed(true))?;
        for packet in data {
            sleep(self.pace.write);
            self.log(Access::Write, packet);
            // Після збою не надсилаємо нічого, навіть "кінець": він зберіг би половину даних.
            cable.send(packet).map_err(failed(true))?;
        }
        // Бокова підсвітка не пише даних, але її збереження триває довше (`aula_s75pro.py`).
        sleep(if session.is_side() {
            self.pace.settle
        } else {
            self.pace.write
        });
        // За джерелами клавіатура інколи відповідає тут "зайнята", хоча дані зберегла. Тому запис
        // доводимо до кінця, але підтвердженим такий не вважаємо.
        let ended = self.order(cable, &end);
        if !matches!(ended, Ok(()) | Err(ErrorCode::Refused)) {
            return ended.map_err(failed(true));
        }
        // Після макросів остання команда вертає власні призначення, тож її теж домагаємося.
        let applied = match last {
            None => Ok(()),
            Some(last) if session.write == Write::Macros => self.order(cable, &last),
            Some(last) => self
                .ask(cable, &last, Access::Write, self.pace.write)
                .map(drop),
        };
        if !matches!(applied, Ok(()) | Err(ErrorCode::Refused)) {
            return applied.map_err(failed(true));
        }
        if session.is_side() {
            // Далі повертаємо стертий ефект: зайнята клавіатура відмовила б.
            sleep(self.pace.settle);
        }
        ended
            .and(applied)
            .map_err(|_| failed(true)(ErrorCode::Unconfirmed))
    }

    fn send(&self, sessions: &[Session]) -> Result<(), Failure> {
        let mut cable = self.port.cable().map_err(|error| Failure {
            error,
            started: false,
        })?;
        let mut unclear = None;
        for (i, session) in sessions.iter().enumerate() {
            match self.run(cable.as_mut(), session) {
                Ok(()) => {}
                // Сеанс закрито повністю: без наступного режим лишився б без своїх кольорів.
                Err(f) if f.error == ErrorCode::Unconfirmed => unclear = Some(f),
                Err(f) => {
                    return Err(Failure {
                        started: f.started || i > 0,
                        ..f
                    });
                }
            }
        }
        unclear.map_or(Ok(()), Err)
    }

    /// Як клавіатура під'єднана саме зараз.
    fn now(&self) -> Result<Connection, ErrorCode> {
        let all = self.port.list()?;
        if all.iter().any(|d| d.id == CABLE) {
            Ok(Connection::Cable)
        } else if self.port.bluetooth().is_some() {
            Ok(Connection::Bluetooth)
        } else if all.iter().any(|d| DONGLES.contains(&d.id)) {
            Ok(Connection::Dongle)
        } else {
            Err(ErrorCode::NotFound)
        }
    }

    /// Читає з пам'яті те, чого торкнеться запис. Решта копії лишається.
    fn recall(&self, kinds: &[WriteKind]) -> Result<KeyboardDetails, ErrorCode> {
        let mut now = self.copy.now.clone();
        let light = |now: &mut KeyboardDetails| -> Result<_, ErrorCode> {
            let block = self.recall_block(Stored::Light)?;
            let light = protocol::stored_light(block.first_chunk().ok_or(ErrorCode::BadReply)?);
            now.odd_light = None;
            now.glow = match light {
                Glowing::Effect(l) => {
                    now.effect = Some(l);
                    Some(Glow::Effect)
                }
                Glowing::Paint(_) => Some(Glow::Paint),
                Glowing::Nothing => None,
                Glowing::Odd(raw) => {
                    now.odd_light = Some(raw.to_vec());
                    None
                }
            };
            Ok(light)
        };
        for kind in kinds {
            match kind {
                WriteKind::KeyboardLight => {
                    light(&mut now)?;
                }
                WriteKind::KeyboardPaint => {
                    let light = light(&mut now)?;
                    let colors = protocol::stored_colors(&self.recall_block(Stored::Colors)?);
                    let known = now.paint.take();
                    now.paint = colors.map(|colors| Paint {
                        brightness: match (light, &known) {
                            (Glowing::Paint(brightness), _) => brightness,
                            (_, Some(known)) => known.brightness,
                            _ => FULL,
                        },
                        colors: match known {
                            Some(known) if same_colors(&known.colors, &colors) => known.colors,
                            _ => colors,
                        },
                    });
                }
                WriteKind::KeyboardBase | WriteKind::KeyboardFn => {
                    let (slot, what) = if *kind == WriteKind::KeyboardFn {
                        (&mut now.fn_layer, Stored::FnKeys)
                    } else {
                        (&mut now.base, Stored::BaseKeys)
                    };
                    let binds = protocol::stored_binds(&self.recall_block(what)?);
                    // Той самий шар лишаємо в тому вигляді, в якому його обрав власник.
                    let same = |b: &Vec<KeyBind>| {
                        slot.as_ref()
                            .is_some_and(|known| protocol::same_binds(known, b))
                    };
                    if !binds.as_ref().is_some_and(same) {
                        *slot = binds;
                    }
                }
                WriteKind::KeyboardMacros => {
                    let slots = protocol::stored_macros(&self.recall_block(Stored::Macros)?);
                    now.macros = slots.map(|s| named(s, &self.copy.named));
                }
                WriteKind::KeyboardOptions => {
                    let block = self.recall_block(Stored::Settings)?;
                    let raw = block.first_chunk().ok_or(ErrorCode::BadReply)?;
                    now.options = protocol::stored_options(raw);
                    now.options_raw = Some(raw[..protocol::OPTIONS].to_vec());
                }
                _ => {}
            }
        }
        Ok(now)
    }

    /// Вмикає або вимикає нижню й бокову підсвітку. Чи світить вона, прочитати не можна: є лише
    /// підтвердження команд.
    fn side(&mut self, on: bool) -> Result<Written, ErrorCode> {
        let connection = self.now()?;
        if self.connection.is_some_and(|c| c != connection) {
            return Err(ErrorCode::Moved);
        }
        if self.quiet || self.port.is_taken() {
            return Err(ErrorCode::Conflict);
        }
        match connection {
            Connection::Cable => self.side_by_cable(on)?,
            Connection::Bluetooth => return Err(ErrorCode::OverBluetooth),
            Connection::Dongle if !self.seen => return Err(ErrorCode::NeedCable),
            // За розбором через донгл прошивка збереженого ефекту не стирає.
            Connection::Dongle => {
                let mut radio = self.own_radio()?;
                // Доки не підтверджено, нічого певного сказати не можна.
                let unknown = KeyboardDetails {
                    side: None,
                    ..self.copy.now.clone()
                };
                self.copy.save(unknown).map_err(|_| ErrorCode::CopyFailed)?;
                self.send_radio(radio.as_mut(), &[protocol::side(on)])
                    .map_err(|f| f.error)?;
            }
        }
        let _ = self.copy.save(KeyboardDetails {
            side: Some(on),
            ..self.copy.now.clone()
        });
        Ok(Written {
            details: Some(self.details()),
            wrote: true,
        })
    }

    /// Кабелем ця команда стирає збережений ефект, нічого не записавши на його місце
    /// (`FIRMWARE_AUDIT`, розділ 4.5). Тому спершу читаємо його, а потім повертаємо ті самі байти.
    fn side_by_cable(&mut self, on: bool) -> Result<(), ErrorCode> {
        if self.is_broken() {
            return Err(ErrorCode::Unfinished);
        }
        let before = self.recall(&[WriteKind::KeyboardLight])?;
        let now = KeyboardDetails {
            side: None,
            ..before.clone()
        };
        let block = self.recall_block(Stored::Light)?;
        let light: Packet = *block.first_chunk().ok_or(ErrorCode::BadReply)?;
        // Обірветься - повторити треба саме те, чого клавіатура позбулася: ефект або власні кольори.
        let lost = if now.glow == Some(Glow::Paint) {
            WriteKind::KeyboardPaint
        } else {
            WriteKind::KeyboardLight
        };
        let mut marked = now.clone();
        marked.unsure.push(lost);
        self.copy.save(marked).map_err(|_| ErrorCode::CopyFailed)?;
        let back = protocol::put_back(&light);
        let sessions: Vec<_> = [Some(protocol::side(on)), back.clone()]
            .into_iter()
            .flatten()
            .collect();
        let sent = self.send(&sessions);
        let unclear = match sent {
            Ok(()) => false,
            Err(Failure { error, started }) => {
                if error != ErrorCode::Unconfirmed {
                    if started {
                        return Err(ErrorCode::Interrupted);
                    }
                    let _ = self.copy.save(before);
                    return Err(error);
                }
                true
            }
        };
        sleep(self.pace.settle);
        let read = (0..TRIES).find_map(|_| self.recall_block(Stored::Light).ok());
        match read {
            // Ефект міг і не повернутися: позначка лишається, доки його не запишуть знову.
            None if unclear => return Err(ErrorCode::Unconfirmed),
            Some(read) if back.is_some() && read != light => return Err(ErrorCode::Interrupted),
            _ => {}
        }
        self.fresh &= read.is_some();
        self.again |= read.is_none();
        // Разом зі збереженим ефектом клавіші тепер показують саме його.
        self.elsewhere &= back.is_none();
        self.copy.learn(now);
        if unclear || read.is_none() {
            return Err(ErrorCode::Unconfirmed);
        }
        Ok(())
    }

    /// Кольори клавіш цієї миті. Лише кабель, лише читання.
    fn glance_at(&mut self) -> Result<Vec<KeyColor>, ErrorCode> {
        const TAKEN: Duration = Duration::from_millis(500);
        /// Довше за найрідше нагадування живої підсвітки.
        const FRESH: Duration = Duration::from_secs(1);
        if self.connection != Some(Connection::Cable) {
            return Err(ErrorCode::OnlyCable);
        }
        // Читання закінчується командою "кінець": після обірваного запису вона зберегла б половину.
        if self.quiet || self.is_broken() {
            return Err(ErrorCode::Unfinished);
        }
        // Поки програма малює сама, команди між її кадрами лише заважали б.
        if !self.lights.is_empty() && self.lit.is_some_and(|at| at.elapsed() < FRESH) {
            return Ok(self.lights.clone());
        }
        if !self.stray_left().is_zero() {
            return Err(ErrorCode::Refused);
        }
        if self.looked.is_none_or(|at| at.elapsed() > TAKEN) {
            if self.port.is_taken() {
                self.stream = None;
                return Err(ErrorCode::Conflict);
            }
            self.looked = Some(Instant::now());
        }
        let mut cable = match self.stream.take() {
            Some(cable) => cable,
            None => self.port.cable()?,
        };
        let colors = self.colors_from(cable.as_mut(), self.pace.live, false)?;
        self.stream = Some(cable);
        Ok(colors)
    }

    /// Записує картинку на екран. Копію тримаємо у файлі поруч: прочитати її з клавіатури не можна.
    fn show(&mut self, picture: &Picture, again: bool) -> Result<Written, ErrorCode> {
        const KIND: WriteKind = WriteKind::KeyboardScreen;
        let image = protocol::screen_image(picture)?;
        let connection = self.now()?;
        if self.connection.is_some_and(|c| c != connection) {
            return Err(ErrorCode::Moved);
        }
        if connection != Connection::Cable {
            return Err(ErrorCode::OnlyCable);
        }
        if self.quiet || self.port.is_taken() {
            return Err(ErrorCode::Conflict);
        }
        if self.is_broken() {
            return Err(ErrorCode::Unfinished);
        }
        let known = !self.copy.now.unsure.contains(&KIND) && self.copy.now.screen.is_some();
        if known && !again && self.copy.has_screen(&image) {
            return Ok(Written {
                details: Some(self.details()),
                wrote: false,
            });
        }
        // Обидва канали відкриваємо до першої команди: без одного з них і починати нема чого.
        let mut screen = self.port.screen()?;
        let mut cable = self.port.cable()?;
        let before = self.copy.now.clone();
        let mut next = before.clone();
        next.screen = None;
        if !next.unsure.contains(&KIND) {
            next.unsure.push(KIND);
        }
        let kept = self.copy.keep_screen(&image);
        if kept.and_then(|()| self.copy.save(next.clone())).is_err() {
            // Клавіатури ще не чіпали, але копія картинки могла вже змінитися.
            let _ = self.copy.save(KeyboardDetails {
                screen: None,
                ..before
            });
            return Err(ErrorCode::CopyFailed);
        }
        let sent = self.draw(cable.as_mut(), screen.as_mut(), &image);
        (self.progress)(None);
        if let Err(Failure { error, started }) = sent {
            if !started {
                // Копія картинки вже нова, тож "те саме" більше не впізнаємо.
                let _ = self.copy.save(KeyboardDetails {
                    screen: None,
                    ..before
                });
                return Err(error);
            }
            // Жодного "кінця": клавіатура сама кине запис, а доти її не чіпаємо. Канали закриваємо, бо
            // недоотриманий шматок міг би ще передаватися.
            drop(screen);
            drop(cable);
            sleep(self.pace.abandon);
            return Err(ErrorCode::Interrupted);
        }
        next.unsure.retain(|k| *k != KIND);
        next.screen = Some(hub_core::screen::Shown {
            frames: image[0],
            at: hub_core::unix_now(),
        });
        let _ = self.copy.save(next);
        Ok(Written {
            details: Some(self.details()),
            wrote: true,
        })
    }

    fn draw(
        &self,
        cable: &mut dyn Cable,
        screen: &mut dyn Screen,
        image: &[u8],
    ) -> Result<(), Failure> {
        let failed = |started| move |error| Failure { error, started };
        (self.progress)(Some(0));
        self.order(cable, &protocol::command(protocol::BEGIN, 0))
            .map_err(|error| Failure {
                error,
                started: error != ErrorCode::Refused,
            })?;
        self.order(cable, &protocol::screen_header(image))
            .map_err(failed(true))?;
        sleep(self.pace.write);
        self.log(Access::Write, &image[..64]);
        let chunks = image.chunks(protocol::CHUNK);
        let (count, mut told) = (chunks.len(), 0);
        for (i, chunk) in chunks.enumerate() {
            let reply = screen.send(chunk).map_err(|error| {
                // Без цього не зрозуміти, чи клавіатура мовчала одразу, чи зник кабель.
                self.log(
                    Access::Reply,
                    format!("chunk {i}: {}", error.code()).as_bytes(),
                );
                failed(true)(error)
            })?;
            if i == 0 {
                self.log(Access::Reply, &reply);
            }
            let percent = ((i + 1) * 100 / count) as u8;
            if percent != told {
                told = percent;
                (self.progress)(Some(percent));
            }
        }
        match self.order(cable, &protocol::command(END, 0)) {
            // Усі шматки клавіатура вже підтвердила, а "зайнята" на кінці вона каже й тоді.
            Ok(()) | Err(ErrorCode::Refused) => Ok(()),
            Err(error) => Err(failed(true)(error)),
        }
    }

    /// Скільки ще клавіатура може пам'ятати обірваний кадр.
    fn stray_left(&self) -> Duration {
        let left = |at: Instant| self.pace.abandon.saturating_sub(at.elapsed());
        self.stray.map_or(Duration::ZERO, left)
    }

    /// Чекає, доки після живих кадрів можна писати в пам'ять.
    fn settle_live(&mut self) {
        self.stream = None;
        let lit = |at: Instant| self.pace.lit.saturating_sub(at.elapsed());
        let left = self.lit.map_or(Duration::ZERO, lit);
        sleep(left.max(self.stray_left()));
        (self.lit, self.stray) = (None, None);
    }

    /// Дві секунди веселки: якщо клавіатура її показала, кадри працюють.
    fn try_live(&mut self) -> Result<Written, ErrorCode> {
        const FRAMES: usize = 50;
        sleep(self.stray_left());
        self.stray = None;
        let mut shown = 0;
        for i in 0..FRAMES {
            let time = i as f32 / 8.0;
            let frame = live::animation(hub_core::live::Animation::Wave, [0; 3], time, 1.0);
            shown += usize::from(self.show_frame(&frame, i == 0)?);
        }
        // Поодинокі пропуски буває, але більшість кадрів має дійти.
        if shown * 2 < FRAMES {
            return Err(ErrorCode::Refused);
        }
        Ok(Written {
            details: Some(self.details()),
            wrote: true,
        })
    }

    /// Один кадр живої підсвітки. Лише оперативна пам'ять: за розбором, коли кадри припиняються,
    /// клавіатура сама повертає збережене (на 1.10 ще не бачили).
    /// `false` - кадр пропущено.
    fn show_frame(&mut self, frame: &Lights, first: bool) -> Result<bool, ErrorCode> {
        // Чужа програма могла щойно почати свій запис.
        const TAKEN: Duration = Duration::from_millis(500);
        /// Стільки відмов поспіль уже не випадковість: клавіатура застрягла посеред чогось.
        const REFUSED: u32 = 30;
        let packets = protocol::live(frame)?;
        if self.connection != Some(Connection::Cable) {
            return Err(ErrorCode::OnlyCable);
        }
        // Після обірваного запису клавіатура ще може чекати на його дані.
        if self.quiet || self.is_broken() {
            return Err(ErrorCode::Unfinished);
        }
        if !self.stray_left().is_zero() {
            return Ok(false);
        }
        if self.looked.is_none_or(|at| at.elapsed() > TAKEN) {
            if self.port.is_taken() {
                self.stream = None;
                return Err(ErrorCode::Conflict);
            }
            self.looked = Some(Instant::now());
        }
        let mut cable = match self.stream.take() {
            Some(cable) => cable,
            None => self.port.cable()?,
        };
        self.lit = Some(Instant::now());
        let mut step = "start";
        let mut shown = self.stream_frame(cable.as_mut(), &packets, first, &mut step);
        self.lit = Some(Instant::now());
        self.refused = match shown {
            Ok(false) => self.refused + 1,
            _ => 0,
        };
        if self.refused >= REFUSED {
            self.refused = 0;
            shown = Err(ErrorCode::Refused);
        }
        match shown {
            Ok(whole) => {
                self.stream = Some(cable);
                if whole {
                    self.lights.clone_from(frame);
                }
            }
            Err(error) => {
                self.lights.clear();
                self.log(
                    Access::Reply,
                    format!("live {step}: {}", error.code()).as_bytes(),
                );
                self.stray = Some(Instant::now());
            }
        }
        shown
    }

    /// `first` - записати обмін у журнал: якщо перша перевірка не вдасться, причину видно там.
    fn stream_frame(
        &self,
        cable: &mut dyn Cable,
        packets: &[Packet],
        first: bool,
        step: &mut &str,
    ) -> Result<bool, ErrorCode> {
        let log = |access, bytes: &[u8]| {
            if first {
                self.log(access, bytes);
            }
        };
        let start = protocol::command(protocol::LIVE, protocol::LIVE_PACKETS);
        let mut reply = [0; 64];
        for attempt in 0..TRIES {
            if attempt > 0 {
                sleep(self.pace.busy);
            }
            log(Access::Write, &start);
            cable.send(&start)?;
            sleep(self.pace.live);
            reply = cable.receive()?;
            log(Access::Reply, &reply);
            if reply[1] != protocol::LIVE || reply[3] != BUSY {
                break;
            }
        }
        match (reply[1], reply[3]) {
            (protocol::LIVE, ACCEPTED) => {}
            (protocol::LIVE, BUSY) => return Ok(false),
            _ => return Err(ErrorCode::BadReply),
        }
        *step = "data";
        log(Access::Write, &packets[0]);
        for packet in packets {
            cable.send(packet)?;
            sleep(self.pace.packet);
        }
        sleep(self.pace.live);
        // Без цього читання кадр не з'явиться. Саму відповідь офіційний драйвер теж не розбирає.
        *step = "end";
        cable.send(&protocol::command(END, 0))?;
        sleep(self.pace.live);
        let reply = cable.receive()?;
        log(Access::Reply, &reply);
        Ok(true)
    }

    /// Лише кабелем: кожен крок звіряється читанням, а невдалий зупиняє решту. Однакове не пишеться.
    fn reset(&mut self) -> Result<Written, ErrorCode> {
        if self.now()? != Connection::Cable {
            return Err(ErrorCode::OnlyCable);
        }
        if self.connection.is_some_and(|c| c != Connection::Cable) {
            return Err(ErrorCode::Moved);
        }
        if self.quiet || self.port.is_taken() {
            return Err(ErrorCode::Conflict);
        }
        if self.is_broken() {
            return Err(ErrorCode::Unfinished);
        }
        // Копія могла застаріти, а зупинитися посередині гірше, ніж не починати. Тому все, що
        // зникне, перечитуємо до першого запису.
        let before = self.copy.now.clone();
        let now = self.recall_all(false)?;
        let stale = Change::ResetKeyboard
            .is_stale(&Details::Keyboard(before), &Details::Keyboard(now.clone()));
        self.copy.learn(now.clone());
        if stale {
            return Err(ErrorCode::Stale);
        }
        let changes = factory(self.elsewhere);
        let mut kinds = changes.iter().filter_map(Change::write_kind);
        if !kinds.all(|kind| is_known(kind, &now)) {
            return Err(ErrorCode::NeedRead);
        }
        let mut wrote = false;
        for change in changes {
            wrote |= self.put(&change, true)?.wrote;
        }
        Ok(Written {
            details: Some(self.details()),
            wrote,
        })
    }

    /// Назву макросу знає лише програма: через неї клавіатури не чіпаємо.
    fn renamed(
        &mut self,
        now: &KeyboardDetails,
        next: &KeyboardDetails,
    ) -> Result<bool, ErrorCode> {
        let same = !self.quiet
            && !now.unsure.contains(&WriteKind::KeyboardMacros)
            && plays_same(now, next);
        if same {
            self.copy
                .save(next.clone())
                .map_err(|_| ErrorCode::CopyFailed)?;
        }
        Ok(same)
    }

    /// `keep` - те, чого клавіатура цього разу не віддала, лишити як було. Прочитане, але не
    /// розібране, не лишаємо: там уже щось інше.
    fn recall_all(&self, keep: bool) -> Result<KeyboardDetails, ErrorCode> {
        let mut now = self.recall(&[
            WriteKind::KeyboardPaint,
            WriteKind::KeyboardBase,
            WriteKind::KeyboardFn,
        ])?;
        now.recalled = true;
        // Без макросів решта так само корисна: не прочиталися - лише їх і не можна записати.
        let part = |kind| match self.recall(&[kind]) {
            Err(_) if keep => self
                .recall(&[kind])
                .ok()
                .or_else(|| Some(self.copy.now.clone())),
            other => other.ok(),
        };
        now.macros = part(WriteKind::KeyboardMacros).and_then(|with| with.macros);
        (now.options, now.options_raw) =
            part(WriteKind::KeyboardOptions).map_or((None, None), |o| (o.options, o.options_raw));
        Ok(now)
    }

    /// Після під'єднання кабелю: що збережено й що клавіші показують. Обірваний запис забороняє
    /// читати: воно закінчується командою "кінець", і вона могла б зберегти половину даних.
    fn look(&mut self) {
        if self.quiet || self.is_broken() || self.port.is_taken() {
            return;
        }
        sleep(self.stray_left());
        self.stray = None;
        // Одразу після живого кадру там він, а не збережене.
        let lit = self.lit.is_some_and(|at| at.elapsed() < self.pace.lit);
        // Доки не вдасться, а потім уже ні: це вигляд до запису, а не живий.
        let mut seen = false;
        if (self.shown.is_empty() || self.again)
            && !lit
            && let Ok(colors) = self.read_colors()
        {
            self.shown = colors;
            seen = true;
        }
        // Планова перевірка кадрів не спиняє. Після під'єднання пам'ять потрібна однаково.
        if lit && self.fresh {
            return;
        }
        if self.fresh && self.copy.now.options_raw.is_none() && self.option_tries > 0 {
            self.option_tries -= 1;
            if let Ok(now) = self.recall(&[WriteKind::KeyboardOptions]) {
                self.copy.learn(now);
            }
        }
        if self.fresh && self.copy.now.macros.is_none() && self.macro_tries > 0 {
            self.macro_tries -= 1;
            if let Ok(now) = self.recall(&[WriteKind::KeyboardMacros]) {
                // Прочитано, хоч би й не розібрано: вдруге там те саме.
                self.macro_tries = 0;
                self.copy.learn(now);
            }
        }
        if !self.fresh {
            // Перше відкриття каналу інколи не вдається, хоча друге працює.
            let read = match self.recall_all(self.again) {
                Err(ErrorCode::Io) => self.recall_all(self.again),
                other => other,
            };
            if let Ok(now) = read {
                if seen || !self.again {
                    self.elsewhere = is_elsewhere(&self.shown, &now);
                }
                self.again = false;
                self.copy.learn(now);
                self.fresh = true;
                // Перша спроба вже була.
                self.macro_tries = TRIES - 1;
                self.option_tries = TRIES - 1;
            }
        }
    }

    /// Чи лежить у пам'яті саме те, що записано. Сеанс уже закрито повністю, тож і невдала звірка
    /// читати далі не забороняє: копія стає такою, як є, або пам'ять прочитаємо наступного разу.
    fn check(&mut self, kind: WriteKind, wanted: &KeyboardDetails) -> Result<(), ErrorCode> {
        sleep(self.pace.settle);
        let read = (0..TRIES).find_map(|_| self.recall(&[kind]).ok());
        let Some(mut now) = read else {
            // Кольори зняті ще до запису: з новою пам'яттю їх не порівнюємо.
            (self.fresh, self.again) = (false, true);
            self.copy.learn(wanted.clone());
            return Err(ErrorCode::Unconfirmed);
        };
        now.unsure.clone_from(&wanted.unsure);
        self.copy.learn(now.clone());
        let same = match kind {
            WriteKind::KeyboardLight => (now.glow, now.effect) == (wanted.glow, wanted.effect),
            WriteKind::KeyboardPaint => (now.glow, &now.paint) == (wanted.glow, &wanted.paint),
            WriteKind::KeyboardMacros => now.macros == wanted.macros,
            WriteKind::KeyboardOptions => now.options_raw == wanted.options_raw,
            _ => (&now.base, &now.fn_layer) == (&wanted.base, &wanted.fn_layer),
        };
        if same {
            Ok(())
        } else {
            Err(ErrorCode::NotApplied)
        }
    }
}

/// Прошивка 1.10 на повній яскравості замість `FF` віддає `FD`, тому точної рівності не вимагаємо.
fn close(shown: [u8; 3], wanted: [u8; 3]) -> bool {
    const SLACK: u8 = 4;
    let near = |(a, b): (u8, u8)| a.abs_diff(b) <= SLACK;
    shown.into_iter().zip(wanted).all(near)
}

fn color_of(colors: &[KeyColor], key: u8) -> [u8; 3] {
    let found = colors.iter().find(|c| c.key == key);
    found.map_or([0; 3], |c| c.color)
}

/// Клавіша, якої немає у списку, темна.
fn same_colors(a: &[KeyColor], b: &[KeyColor]) -> bool {
    let within = |a: &[KeyColor], b| a.iter().all(|c| c.color == color_of(b, c.key));
    within(a, b) && within(b, a)
}

/// Чи світять клавіші не так, як записано. Рухомий ефект і меншу яскравість за одним кадром не
/// розрізнити: про них мовчимо.
fn is_elsewhere(shown: &[KeyColor], now: &KeyboardDetails) -> bool {
    let differs = |wanted: [u8; 3]| shown.iter().any(|c| !close(c.color, wanted));
    match (now.glow, &now.effect, &now.paint) {
        (Some(Glow::Effect), Some(e), _) if e.mode == 0 => differs([0; 3]),
        (Some(Glow::Effect), Some(e), _) => {
            e.mode == STATIC && !e.colorful && e.brightness == FULL && differs(e.color)
        }
        (Some(Glow::Paint), _, Some(p)) if p.brightness == FULL && !shown.is_empty() => shown
            .iter()
            .any(|c| !close(c.color, color_of(&p.colors, c.key))),
        _ => false,
    }
}

/// Прочитані кроки з назвами й повторами, які знає лише програма. Те, що змінили деінде, їх не має.
fn named(slots: Vec<Vec<MacroStep>>, known: &[Macro]) -> Vec<Macro> {
    let mut known = known.iter();
    let one = |steps: Vec<MacroStep>| {
        known
            .next()
            .filter(|m| m.played().as_ref() == Some(&steps))
            .cloned()
            .unwrap_or(Macro {
                name: String::new(),
                steps,
                repeat: 1,
            })
    };
    slots.into_iter().map(one).collect()
}

/// Макрос, на який посилається дія, також і записаний іншою програмою.
fn macro_of(action: KeyAction) -> Option<usize> {
    match action {
        KeyAction::Macro { index } => Some(index.into()),
        KeyAction::Other {
            raw: [0x06, index, ..],
        } => Some(index.into()),
        _ => None,
    }
}

fn plays_same(a: &KeyboardDetails, b: &KeyboardDetails) -> bool {
    let played = |k: &KeyboardDetails| -> Option<Vec<_>> {
        k.macros.as_ref()?.iter().map(Macro::played).collect()
    };
    played(a) == played(b)
}

fn is_empty_slot(macros: Option<&Vec<Macro>>, index: usize) -> bool {
    macros
        .and_then(|all| all.get(index))
        .is_none_or(|m| m.steps.is_empty())
}

fn breaks(k: &KeyboardDetails) -> bool {
    k.unsure
        .iter()
        .any(|kind| *kind != WriteKind::KeyboardScreen)
}

/// Чи прочитано те, що запис зітре.
fn is_known(kind: WriteKind, now: &KeyboardDetails) -> bool {
    now.recalled
        && match kind {
            WriteKind::KeyboardBase => now.base.is_some(),
            WriteKind::KeyboardFn => now.fn_layer.is_some(),
            WriteKind::KeyboardPaint => now.paint.is_some(),
            WriteKind::KeyboardMacros => now.macros.is_some(),
            WriteKind::KeyboardOptions => now.options.is_some(),
            _ => true,
        }
}

fn local_time() -> [u8; 7] {
    let t = unsafe { GetLocalTime() };
    [
        (t.wYear % 100) as u8,
        t.wMonth as u8,
        t.wDay as u8,
        t.wHour as u8,
        t.wMinute as u8,
        t.wSecond as u8,
        t.wDayOfWeek as u8,
    ]
}

/// Заводський стан тими самими записами, що й `resetKeyboard` в AULA Toolkit. Клавіші першими:
/// макрос, який стоїть на клавіші, прибрати не можна. `elsewhere` - підсвітку перемкнули на самій
/// клавіатурі, тож і той самий ефект треба записати ще раз.
fn factory(elsewhere: bool) -> [Change; 5] {
    let keys = |layer| Change::Keymap {
        layer,
        binds: vec![],
        again: false,
    };
    [
        keys(Layer::Base),
        keys(Layer::Fn),
        Change::Macros { macros: vec![] },
        Change::KeyboardOptions {
            options: KeyboardOptions {
                lock_windows: Some(false),
                lock_alt_f4: false,
                sleep: 0,
                response: 1,
            },
        },
        Change::Lighting {
            lighting: Lighting {
                mode: 11,
                color: [255; 3],
                colorful: true,
                brightness: 5,
                speed: 3,
                direction: 0,
            },
            again: elsewhere,
        },
    ]
}

/// Що саме записати, як після цього виглядатиме копія й чи просять записати те саме ще раз.
/// `factory` - скидання: чужих байтів у параметрах не лишати.
fn plan(
    change: &Change,
    copy: &KeyboardDetails,
    factory: bool,
) -> Result<(Vec<Session>, KeyboardDetails, bool), ErrorCode> {
    let mut next = copy.clone();
    let (sessions, again) = match change {
        Change::Lighting { lighting, again } => {
            next.effect = Some(*lighting);
            next.glow = Some(Glow::Effect);
            next.odd_light = None;
            (protocol::effect(lighting), *again)
        }
        Change::Paint { paint, again } => {
            let mut paint = paint.clone();
            paint.colors.sort_by_key(|c| c.key);
            next.paint = Some(paint.clone());
            next.glow = Some(Glow::Paint);
            next.odd_light = None;
            (protocol::paint(&paint)?, *again)
        }
        Change::Keymap {
            layer,
            binds,
            again,
        } => {
            let (slot, write) = match layer {
                Layer::Base => (&mut next.base, Write::BaseKeys),
                Layer::Fn => (&mut next.fn_layer, Write::FnKeys),
            };
            // Порядок у списку нічого не означає, тож і зайвого запису не дає.
            let mut binds = binds.clone();
            binds.sort_by_key(|b| b.key);
            // Незрозумілу дію можна лише лишити на місці: самі байти програма не вигадує.
            let kept = |b: &KeyBind| slot.iter().flatten().any(|known| known == b);
            let odd = |b: &&KeyBind| matches!(b.action, KeyAction::Other { .. });
            if !binds.iter().filter(odd).all(kept) {
                return Err(ErrorCode::Invalid);
            }
            // Порожнього макросу не призначаємо: клавіша мовчки перестала б працювати.
            let playable = |b: &KeyBind| match b.action {
                KeyAction::Macro { index } => {
                    kept(b) || !is_empty_slot(copy.macros.as_ref(), index.into())
                }
                _ => true,
            };
            if !binds.iter().all(playable) {
                return Err(ErrorCode::Invalid);
            }
            let sessions = protocol::keys(write, &binds)?;
            *slot = Some(binds);
            (sessions, *again)
        }
        Change::Macros { macros } => {
            let mut macros = macros.clone();
            while macros.last().is_some_and(|m| m.steps.is_empty()) {
                macros.pop();
            }
            // Чужий макрос може лишитися на своєму місці, яким був, а новий має бути справним.
            let known = copy.macros.as_ref();
            let kept = |i: usize, m: &Macro| {
                let old = known.and_then(|all| all.get(i));
                old.is_some_and(|old| (&old.steps, old.repeat) == (&m.steps, m.repeat))
            };
            if !macros
                .iter()
                .enumerate()
                .all(|(i, m)| m.is_sound() || kept(i, m))
            {
                return Err(ErrorCode::Invalid);
            }
            // Макрос, що стоїть на клавіші, прибрати не можна: спершу зняти його з неї. Для цього
            // треба знати обидва шари.
            let known_len = known.map_or(0, Vec::len);
            let empties =
                (0..known_len).any(|i| is_empty_slot(Some(&macros), i) && !is_empty_slot(known, i));
            if empties && (copy.base.is_none() || copy.fn_layer.is_none()) {
                return Err(ErrorCode::NeedRead);
            }
            let used = [&copy.base, &copy.fn_layer].into_iter().flatten().flatten();
            for i in used.filter_map(|b| macro_of(b.action)) {
                if is_empty_slot(Some(&macros), i) && !is_empty_slot(known, i) {
                    return Err(ErrorCode::Invalid);
                }
            }
            let sessions = protocol::macros(&macros)?;
            next.macros = Some(macros);
            (sessions, false)
        }
        Change::KeyboardOptions { options } => {
            let raw = copy.options_raw.as_deref().filter(|_| !factory);
            let sessions = protocol::options(options, raw)?;
            next.options = Some(*options);
            next.options_raw = Some(sessions[0].data[0][..protocol::OPTIONS].to_vec());
            (sessions, false)
        }
        // Котра година, клавіатура не каже, тож ставимо щоразу, коли просять.
        Change::KeyboardClock => (protocol::clock(local_time()), true),
        _ => return Err(ErrorCode::NotSupported),
    };
    Ok((sessions, next, again))
}

fn firmware(release: u16) -> String {
    format!("{:x}.{:02x}", release >> 8, release & 0xFF)
}

impl Device for Keyboard {
    fn id(&self) -> DeviceId {
        DeviceId::S75
    }

    fn live(&mut self, frame: &Lights) -> Result<bool, ErrorCode> {
        self.show_frame(frame, false)
    }

    /// Підсвітку могли змінити на самій клавіатурі, а пам'ять - інша програма.
    /// Під час живої підсвітки ні: читання на кілька секунд спинило б її кадри.
    fn forget(&mut self) {
        let lit = self.lit.is_some_and(|at| at.elapsed() < self.pace.lit);
        if self.fresh && !lit {
            self.fresh = false;
            self.again = true;
        }
    }

    fn glance(&mut self) -> Result<Vec<KeyColor>, ErrorCode> {
        self.glance_at()
    }

    fn read(&mut self) -> Result<Reading, ErrorCode> {
        self.stream = None;
        let all = self.port.list()?;
        let cable = all.iter().find(|d| d.id == CABLE);
        let dongle = || all.iter().find(|d| DONGLES.contains(&d.id));
        // Донгл може лишатися в комп'ютері, поки сама клавіатура на Bluetooth.
        let nearby = cable.is_none().then(|| self.port.bluetooth()).flatten();
        let mut battery = vec![];
        let single = |percent| Cell {
            part: Part::Single,
            percent,
            charging: None,
        };
        if cable.is_some() || dongle().is_none() {
            self.radio_firmware = None;
        }
        let (id, connection, release) = match (cable, nearby) {
            (Some(d), _) => {
                self.seen = true;
                // Без цього клавіатура так само корисна: лише змінювати її не можна.
                self.look();
                (d.id, Connection::Cable, Some(d.release))
            }
            (None, Some(nearby)) => {
                self.unplugged();
                battery.extend(nearby.battery.map(single));
                (CABLE, Connection::Bluetooth, None)
            }
            (None, None) => {
                self.unplugged();
                let d = dongle().ok_or(ErrorCode::NotFound)?;
                // Поки клавіатуру не впізнано через кабель, донгл не питаємо: він може бути чужий.
                if self.seen && !self.port.is_taken() {
                    battery.push(single(self.read_battery()?));
                }
                // Впізнана клавіатура та сама, хоч як під'єднана: за цим ID лежать її початкові
                // кольори. REV донгла - це прошивка донгла, а не клавіатури.
                let id = if self.seen { CABLE } else { d.id };
                (id, Connection::Dongle, self.radio_firmware.flatten())
            }
        };
        self.connection = Some(connection);
        Ok(Reading {
            connection,
            model: "AULA S75 Pro".into(),
            id: format!("{:04X}:{:04X}", id.0, id.1),
            firmware: release.map(firmware),
            battery,
            details: self.details(),
        })
    }

    fn write(&mut self, change: &Change) -> Result<Written, ErrorCode> {
        change.check(DeviceId::S75)?;
        self.stream = None;
        self.looked = None;
        if *change == Change::LiveTry {
            return self.try_live();
        }
        self.settle_live();
        if *change == Change::ResetKeyboard {
            return self.reset();
        }
        if let Change::Screen { picture, again } = change {
            return self.show(picture, *again);
        }
        if let Change::SideLight { on } = change {
            return self.side(*on);
        }
        self.put(change, false)
    }
}

impl Keyboard {
    fn put(&mut self, change: &Change, factory: bool) -> Result<Written, ErrorCode> {
        let kind = change.write_kind().ok_or(ErrorCode::NotSupported)?;
        let mut before = self.copy.now.clone();
        // Час у пам'ять не йде, тож обірваний запис нічого не псує й сліду не потребує.
        let lasting = kind != WriteKind::KeyboardClock;
        let (mut sessions, mut next, again) = plan(change, &before, factory)?;
        let unchanged = |k: &Self| {
            Ok(Written {
                details: Some(k.details()),
                wrote: false,
            })
        };
        if next == before && !before.unsure.contains(&kind) && !again {
            return unchanged(self);
        }
        if kind == WriteKind::KeyboardMacros && self.renamed(&before, &next)? {
            return unchanged(self);
        }
        let connection = self.now()?;
        // Згоду дано на запис саме тим шляхом, який бачив власник.
        if self.connection.is_some_and(|c| c != connection) {
            return Err(ErrorCode::Moved);
        }
        if self.quiet || self.port.is_taken() {
            return Err(ErrorCode::Conflict);
        }
        let mut radio = match connection {
            Connection::Cable => None,
            Connection::Bluetooth => return Err(ErrorCode::OverBluetooth),
            Connection::Dongle if !self.seen => return Err(ErrorCode::NeedCable),
            // Сонна чи чужа клавіатура виявиться тут, ще до першого кадру запису.
            Connection::Dongle => Some(self.own_radio()?),
        };
        // Після обірваного запису читати не можна, а втрачати вже нічого, але лише там, де він
        // обірвався: решта в клавіатурі могла змінитися.
        if radio.is_none() && breaks(&before) && !before.unsure.contains(&kind) {
            return Err(ErrorCode::Unfinished);
        }
        // Що запис зітре, має бути прочитане й показане власникові.
        if lasting && radio.is_none() && !breaks(&before) {
            let now = if before.recalled {
                match kind {
                    WriteKind::KeyboardMacros => {
                        self.recall(&[kind, WriteKind::KeyboardBase, WriteKind::KeyboardFn])?
                    }
                    _ => self.recall(&[kind])?,
                }
            } else {
                self.recall_all(false)?
            };
            let stale = change.is_stale(
                &Details::Keyboard(before.clone()),
                &Details::Keyboard(now.clone()),
            );
            self.copy.learn(now.clone());
            if stale {
                return Err(ErrorCode::Stale);
            }
            before = now;
            (sessions, next, _) = plan(change, &before, factory)?;
            // Підсвітку міняють і на самій клавіатурі, тож її можна записати ще раз. Призначень там
            // не змінити: прочитане щойно - це вони і є.
            let again = again && !matches!(change, Change::Keymap { .. });
            if next == before && !again {
                return unchanged(self);
            }
        }
        if radio.is_some() && !sessions.iter().all(Session::fits_radio) {
            return Err(ErrorCode::OnlyCable);
        }
        if lasting && !is_known(kind, &before) && !before.unsure.contains(&kind) {
            return Err(ErrorCode::NeedRead);
        }
        // Обрив живлення посеред запису теж має лишити слід, тому позначка лягає на диск до нього.
        if lasting && !next.unsure.contains(&kind) {
            next.unsure.push(kind);
        }
        if lasting {
            self.copy
                .save(next.clone())
                .map_err(|_| ErrorCode::CopyFailed)?;
        }
        let sent = match &mut radio {
            Some(radio) => self.send_radio(radio.as_mut(), &sessions),
            None => self.send(&sessions),
        };
        if let Err(Failure { error, started }) = sent {
            if error == ErrorCode::Unconfirmed {
                return Err(error);
            }
            if started {
                return Err(ErrorCode::Interrupted);
            }
            // Клавіатура й не починала: у ній те, що було.
            if lasting {
                let _ = self.copy.save(before);
            }
            return Err(error);
        }
        if matches!(kind, WriteKind::KeyboardLight | WriteKind::KeyboardPaint) {
            self.elsewhere = false;
        }
        next.unsure.retain(|k| *k != kind && !settles(kind, *k));
        // Через донгл пам'ять не прочитати: є лише підтвердження кадрів. Часу не прочитати ніяк.
        if radio.is_none() && lasting {
            self.check(kind, &next)?;
        }
        // Не збереглося - лишиться позначка, і наступне "Застосувати" просто запише ще раз.
        if lasting {
            let _ = self.copy.save(next);
        }
        Ok(Written {
            details: Some(self.details()),
            wrote: true,
        })
    }
}

/// Власні кольори пишуть і режим підсвітки, тож після них обірваний запис ефекту вже не важить.
fn settles(done: WriteKind, other: WriteKind) -> bool {
    (done, other) == (WriteKind::KeyboardPaint, WriteKind::KeyboardLight)
}
