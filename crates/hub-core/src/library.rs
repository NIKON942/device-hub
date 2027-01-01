//! Бібліотека картинок і гіфок для екрана клавіатури: самі файли власника, обрізання й мініатюра.
//! Лежить поруч із налаштуваннями, у клавіатуру звідси нічого не йде.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

const SCHEMA: u32 = 1;
const MAX_ITEMS: usize = 200;
/// Найбільший файл. Гіфка, довша за екран, однаково обріжеться.
pub const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_THUMB: usize = 64 * 1024;
const MAX_NAME: usize = 200;

/// Видима частина, як у перегляді: масштаб і який край видно.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}

impl Crop {
    fn is_good(&self) -> bool {
        (0.0..=4.0).contains(&self.zoom)
            && (0.0..=1.0).contains(&self.x)
            && (0.0..=1.0).contains(&self.y)
    }
}

/// Те, що інтерфейс каже про картинку.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    /// MIME, наприклад `image/gif`.
    pub kind: String,
    pub crop: Crop,
    /// Мініатюра: `data:image/...`.
    pub thumb: String,
}

impl Entry {
    fn is_good(&self) -> bool {
        self.name.chars().count() <= MAX_NAME
            && self.kind.starts_with("image/")
            && self.crop.is_good()
            && self.thumb.len() <= MAX_THUMB
            && self.thumb.starts_with("data:image/")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    #[serde(flatten)]
    pub entry: Entry,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    schema: u32,
    items: Vec<Item>,
}

pub struct Library {
    folder: PathBuf,
}

/// Помилки - коди з ключами `error.<код>`.
const FAILED: &str = "library";
const FULL: &str = "libraryFull";
const BIG: &str = "libraryBig";

impl Library {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn file(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id}.bin"))
    }

    /// Список, якого не вдалося прочитати, - помилка, а не порожня бібліотека: інакше наступне
    /// збереження мовчки стерло б його.
    fn load(&self) -> Result<Vec<Item>, &'static str> {
        let bytes = match fs::read(self.folder.join("index.json")) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err(FAILED),
        };
        let index: Index = serde_json::from_slice(&bytes).map_err(|_| FAILED)?;
        if index.schema == SCHEMA {
            Ok(index.items)
        } else {
            Err(FAILED)
        }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        let put = || {
            fs::create_dir_all(&self.folder)?;
            let temp = self.folder.join("new.tmp");
            fs::write(&temp, bytes)?;
            fs::rename(temp, self.folder.join(name))
        };
        put().map_err(|_: io::Error| FAILED)
    }

    fn save(&self, items: Vec<Item>) -> Result<(), &'static str> {
        let schema = SCHEMA;
        let index = serde_json::to_vec_pretty(&Index { schema, items }).map_err(|_| FAILED)?;
        self.write("index.json", &index)
    }

    /// Від найновішої.
    pub fn list(&self) -> Result<Vec<Item>, &'static str> {
        let mut items = self.load()?;
        items.reverse();
        Ok(items)
    }

    /// Додає файл. Такий самий, що вже є, вдруге не зберігає, лише оновлює його обрізання.
    pub fn add(&self, entry: Entry, bytes: &[u8]) -> Result<u64, &'static str> {
        if bytes.len() > MAX_FILE {
            return Err(BIG);
        }
        if bytes.is_empty() || !entry.is_good() {
            return Err(FAILED);
        }
        let mut items = self.load()?;
        let same = |i: &&Item| {
            let file = self.file(i.id);
            let size = fs::metadata(&file).map(|m| m.len());
            size.is_ok_and(|s| s == bytes.len() as u64) && fs::read(file).is_ok_and(|b| b == bytes)
        };
        if let Some(id) = items.iter().find(same).map(|i| i.id) {
            self.change(id, entry)?;
            return Ok(id);
        }
        if items.len() >= MAX_ITEMS {
            return Err(FULL);
        }
        let id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        self.write(&format!("{id}.bin"), bytes)?;
        items.push(Item { id, entry });
        self.save(items)?;
        Ok(id)
    }

    /// Нове обрізання того самого файла.
    pub fn change(&self, id: u64, entry: Entry) -> Result<(), &'static str> {
        if !entry.is_good() {
            return Err(FAILED);
        }
        let mut items = self.load()?;
        let item = items.iter_mut().find(|i| i.id == id).ok_or(FAILED)?;
        item.entry = entry;
        self.save(items)
    }

    pub fn read(&self, id: u64) -> Result<Vec<u8>, &'static str> {
        fs::read(self.file(id)).map_err(|_| FAILED)
    }

    /// Спершу зі списку: зайвий файл кращий за запис без файла.
    pub fn remove(&self, id: u64) -> Result<(), &'static str> {
        let mut items = self.load()?;
        items.retain(|i| i.id != id);
        self.save(items)?;
        let _ = fs::remove_file(self.file(id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn entry(name: &str, zoom: f64) -> Entry {
        Entry {
            name: name.into(),
            kind: "image/gif".into(),
            crop: Crop {
                zoom,
                x: 0.5,
                y: 0.5,
            },
            thumb: "data:image/png;base64,AAAA".into(),
        }
    }

    fn library(name: &str) -> Library {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-library")
            .join(name);
        let _ = fs::remove_dir_all(&folder);
        Library::new(folder)
    }

    #[test]
    fn pictures_are_kept_changed_and_removed() {
        let l = library("keep");
        assert_eq!(l.list(), Ok(vec![]));
        let (a, b) = (
            l.add(entry("a", 1.0), b"one").unwrap(),
            l.add(entry("b", 1.0), b"two").unwrap(),
        );
        // Той самий файл лише міняє обрізання.
        assert_eq!(l.add(entry("a", 2.0), b"one"), Ok(a));
        let all = l.list().unwrap();
        assert_eq!(all.iter().map(|i| i.id).collect::<Vec<_>>(), [b, a]);
        assert_eq!(all[1].entry.crop.zoom, 2.0);
        assert_eq!(l.read(a).unwrap(), b"one");
        l.remove(a).unwrap();
        assert_eq!(l.read(a), Err(FAILED));
        assert_eq!(l.list().unwrap().len(), 1);
    }

    #[test]
    fn nothing_odd_gets_in_and_a_broken_list_is_not_replaced() {
        let l = library("odd");
        assert_eq!(l.add(entry("a", 9.0), b"x"), Err(FAILED));
        assert_eq!(l.add(entry("a", 1.0), b""), Err(FAILED));
        assert_eq!(l.add(entry("a", 1.0), &vec![0; MAX_FILE + 1]), Err(BIG));
        let text = Entry {
            kind: "text/html".into(),
            ..entry("a", 1.0)
        };
        assert_eq!(l.add(text, b"x"), Err(FAILED));
        l.add(entry("a", 1.0), b"x").unwrap();
        fs::write(l.folder.join("index.json"), "{").unwrap();
        assert_eq!(l.add(entry("b", 1.0), b"y"), Err(FAILED));
        assert_eq!(l.remove(1), Err(FAILED));
        assert_eq!(l.read(1).unwrap(), b"x");
    }
}
