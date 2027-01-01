//! Діагностика: що клавіатура відповідає про світлодіоди поза клавішами: бокову підсвітку й стрічку
//! біля Home/End. Лише читання, лише через кабель.
//! `cargo run -p dev-aula --example strips -- <папка налаштувань> [секунди]`
//! Без секунд читає один раз. Із ними показує кожну зміну, поки її роблять на самій клавіатурі.

use dev_aula::protocol::layout;
use hub_core::journal::Journal;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_millis(400);
/// Секунд: більше за раз не читаємо.
const LONGEST: u64 = 90;

/// Чи закрито Device Hub: черга команд діє лише всередині однієї програми.
fn is_alone() -> bool {
    Command::new("tasklist").output().is_ok_and(|o| {
        let all = String::from_utf8_lossy(&o.stdout).to_lowercase();
        o.status.success() && all.contains("tasklist.exe") && !all.contains("device-hub.exe")
    })
}

/// Чи ціла копія: пошкоджену програма вважає порожньою, і обірваного запису було б не видно.
fn is_whole(folder: &Path) -> bool {
    let text = std::fs::read(folder.join("keyboard-0C45-800A.json"));
    let file = text.map(|t| serde_json::from_slice::<serde_json::Value>(&t));
    matches!(file, Ok(Ok(v)) if v["schema"] == 1 && v["keyboard"].is_object())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some(folder) = args.first().map(Path::new).filter(|f| is_whole(f)) else {
        println!("потрібна папка з цілою копією keyboard-0C45-800A.json");
        return ExitCode::from(2);
    };
    let Ok(seconds) = args.get(1).map_or(Ok(0), |s| s.parse::<u64>()) else {
        println!("секунди - ціле число");
        return ExitCode::from(2);
    };
    let seconds = seconds.min(LONGEST);
    if std::env::var_os("HUB_SIM").is_some() {
        println!("HUB_SIM задано, а це читає справжню клавіатуру");
        return ExitCode::from(2);
    }
    let journal = Journal::default();
    let keyboard = dev_aula::keyboard(journal.clone(), false, Some(folder), None);
    let begun = Instant::now();
    let mut last: Option<Vec<[u8; 4]>> = None;
    loop {
        // Щоразу: її могли відкрити посеред читання, а наше "кінець" обірвало б її запис.
        if !is_alone() {
            println!("спершу закрий Device Hub");
            return ExitCode::from(2);
        }
        let block = match keyboard.lamps() {
            Ok(block) => block,
            // Не повторюємо: причину спершу треба зрозуміти.
            Err(e) => {
                println!("помилка: {e:?}");
                return ExitCode::FAILURE;
            }
        };
        let now = block.as_chunks::<4>().0.to_vec();
        let at = begun.elapsed().as_secs_f32();
        for (slot, cell) in now.iter().enumerate() {
            if layout().iter().any(|(_, i)| usize::from(*i) == slot) {
                continue;
            }
            let old = last.as_ref().map(|l| l[slot]);
            if old != Some(*cell) {
                let [number, r, g, b] = cell;
                println!(
                    "{at:6.1} с  місце {slot:02X}  номер {number:02X}  {r:02X} {g:02X} {b:02X}"
                );
            }
        }
        last = Some(now);
        if begun.elapsed().as_secs() >= seconds {
            break;
        }
        sleep(PAUSE);
    }
    println!(
        "читань {}, записів {}",
        journal.counts().0,
        journal.counts().1
    );
    ExitCode::SUCCESS
}
