//! Початкові налаштування пристроїв: те, що було до першого запису. Файл лише доповнюється.
//!
//! Без збереженого значення запис не дозволяється, тож відсутнє поле означає, що програма його
//! ще не змінювала і його можна дочитати.

use crate::{Details, DeviceId, unix_now};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    schema: u32,
    /// Коли збережено вперше, секунди Unix.
    saved_at: u64,
    /// Модель, якій належать дані.
    id: String,
    details: Details,
}

/// Окремий файл на кожну модель: інші навушники не займають місця цих. `id` - як назвався пристрій.
/// Другий такий самий має власний файл.
fn path(folder: &Path, device: DeviceId, id: &str) -> PathBuf {
    let id = id.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let number = match device.number {
        1 => String::new(),
        n => format!("-{n}"),
    };
    folder.join(format!("original-{}-{id}{number}.json", device.kind.id()))
}

/// `None`, якщо файлу немає, він пошкоджений або від іншої моделі.
pub fn load(folder: &Path, device: DeviceId, id: &str) -> Option<Details> {
    let saved: Saved = serde_json::from_slice(&fs::read(path(folder, device, id)).ok()?).ok()?;
    (saved.schema == 1 && saved.id == id).then_some(saved.details)
}

/// Дописує те, чого ще немає. Наявні значення не змінює ніколи, пошкоджений файл не чіпає: інакше
/// вже змінене програмою стало б "початковим".
pub fn keep(folder: &Path, device: DeviceId, id: &str, now: &Details) -> std::io::Result<()> {
    // Модель не назвалася: чиї це дані, невідомо.
    if id.is_empty() {
        return Ok(());
    }
    let file = path(folder, device, id);
    let saved = match fs::read(&file) {
        Ok(bytes) => {
            let mut saved: Saved = serde_json::from_slice(&bytes)?;
            if saved.schema != 1 || saved.id != id || !saved.details.fill(now) {
                return Ok(());
            }
            saved
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved {
            schema: 1,
            saved_at: unix_now(),
            id: id.into(),
            details: now.clone(),
        },
        Err(e) => return Err(e),
    };
    fs::create_dir_all(folder)?;
    let temp = file.with_extension("tmp");
    fs::write(&temp, serde_json::to_vec_pretty(&saved)?)?;
    fs::rename(temp, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ButtonAction, ButtonState, MouseButton, MouseDetails};

    fn folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-originals")
            .join(name);
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn mouse(hz: Option<u16>, raw: &[(MouseButton, u8)]) -> Details {
        let button = |&(button, code): &(MouseButton, u8)| ButtonState {
            button,
            action: ButtonAction::Other,
            raw: [code; 7],
        };
        Details::Mouse(MouseDetails {
            polling_hz: hz,
            buttons: raw.iter().map(button).collect(),
            ..Default::default()
        })
    }

    #[test]
    fn first_values_stay_and_missing_ones_are_added() {
        let f = folder("fill");
        let device = DeviceId::DEATHADDER;
        keep(&f, device, "a", &mouse(None, &[(MouseButton::Left, 1)])).unwrap();
        let later = mouse(Some(500), &[(MouseButton::Left, 9), (MouseButton::Back, 4)]);
        keep(&f, device, "a", &later).unwrap();
        keep(&f, device, "a", &mouse(Some(125), &[])).unwrap();
        let expect = mouse(Some(500), &[(MouseButton::Left, 1), (MouseButton::Back, 4)]);
        assert_eq!(load(&f, device, "a"), Some(expect));
        assert_eq!(load(&f, device, "b"), None);
        // Невідома чи інша модель не заважає зберегти цю.
        keep(&f, device, "", &mouse(Some(1), &[])).unwrap();
        assert_eq!(load(&f, device, ""), None);
        keep(&f, device, "b", &mouse(Some(1), &[])).unwrap();
        assert_eq!(load(&f, device, "b"), Some(mouse(Some(1), &[])));
    }

    #[test]
    fn a_broken_file_is_not_replaced() {
        let f = folder("broken");
        fs::create_dir_all(&f).unwrap();
        let file = path(&f, DeviceId::DEATHADDER, "a");
        fs::write(&file, "{ oops").unwrap();
        assert!(keep(&f, DeviceId::DEATHADDER, "a", &mouse(Some(1), &[])).is_err());
        assert_eq!(load(&f, DeviceId::DEATHADDER, "a"), None);
        assert_eq!(fs::read_to_string(file).unwrap(), "{ oops");
    }
}
