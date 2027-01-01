//! Остання записана підсвітка клавіатури: прочитати її з пристрою не можна.

use hub_core::{ChromaDetails, DeviceId};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const SCHEMA: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Body {
    schema: u32,
    light: ChromaDetails,
}

pub struct Copy {
    file: Option<PathBuf>,
    /// Без яскравості й режиму гри: їх клавіатура віддає сама.
    pub now: ChromaDetails,
}

impl Copy {
    pub fn new(folder: Option<&Path>, device: DeviceId) -> Self {
        let file = folder.map(|f| f.join(format!("{}.json", device.file_name())));
        let now = file.as_deref().and_then(load).unwrap_or_default();
        Self { file, now }
    }

    /// Спершу на диск, потім у пам'ять: інакше після збою вони б розійшлися.
    pub fn save(&mut self, next: ChromaDetails) -> io::Result<()> {
        let file = self.file.as_deref().ok_or(io::ErrorKind::NotFound)?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Файл, якого не вдалося прочитати, не затираємо мовчки.
        if file.exists() && load(file).is_none() {
            fs::copy(file, file.with_extension("broken.json"))?;
        }
        let temp = file.with_extension("tmp");
        let body = Body {
            schema: SCHEMA,
            light: next,
        };
        let mut out = File::create(&temp)?;
        out.write_all(&serde_json::to_vec_pretty(&body)?)?;
        out.sync_all()?;
        drop(out);
        fs::rename(temp, file)?;
        self.now = body.light;
        Ok(())
    }
}

fn load(path: &Path) -> Option<ChromaDetails> {
    let body: Body = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (body.schema == SCHEMA).then_some(body.light)
}

#[cfg(test)]
impl Copy {
    pub fn file_folder(&self) -> PathBuf {
        self.file.as_ref().unwrap().parent().unwrap().to_path_buf()
    }
}
