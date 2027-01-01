//! Діагностика: `hub-cli status` і `hub-cli probe`. Лише читання.

use hub_core::i18n::{device_name, t, tf};
use hub_core::journal::{Access, Journal};
use hub_core::settings::{Lang, Store, data_dir};
use hub_core::sim::Mode;
use hub_core::worker::read;
use hub_core::{
    Cell, Details, DeviceId, DeviceState, ErrorCode, Link, Part, catalog, conflicts, unix_now,
};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    // `--only mouse,keyboard`: до решти пристроїв не звертаємося зовсім.
    let mut only = None;
    if let Some(at) = args.iter().position(|a| *a == "--only") {
        let list: Vec<&str> = args.get(at + 1).map_or(vec![], |l| l.split(',').collect());
        let named = catalog::all().iter().filter(|s| list.contains(&&*s.sim));
        let devices: Vec<DeviceId> = named.map(|s| s.device).collect();
        if list.is_empty() || devices.len() != list.len() {
            args.clear();
        } else {
            args.drain(at..at + 2);
            only = Some(devices);
        }
    }
    let (command, lang) = match args.as_slice() {
        [command] => (*command, Lang::Uk),
        [command, "--lang", "uk"] => (*command, Lang::Uk),
        [command, "--lang", "en"] => (*command, Lang::En),
        _ => ("", Lang::Uk),
    };
    if !["status", "probe"].contains(&command) {
        eprintln!("{}", t(lang, "cli.usage"));
        return ExitCode::from(2);
    }
    let mode = match Mode::from_env() {
        Ok(mode) => mode,
        Err(item) => {
            eprintln!("{}", tf(lang, "cli.badSim", &[("item", &item)]));
            return ExitCode::from(2);
        }
    };
    let all = only.is_none();
    dev_logi::as_second_program();
    let journal = Journal::default();
    let devices = only.unwrap_or_else(|| hub_devices::find(&mode, &[], &journal));
    if mode.is_sim() {
        println!("{}\n", t(lang, "app.sim"));
    } else {
        for c in conflicts::running().iter().filter(|c| {
            devices
                .iter()
                .any(|d| catalog::of(*d).is_some_and(|s| s.family == c.family))
        }) {
            println!("! {}", tf(lang, "conflict.text", &[("name", c.name)]));
        }
    }

    let mode = &mode;
    // Пристрої незалежні, тому читаємо водночас: сонна миша не затримує навушники.
    let states: Vec<DeviceState> = std::thread::scope(|scope| {
        let threads: Vec<_> = devices
            .iter()
            .map(|&id| {
                let journal = journal.clone();
                scope.spawn(move || {
                    let folder = data_dir(mode);
                    let context = hub_devices::Context {
                        journal,
                        mode: mode.clone(),
                        // Донгл клавіатури питаємо, лише якщо програма вже впізнала її.
                        seen: Store::new(folder.clone()).load().seen.contains(&id),
                        // Лише щоб знати про обірваний запис.
                        folder: Some(folder),
                        progress: None,
                        // Device Hub може саме записувати, а черги команд спільної немає.
                        quiet: true,
                    };
                    let mut state = DeviceState::new(id);
                    let device = hub_devices::open(id, context);
                    let result =
                        device.map_or(Err(ErrorCode::NotSupported), |mut d| read(d.as_mut()));
                    state.apply(result, unix_now());
                    state
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|t| t.join().expect("device thread"))
            .collect()
    });

    for state in &states {
        println!("{}", describe(state, &devices, lang));
    }
    if command == "probe" {
        // Незнайомі теж: за назвою та ID до них можна додати підтримку.
        if all || devices.contains(&DeviceId::K235) {
            println!("{}", t(lang, "cli.logitech"));
            let found = dev_logi::keyboards(&journal, mode.sim(DeviceId::K235));
            if found.is_empty() {
                println!("  {}", t(lang, "link.absent"));
            }
            for k in found {
                let name = Some(k.name).filter(|n| !n.is_empty());
                let name = name.unwrap_or_else(|| t(lang, "about.unknown"));
                println!("  {name}  {}", k.id);
            }
            println!();
        }
        for e in journal.entries() {
            let sign = match e.access {
                Access::Read => "?",
                Access::Write => "!",
                Access::Reply => "<",
            };
            let name = catalog::of(e.device).map_or("", |s| &*s.sim);
            println!("{sign} {name:8} {}", e.hex());
        }
        println!();
    }
    let (reads, writes) = journal.counts();
    let counts = [
        ("reads", &*reads.to_string()),
        ("writes", &*writes.to_string()),
    ];
    println!("{}", tf(lang, "cli.commands", &counts));
    // Запис тут означав би помилку в програмі.
    if writes == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn describe(state: &DeviceState, among: &[DeviceId], lang: Lang) -> String {
    let t = |key: &str| t(lang, key);
    let link = match state.link {
        Link::Unknown => "link.unknown",
        Link::Ready => "link.ready",
        Link::Asleep => "link.asleep",
        Link::Absent => "link.absent",
        Link::Failed => "link.failed",
    };
    let mut lines = vec![format!(
        "{}: {}",
        device_name(lang, state.device, among),
        t(link)
    )];
    if catalog::of(state.device).is_some_and(|s| !s.tested) {
        lines.push(t("untested.short"));
    }
    if let Some(error) = state.error {
        lines.push(t(&format!("error.{}", error.code())));
    }
    let mut row = |label: &str, value: String| lines.push(format!("{}: {value}", t(label)));
    if let Some(model) = &state.model {
        row("about.model", model.clone());
    }
    if let Some(id) = state.id.as_ref().filter(|id| !id.is_empty()) {
        row("about.id", id.clone());
    }
    if let Some(c) = state.connection {
        let key = format!("connection.{c:?}").to_lowercase();
        row("about.connection", t(&key));
    }
    if state.model.is_some() {
        row(
            "about.firmware",
            state.firmware.clone().unwrap_or_else(|| t("about.unknown")),
        );
    }
    if !state.battery.is_empty() {
        let cells: Vec<String> = state.battery.iter().map(|c| cell(c, lang)).collect();
        row("battery.title", cells.join(", "));
    }
    match &state.details {
        Some(Details::Mouse(m)) => {
            let dpi = m.dpi.map(|d| {
                if d.x == d.y {
                    d.x.to_string()
                } else {
                    format!("{} x {}", d.x, d.y)
                }
            });
            row("mouse.dpi", dpi.unwrap_or_else(|| t("about.unknown")));
            let stages: Vec<String> = m
                .stages
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    if m.active_stage == Some(i) {
                        format!("[{}]", s.x)
                    } else {
                        s.x.to_string()
                    }
                })
                .collect();
            row("mouse.stages", stages.join(" "));
            let hz = m
                .polling_hz
                .map(|hz| tf(lang, "mouse.hz", &[("hz", &hz.to_string())]));
            row("mouse.polling", hz.unwrap_or_else(|| t("about.unknown")));
            let idle = m.idle_seconds.map(|s| s.to_string());
            row("cli.idle", idle.unwrap_or_else(|| t("about.unknown")));
            let low = m
                .low_percent
                .map(|p| tf(lang, "battery.percent", &[("percent", &p.to_string())]));
            row("mouse.threshold", low.unwrap_or_else(|| t("about.unknown")));
            if m.buttons.is_empty() {
                row("cli.buttons", t("about.unknown"));
            }
            // Байти видно завжди: за ними перевіряють, чи правильно програма зрозуміла призначення.
            for b in &m.buttons {
                let raw: Vec<String> = b.raw.iter().map(|x| format!("{x:02X}")).collect();
                let name = format!("mouse.button.{}", b.button.id());
                row(&name, format!("{}  {:?}", raw.join(" "), b.action));
            }
        }
        Some(Details::Buds(b)) => {
            let mode = b
                .noise
                .map_or("about.unknown".into(), |n| format!("noise.{}", n.id()));
            row("noise.title", t(&mode));
            let yes = |on: Option<bool>| {
                t(match on {
                    Some(true) => "cli.yes",
                    Some(false) => "cli.no",
                    None => "about.unknown",
                })
            };
            let equalizer = b.equalizer.map(|e| t(&format!("equalizer.{}", e.id())));
            row(
                "equalizer.title",
                equalizer.unwrap_or_else(|| t("about.unknown")),
            );
            row("buds.wear", yes(b.wear_detection));
            row("buds.game", yes(b.game_mode));
            row("cli.worn", yes(b.worn));
            row("buds.sound", yes(b.sound));
            let cycle = b.hold_cycle.iter().flatten();
            let cycle: Vec<String> = cycle.map(|m| t(&format!("noise.{}", m.id()))).collect();
            row("buds.hold", cycle.join(", "));
            for g in &b.gestures {
                let name = format!("gesture.{}.{}", g.side.id(), g.tap.id());
                let rows: Vec<_> = g
                    .rows
                    .iter()
                    .map(|[b, c]| format!("{b:02X}:{c:02X}"))
                    .collect();
                row(&name, format!("{}  {:?}", rows.join(" "), g.action));
            }
        }
        Some(Details::Keyboard(k)) => {
            row(
                "keyboard.recognised",
                t(if k.confirmed {
                    "keyboard.confirmed"
                } else {
                    "keyboard.unconfirmed"
                }),
            );
        }
        Some(Details::Chroma(c)) => {
            let level = c.brightness.map(|b| (u32::from(b) * 100 + 127) / 255);
            let level = level.map(|p| tf(lang, "battery.percent", &[("percent", &p.to_string())]));
            row(
                "light.brightness",
                level.unwrap_or_else(|| t("about.unknown")),
            );
            row(
                "chroma.game",
                t(match c.game_mode {
                    Some(true) => "cli.yes",
                    Some(false) => "cli.no",
                    None => "about.unknown",
                }),
            );
        }
        Some(Details::Basic) if state.battery.is_empty() => {
            row("battery.title", t("battery.none"));
        }
        Some(Details::Basic) | None => {}
    }
    lines.join("\n  ") + "\n"
}

fn cell(cell: &Cell, lang: Lang) -> String {
    let part = match cell.part {
        Part::Single => None,
        Part::Left => Some("battery.left"),
        Part::Right => Some("battery.right"),
        Part::Case => Some("battery.case"),
    };
    let mut text = tf(
        lang,
        "battery.percent",
        &[("percent", &cell.percent.to_string())],
    );
    if let Some(part) = part {
        text = format!("{} {text}", t(lang, part));
    }
    if cell.charging == Some(true) {
        text += &format!(" ({})", t(lang, "battery.charging"));
    }
    text
}
