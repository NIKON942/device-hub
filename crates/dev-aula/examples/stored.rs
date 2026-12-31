//! Діагностика: що збережено в пам'яті клавіатури. Лише читання, лише через кабель.
//! `cargo run -p dev-aula --example stored -- <папка налаштувань> [all]`
//! Без `all` питає тільки модель і прошивку.

use dev_aula::protocol::{Stored, stored_firmware};
use hub_core::journal::Journal;
use std::path::Path;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let folder = args.first().map(Path::new);
    // Без копії не видно, чи обірвався останній запис: тоді читати не можна.
    let Some(folder) = folder.filter(|f| f.join("keyboard.json").is_file()) else {
        println!("потрібна папка з keyboard.json");
        return ExitCode::from(2);
    };
    if std::env::var_os("HUB_SIM").is_some() {
        println!("HUB_SIM задано, а це читає справжню клавіатуру");
        return ExitCode::from(2);
    }
    // Черга команд діє лише всередині однієї програми.
    let list = Command::new("tasklist").output();
    let alone = |o: std::process::Output| {
        !String::from_utf8_lossy(&o.stdout)
            .to_lowercase()
            .contains("device-hub.exe")
    };
    if !list.is_ok_and(alone) {
        println!("спершу закрий Device Hub");
        return ExitCode::from(2);
    }
    let journal = Journal::default();
    let keyboard = dev_aula::keyboard(journal.clone(), false, Some(folder), None);
    let all = args.get(1).is_some_and(|a| a == "all");
    for what in Stored::ALL {
        let result = keyboard.stored(what);
        println!("{what:?}: {:?}", result.as_ref().map(Vec::len));
        let Ok(block) = result else { break };
        // Перша відповідь показує, чи ця прошивка розуміє такі читання.
        if what == Stored::Info && (stored_firmware(&block) != Some(0x0110) || !all) {
            break;
        }
    }
    for entry in journal.entries() {
        println!("{:?} {}", entry.access, entry.hex());
    }
    println!(
        "читань {}, записів {}",
        journal.counts().0,
        journal.counts().1
    );
    ExitCode::SUCCESS
}
