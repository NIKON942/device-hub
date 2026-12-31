//! Діагностика: `hub-cli status` і `hub-cli probe`. Лише читання.

use hub_core::i18n::{t, tf};
use hub_core::journal::{Access, Journal};
use hub_core::settings::{Lang, Store, data_dir};
use hub_core::sim::Mode;
use hub_core::worker::{Device, read};
use hub_core::{Cell, Details, DeviceId, DeviceKind, DeviceState, Link, Part, conflicts, unix_now};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    // `--only mouse,keyboard`: до решти пристроїв не звертаємося зовсім.
    let mut devices = DeviceId::SUPPORTED.to_vec();
    if let Some(at) = args.iter().position(|a| *a == "--only") {
        let list: Vec<&str> = args.get(at + 1).map_or(vec![], |l| l.split(',').collect());
        devices.retain(|d| list.contains(&d.kind.id()));
        if list.is_empty() || devices.len() != list.len() {
            args.clear();
        } else {
            args.drain(at..at + 2);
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
    if mode.is_sim() {
        println!("{}\n", t(lang, "app.sim"));
    } else {
        for c in conflicts::running()
            .iter()
            .filter(|c| devices.iter().any(|d| d.kind == c.kind))
        {
            println!("! {}", tf(lang, "conflict.text", &[("name", c.name)]));
        }
    }

    let (journal, mode) = (Journal::default(), &mode);
    // Пристрої незалежні, тому читаємо водночас: сонна миша не затримує навушники.
    let states: Vec<DeviceState> = std::thread::scope(|scope| {
        let threads: Vec<_> = devices
            .into_iter()
            .map(|id| {
                let (journal, sim) = (journal.clone(), mode.sim(id.kind));
                scope.spawn(move || {
                    let mut device: Box<dyn Device> = match id.kind {
                        DeviceKind::Mouse => Box::new(dev_razer::mouse(journal, sim)),
                        DeviceKind::Buds => Box::new(dev_oppo::buds(journal, sim)),
                        DeviceKind::Keyboard => {
                            Box::new(
                                dev_aula::keyboard(
                                    journal,
                                    // Донгл питаємо, лише якщо програма вже впізнала клавіатуру.
                                    Store::new(data_dir(mode)).load().seen.contains(&id),
                                    // Лише щоб знати про обірваний запис.
                                    Some(&data_dir(mode)),
                                    sim,
                                )
                                // Device Hub може саме записувати, а черги команд спільної немає.
                                .quiet(),
                            )
                        }
                    };
                    let mut state = DeviceState::new(id);
                    state.apply(read(device.as_mut()), unix_now());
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
        println!("{}", describe(state, lang));
    }
    if command == "probe" {
        for e in journal.entries() {
            let sign = match e.access {
                Access::Read => "?",
                Access::Write => "!",
                Access::Reply => "<",
            };
            println!("{sign} {:8} {}", e.device.kind.id(), e.hex());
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

fn describe(state: &DeviceState, lang: Lang) -> String {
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
        t(&format!("device.{}", state.kind.id())),
        t(link)
    )];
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
        None => {}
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
