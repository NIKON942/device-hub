//! Налаштування програми: один JSON із номером версії схеми та резервною копією.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
const FILE: &str = "settings.json";
const BACKUP: &str = "settings.bak.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lang {
    #[default]
    Uk,
    En,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema: u32,
    pub theme: Theme,
    pub language: Lang,
    /// Блок на панелі завдань.
    pub block: bool,
    /// Відступ блока від лівого краю панелі в логічних пікселях. `None` - вибрати самому.
    pub block_offset: Option<i32>,
    pub low_battery: bool,
    pub low_thresholds: Vec<u8>,
    /// Клавіатуру вже бачили через кабель, тож донгл можна вважати її донглом.
    pub keyboard_seen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            theme: Theme::System,
            language: Lang::Uk,
            block: true,
            block_offset: None,
            low_battery: true,
            low_thresholds: vec![20, 10],
            keyboard_seen: false,
        }
    }
}

pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Пошкоджений файл не губиться: беремо резервну копію, а його відкладаємо як `settings.broken.json`.
    /// Файл новішої версії теж відкладаємо, щоб не перезаписати.
    pub fn load(&self) -> Settings {
        let main = self.folder.join(FILE);
        match read(&main) {
            Read::Good(s) => return s,
            Read::Missing => {}
            Read::Broken => drop(fs::copy(&main, self.folder.join("settings.broken.json"))),
            Read::Newer(v) => {
                let _ = fs::copy(&main, self.folder.join(format!("settings.v{v}.json")));
                return Settings::default();
            }
        }
        match read(&self.folder.join(BACKUP)) {
            Read::Good(s) => s,
            _ => Settings::default(),
        }
    }

    /// Пише через тимчасовий файл, щоб збій посеред запису не лишив половину.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let (main, temp) = (self.folder.join(FILE), self.folder.join("settings.tmp"));
        fs::write(&temp, serde_json::to_vec_pretty(settings)?)?;
        if matches!(read(&main), Read::Good(_)) {
            fs::copy(&main, self.folder.join(BACKUP))?;
        }
        fs::rename(temp, main)
    }
}

enum Read {
    Good(Settings),
    Missing,
    Broken,
    Newer(u32),
}

fn read(path: &Path) -> Read {
    let Ok(bytes) = fs::read(path) else {
        return Read::Missing;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Read::Broken;
    };
    match value["schema"].as_u64() {
        Some(v) if v > SCHEMA as u64 => Read::Newer(v as u32),
        Some(_) => serde_json::from_value(value).map_or(Read::Broken, Read::Good),
        None => Read::Broken,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Папка у `target`, щоб тести нічого не лишали поза проєктом.
    fn store(name: &str) -> Store {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-settings")
            .join(name);
        let _ = fs::remove_dir_all(&folder);
        Store::new(folder)
    }

    fn dark() -> Settings {
        Settings {
            theme: Theme::Dark,
            ..Settings::default()
        }
    }

    #[test]
    fn round_trip_and_defaults() {
        let s = store("round");
        assert_eq!(s.load(), Settings::default());
        s.save(&dark()).unwrap();
        assert_eq!(s.load(), dark());
    }

    #[test]
    fn a_broken_file_falls_back_to_the_backup() {
        let s = store("broken");
        s.save(&dark()).unwrap();
        s.save(&Settings {
            language: Lang::En,
            ..dark()
        })
        .unwrap();
        fs::write(s.folder.join(FILE), "{ oops").unwrap();
        assert_eq!(s.load(), dark());
        assert!(s.folder.join("settings.broken.json").exists());
    }

    #[test]
    fn a_broken_file_never_replaces_a_good_backup() {
        let s = store("backup");
        s.save(&dark()).unwrap();
        s.save(&dark()).unwrap();
        fs::write(s.folder.join(FILE), "{ oops").unwrap();
        s.save(&Settings::default()).unwrap();
        assert!(matches!(read(&s.folder.join(BACKUP)), Read::Good(b) if b == dark()));
    }

    #[test]
    fn a_newer_file_is_set_aside() {
        let s = store("newer");
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(s.folder.join(FILE), r#"{"schema":9,"theme":"neon"}"#).unwrap();
        assert_eq!(s.load(), Settings::default());
        assert!(s.folder.join("settings.v9.json").exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let s = store("fields");
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(
            s.folder.join(FILE),
            r#"{"schema":1,"theme":"dark","old":1}"#,
        )
        .unwrap();
        assert_eq!(s.load(), dark());
    }
}
