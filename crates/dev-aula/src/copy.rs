//! Повна копія того, що в клавіатурі: прочитане через кабель і записане після того. Через донгл
//! прочитати нічого не можна, тож там це єдине джерело.

use hub_core::{DeviceId, KeyboardDetails, Macro};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const SCHEMA: u32 = 1;
/// Так файл звався, поки програма знала лише одну клавіатуру: S75 Pro.
const OLD: &str = "keyboard.json";

#[derive(Serialize, Deserialize)]
struct File {
    schema: u32,
    keyboard: KeyboardDetails,
    /// Останні відомі макроси з назвами: лишаються, навіть коли клавіатура своїх не віддала.
    #[serde(default)]
    named: Vec<Macro>,
}

pub struct Copy {
    file: Option<PathBuf>,
    pub now: KeyboardDetails,
    pub named: Vec<Macro>,
}

impl Copy {
    pub fn new(folder: Option<&Path>, device: DeviceId) -> Self {
        let file = folder.map(|f| f.join(format!("{}.json", device.file_name())));
        if let Some(file) = file
            .as_deref()
            .filter(|f| device == DeviceId::S75 && !f.exists())
        {
            let old = file.with_file_name(OLD);
            // Старий файл лишається резервною копією. Не вдалося перенести - читаємо просто з нього.
            if load(&old).is_some() && adopt(&old, file).is_err() {
                let (now, named) = load(&old).unwrap_or_default();
                return Self {
                    file: Some(file.to_path_buf()),
                    now,
                    named,
                };
            }
        }
        let (now, named) = file.as_deref().and_then(load).unwrap_or_default();
        Self { file, now, named }
    }

    /// Прочитане з клавіатури. Без диска воно так само правдиве, а запис однаково зберігає копію сам.
    pub fn learn(&mut self, now: KeyboardDetails) {
        if now != self.now && self.save(now.clone()).is_err() {
            self.named = self.names(&now);
            self.now = now;
        }
    }

    fn screen_file(&self) -> Option<PathBuf> {
        Some(self.file.as_deref()?.with_extension("screen.bin"))
    }

    /// Чи це та сама картинка, яку програма записала останньою.
    pub fn has_screen(&self, image: &[u8]) -> bool {
        self.screen_file()
            .and_then(|f| fs::read(f).ok())
            .is_some_and(|known| known == image)
    }

    pub fn keep_screen(&self, image: &[u8]) -> io::Result<()> {
        let file = self.screen_file().ok_or(io::ErrorKind::NotFound)?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let temp = file.with_extension("tmp");
        fs::write(&temp, image)?;
        fs::rename(temp, file)
    }

    fn names(&self, now: &KeyboardDetails) -> Vec<Macro> {
        now.macros.clone().unwrap_or_else(|| self.named.clone())
    }

    /// Спершу на диск, потім у пам'ять: інакше після збою вони б розійшлися.
    pub fn save(&mut self, next: KeyboardDetails) -> io::Result<()> {
        let file = self.file.as_deref().ok_or(io::ErrorKind::NotFound)?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Файл, якого не вдалося прочитати, не затираємо мовчки.
        if file.exists() && load(file).is_none() {
            fs::copy(file, file.with_extension("broken.json"))?;
        }
        let temp = file.with_extension("tmp");
        let body = File {
            schema: SCHEMA,
            named: self.names(&next),
            keyboard: next,
        };
        let mut out = fs::File::create(&temp)?;
        out.write_all(&serde_json::to_vec_pretty(&body)?)?;
        // Копія має пережити й раптове вимкнення посеред запису в клавіатуру.
        out.sync_all()?;
        drop(out);
        fs::rename(temp, file)?;
        self.now = body.keyboard;
        self.named = body.named;
        Ok(())
    }
}

/// Через тимчасовий файл: половина копії гірша за жодну.
fn adopt(old: &Path, new: &Path) -> io::Result<()> {
    let temp = new.with_extension("tmp");
    fs::copy(old, &temp)?;
    fs::rename(temp, new)
}

fn load(path: &Path) -> Option<(KeyboardDetails, Vec<Macro>)> {
    let file: File = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (file.schema == SCHEMA).then_some((file.keyboard, file.named))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::{KeyAction, KeyBind, WriteKind};

    /// Файл, який лишила попередня версія, з обірваним записом. Значення вигадані.
    #[test]
    fn the_old_copy_moves_to_the_keyboard_it_belonged_to() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-copy");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let old = r#"{"schema": 1, "keyboard": {"confirmed": false, "recalled": true, "shown": [],
            "elsewhere": false, "paint": {"colors": [{"key": 4, "color": [1, 2, 3]}],
            "brightness": 4}, "glow": "paint", "base": [],
            "fnLayer": [{"key": 44, "action": {"type": "media", "usage": 205}}],
            "unsure": ["keyboardBase"]}}"#;
        fs::write(folder.join(OLD), old).unwrap();
        let mut copy = Copy::new(Some(&folder), DeviceId::S75);
        let bind = KeyBind {
            key: 44,
            action: KeyAction::Media { usage: 205 },
        };
        assert_eq!(copy.now.fn_layer, Some(vec![bind]));
        assert_eq!(copy.now.paint.as_ref().map(|p| p.brightness), Some(4));
        assert_eq!(copy.now.unsure, [WriteKind::KeyboardBase]);
        copy.save(KeyboardDetails::default()).unwrap();
        // Старий файл не змінився, а нова копія його вже не слухає.
        assert_eq!(fs::read_to_string(folder.join(OLD)).unwrap(), old);
        let again = Copy::new(Some(&folder), DeviceId::S75);
        assert_eq!(again.now, KeyboardDetails::default());
        assert!(folder.join("keyboard-0C45-800A.json").exists());
        // Друга така сама клавіатура чужої копії не бере.
        let _ = fs::remove_file(folder.join("keyboard-0C45-800A.json"));
        let twin = DeviceId {
            number: 2,
            ..DeviceId::S75
        };
        assert_eq!(
            Copy::new(Some(&folder), twin).now,
            KeyboardDetails::default()
        );
    }
}
