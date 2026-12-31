//! Повна копія того, що в клавіатурі: прочитане через кабель і записане після того. Через донгл
//! прочитати нічого не можна, тож там це єдине джерело.

use hub_core::KeyboardDetails;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const SCHEMA: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    schema: u32,
    keyboard: KeyboardDetails,
}

pub struct Copy {
    file: Option<PathBuf>,
    pub now: KeyboardDetails,
}

impl Copy {
    pub fn new(folder: Option<&Path>) -> Self {
        let file = folder.map(|f| f.join("keyboard.json"));
        let now = file.as_deref().and_then(load).unwrap_or_default();
        Self { file, now }
    }

    /// Прочитане з клавіатури. Без диска воно так само правдиве, а запис однаково зберігає копію сам.
    pub fn learn(&mut self, now: KeyboardDetails) {
        if now != self.now && self.save(now.clone()).is_err() {
            self.now = now;
        }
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
            keyboard: next,
        };
        let mut out = fs::File::create(&temp)?;
        out.write_all(&serde_json::to_vec_pretty(&body)?)?;
        // Копія має пережити й раптове вимкнення посеред запису в клавіатуру.
        out.sync_all()?;
        drop(out);
        fs::rename(temp, file)?;
        self.now = body.keyboard;
        Ok(())
    }
}

fn load(path: &Path) -> Option<KeyboardDetails> {
    let file: File = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (file.schema == SCHEMA).then_some(file.keyboard)
}
