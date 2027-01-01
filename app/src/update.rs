//! Оновлення з GitHub Releases. Перевірка, завантаження і встановлення - кожне лише після натискання
//! кнопки. Інсталятор запускається, тільки якщо його підпис збігається з ключем у програмі.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use minisign_verify::{PublicKey, Signature};
use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use windows::Foundation::Uri;
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::Web::Http::{HttpClient, HttpCompletionOption, HttpStatusCode};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, h, w};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Останній звичайний реліз: чернеток і попередніх випусків GitHub тут не віддає.
const LATEST: &HSTRING = h!("https://api.github.com/repos/NIKON942/device-hub/releases/latest");
/// Адреса стала: з відповіді сервера посилань не беремо.
const PAGE: PCWSTR = w!("https://github.com/NIKON942/device-hub/releases/latest");
/// Звідси беремо файли версії, яку назвав GitHub: `v1.2.3/<файл>`.
const FILES: &str = "https://github.com/NIKON942/device-hub/releases/download";
/// Відкритий ключ підпису. Порожній - ключа ще немає, і програма лише відкриває сторінку релізу.
const KEY: &str = include_str!("../update.pub");
/// Стільки чекаємо на кожну відповідь і на кожен шматок файла.
const PATIENCE: Duration = Duration::from_secs(15);
const MAX_SIGNATURE: usize = 16 * 1024;
const MAX_INSTALLER: usize = 128 * 1024 * 1024;
const CHUNK: u32 = 64 * 1024;

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Update {
    /// Жодного релізу ще немає.
    None,
    Latest,
    Newer {
        version: String,
        /// Чи може програма встановити її сама.
        install: bool,
    },
}

/// Перебіг встановлення для вікна.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "camelCase")]
pub enum Progress {
    Loading {
        percent: u8,
    },
    /// Програма ще пише в пристрій.
    Waiting,
    Installing,
}

/// Портативну копію та власну збірку інсталятор не замінить: він ставить лише в папку встановленої.
pub fn can_install() -> bool {
    let installed = || {
        let program = std::env::current_exe().ok()?;
        Some(program.with_file_name("uninstall.exe").is_file())
    };
    !KEY.trim().is_empty() && !hub_core::settings::is_portable() && installed() == Some(true)
}

/// Чекає на мережу, тож викликати поза головним потоком.
pub fn check(install: bool) -> Result<Update, &'static str> {
    let (status, body) = fetch().map_err(|_| "update")?;
    match status {
        HttpStatusCode::Ok => compare(VERSION, &body, install).ok_or("update"),
        HttpStatusCode::NotFound => Ok(Update::None),
        _ => Err("update"),
    }
}

fn fetch() -> windows::core::Result<(HttpStatusCode, String)> {
    let client = HttpClient::new()?;
    // GitHub вимагає назву клієнта. Нічого про комп'ютер чи власника в запиті немає.
    let agent = client.DefaultRequestHeaders()?.UserAgent()?;
    agent.TryParseAdd(h!("device-hub"))?;
    let request = client.GetAsync(&Uri::CreateUri(LATEST)?)?;
    let (tx, rx) = mpsc::channel();
    request.when(move |reply| {
        let _ = tx.send(reply);
    })?;
    let Ok(reply) = rx.recv_timeout(PATIENCE) else {
        let _ = request.Cancel();
        return Err(windows::Win32::Foundation::E_ABORT.into());
    };
    let reply = reply?;
    let body = reply.Content()?.ReadAsStringAsync()?.join()?;
    Ok((reply.StatusCode()?, body.to_string_lossy()))
}

fn compare(current: &str, body: &str, install: bool) -> Option<Update> {
    let release: serde_json::Value = serde_json::from_str(body).ok()?;
    let latest = numbers(release["tag_name"].as_str()?)?;
    if latest <= numbers(current)? {
        return Some(Update::Latest);
    }
    let [major, minor, patch] = latest;
    Some(Update::Newer {
        version: format!("{major}.{minor}.{patch}"),
        install,
    })
}

/// Перевірений інсталятор. Поки файл відкрито, інша програма його не підмінить.
pub struct Ready {
    path: PathBuf,
    _held: File,
}

/// Завантажує інсталятор цієї версії та звіряє підпис. Нічого не запускає.
pub fn download(version: &str, tell: &dyn Fn(Progress)) -> Result<Ready, &'static str> {
    let folder = std::env::temp_dir().join("DeviceHub-update");
    download_from(FILES, KEY, &folder, version, tell)
}

fn download_from(
    from: &str,
    key: &str,
    folder: &Path,
    version: &str,
    tell: &dyn Fn(Progress),
) -> Result<Ready, &'static str> {
    // Номер стане частиною адреси та назви файла, тож лише числа. І лише новіший за нинішній.
    let [major, minor, patch] = numbers(version)
        .filter(|new| numbers(VERSION).is_some_and(|now| *new > now))
        .ok_or("update")?;
    let version = format!("{major}.{minor}.{patch}");
    let name = format!("DeviceHub-{version}-setup.exe");
    let url = format!("{from}/v{version}/{name}");
    // Спершу підпис: без нього інсталятор не потрібен.
    let signature = bytes(&format!("{url}.sig"), MAX_SIGNATURE, &|_| {})?;
    let installer = bytes(&url, MAX_INSTALLER, &|percent| {
        tell(Progress::Loading { percent });
    })?;
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).map_err(|_| "updateDisk")?;
    let path = folder.join(name);
    std::fs::write(&path, installer).map_err(|_| "updateDisk")?;
    // Звіряємо те, що вже лежить на диску й чого ніхто не змінить, доки файл відкрито.
    let mut held = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&path)
        .map_err(|_| "updateDisk")?;
    let mut installer = vec![];
    held.read_to_end(&mut installer).map_err(|_| "updateDisk")?;
    if !is_signed(key, &signature, &installer, &version) {
        drop(held);
        let _ = std::fs::remove_file(&path);
        return Err("updateSignature");
    }
    Ok(Ready { path, _held: held })
}

/// Чи підписано саме ці байти нашим ключем і саме для цієї версії: інакше під новим номером можна
/// було б підсунути старий інсталятор.
fn is_signed(key: &str, signature: &[u8], file: &[u8], version: &str) -> bool {
    let text = |coded: &[u8]| {
        let plain = BASE64_STANDARD.decode(coded.trim_ascii()).ok()?;
        String::from_utf8(plain).ok()
    };
    let check = || {
        let key = PublicKey::decode(&text(key.as_bytes())?).ok()?;
        let signature = Signature::decode(&text(signature)?).ok()?;
        key.verify(file, &signature, false).ok()?;
        let comment = signature.trusted_comment();
        let mut versions = comment
            .split('\t')
            .filter_map(|part| part.strip_prefix("version:"));
        Some(versions.next() == Some(version) && versions.next().is_none())
    };
    check() == Some(true)
}

impl Ready {
    /// Запускає інсталятор без вікон. Він замінить файли й відкриє програму знову, тож після цього
    /// треба одразу завершитися.
    pub fn launch(self) -> Result<(), &'static str> {
        std::process::Command::new(&self.path)
            .args(["/S", "/UPDATE", "/R"])
            .current_dir(std::env::temp_dir())
            .spawn()
            .map(|_| ())
            .map_err(|_| "updateStart")
    }
}

/// Файл із мережі, не більший за `limit`. `tell` отримує відсотки, коли розмір відомо.
fn bytes(url: &str, limit: usize, tell: &dyn Fn(u8)) -> Result<Vec<u8>, &'static str> {
    read(url, limit, tell)
        .map_err(|_| "updateLoad")?
        .ok_or("updateLoad")
}

/// Відповідь операції Windows або помилка, якщо чекати задовго.
macro_rules! within {
    ($operation:expr) => {{
        let operation = $operation;
        let (tx, rx) = mpsc::channel();
        operation.when(move |_| {
            let _ = tx.send(());
        })?;
        match rx.recv_timeout(PATIENCE) {
            Ok(()) => operation.GetResults()?,
            Err(_) => {
                let _ = operation.Cancel();
                return Err(windows::Win32::Foundation::E_ABORT.into());
            }
        }
    }};
}

/// `None` - немає файла, він завеликий або обірваний.
fn read(url: &str, limit: usize, tell: &dyn Fn(u8)) -> windows::core::Result<Option<Vec<u8>>> {
    let client = HttpClient::new()?;
    let agent = client.DefaultRequestHeaders()?.UserAgent()?;
    agent.TryParseAdd(h!("device-hub"))?;
    let url = Uri::CreateUri(&HSTRING::from(url))?;
    let reply =
        within!(client.GetWithOptionAsync(&url, HttpCompletionOption::ResponseHeadersRead)?);
    if reply.StatusCode()? != HttpStatusCode::Ok {
        return Ok(None);
    }
    let content = reply.Content()?;
    let size = content.Headers()?.ContentLength();
    let size = size.and_then(|s| s.Value()).ok().map(|s| s as usize);
    if size.is_some_and(|size| size > limit) {
        return Ok(None);
    }
    let stream = within!(content.ReadAsInputStreamAsync()?);
    let (mut all, mut told) = (vec![], None);
    loop {
        let buffer = Buffer::Create(CHUNK)?;
        let part = within!(stream.ReadAsync(&buffer, CHUNK, InputStreamOptions::Partial)?);
        let mut piece = vec![0; part.Length()? as usize];
        if piece.is_empty() {
            break;
        }
        DataReader::FromBuffer(&part)?.ReadBytes(&mut piece)?;
        all.extend(piece);
        if all.len() > limit {
            return Ok(None);
        }
        let percent = size.map(|size| (all.len() * 100 / size.max(1)).min(100) as u8);
        if percent != told {
            told = percent;
            tell(percent.unwrap_or(0));
        }
    }
    Ok((!all.is_empty() && size.is_none_or(|size| size == all.len())).then_some(all))
}

/// `v1.2.3` або `1.2.3`. Іншого запису не вгадуємо.
fn numbers(tag: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = tag
        .strip_prefix('v')
        .unwrap_or(tag)
        .split('.')
        .map(|part| part.parse().ok())
        .collect();
    parts?.try_into().ok()
}

/// Відкриває сторінку останнього релізу в браузері.
pub fn open_page() -> Result<(), &'static str> {
    // SAFETY: усі рядки сталі.
    let result = unsafe { ShellExecuteW(None, w!("open"), PAGE, None, None, SW_SHOWNORMAL) };
    // Так ця функція повідомляє про успіх.
    if result.0 as usize > 32 {
        Ok(())
    } else {
        Err("browser")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn against(current: &str, tag: &str) -> Option<Update> {
        compare(current, &format!(r#"{{"tag_name":"{tag}"}}"#), true)
    }

    #[test]
    fn versions_compare_as_numbers() {
        let newer = |version: &str| {
            Some(Update::Newer {
                version: version.into(),
                install: true,
            })
        };
        assert_eq!(against("0.9.0", "v0.10.0"), newer("0.10.0"));
        assert_eq!(against("0.1.0", "1.0.0"), newer("1.0.0"));
        assert_eq!(against("0.1.0", "v0.1.0"), Some(Update::Latest));
        // Власна збірка може бути новішою за реліз.
        assert_eq!(against("0.2.0", "v0.1.9"), Some(Update::Latest));
    }

    #[test]
    fn unclear_replies_are_errors_not_guesses() {
        for tag in ["", "nightly", "v1.2", "v1.2.3-beta", "v1.2.3.4"] {
            assert_eq!(against("0.1.0", tag), None, "{tag}");
        }
        assert_eq!(compare("0.1.0", "<html>", true), None);
        assert_eq!(compare("0.1.0", "{}", true), None);
    }

    /// Одноразова пара, зроблена `tauri signer` лише для цих тестів. Закритої половини немає.
    const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDcwRUVDQkYyRTU4RDFGNzYKUldSMkg0M2w4c3Z1Y0xlUWk1U3VmWDRNc1hGMDVpV2hUM2ZjcVZ5MjNqMDczR0ZTalVYU3ZXdWMK";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSMkg0M2w4c3Z1Y0o2ejJxYWM2bFRaT095R055TVJZMWRuVHlWMjUvTEdyRTJPL1I2RzYrM1hJdVNZaHFiTEtNMlBJTitmQ0ZUMFVCVDltN2dRQ3JnQkh5VU5QMk9tdVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4ODAyMTQ3CWZpbGU6dC5leGUJdmVyc2lvbjo5LjguNwpManFMOTUyYlZnWStkOXdsbENxU0ZPU3BXYnVFNVBaTXgrRkZyMDVzTjkwSURrZFpWdUxPU0JXUjVsVHFsY2xwRzlrY0xtWU1tU3oxTlR2YzFHTWxCQT09Cg==";
    const FILE: &[u8] = b"pretend installer";

    #[test]
    fn only_our_signature_for_this_file_and_version_is_taken() {
        let sign = SIGNATURE.as_bytes();
        assert!(is_signed(TEST_KEY, sign, FILE, "9.8.7"));
        // Інший файл, інша версія, інший ключ, зіпсований підпис.
        assert!(!is_signed(TEST_KEY, sign, b"pretend installeR", "9.8.7"));
        assert!(!is_signed(TEST_KEY, sign, FILE, "9.8.8"));
        assert!(!is_signed(TEST_KEY, b"", FILE, "9.8.7"));
        assert!(!is_signed("", sign, FILE, "9.8.7"));
        // Номер у підписі теж захищено: переписати його не можна.
        let text = String::from_utf8(BASE64_STANDARD.decode(SIGNATURE).unwrap()).unwrap();
        let forged = BASE64_STANDARD.encode(text.replace("9.8.7", "9.9.9"));
        assert!(!is_signed(TEST_KEY, forged.as_bytes(), FILE, "9.9.9"));
    }

    /// Відповідає на кожен запит файлом із цього списку або 404.
    fn server(files: Vec<(&'static str, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                let path = first.split(' ').nth(1).unwrap();
                let found = files.iter().find(|(name, _)| *name == path);
                let (status, body) = match found {
                    Some((_, body)) => ("200 OK", &body[..]),
                    None => ("404 Not Found", &b"no"[..]),
                };
                let size = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(&[head.as_bytes(), body].concat());
            }
        });
        address
    }

    fn get(name: &str, file: &[u8], version: &str) -> (Result<Ready, &'static str>, PathBuf) {
        const PATH: &str = "/v9.8.7/DeviceHub-9.8.7-setup.exe";
        const SIG: &str = "/v9.8.7/DeviceHub-9.8.7-setup.exe.sig";
        let from = server(vec![(PATH, file.into()), (SIG, SIGNATURE.into())]);
        let folder = std::env::temp_dir().join(format!("device-hub-test-{name}"));
        let result = download_from(&from, TEST_KEY, &folder, version, &|_| {});
        (result, folder)
    }

    #[test]
    fn a_signed_installer_is_kept_and_cannot_be_replaced() {
        let (ready, folder) = get("good", FILE, "9.8.7");
        let ready = ready.ok().unwrap();
        assert_eq!(std::fs::read(&ready.path).unwrap(), FILE);
        assert!(std::fs::write(&ready.path, "other").is_err());
        drop(ready);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_changed_or_missing_installer_never_stays() {
        let (bad, folder) = get("bad", b"something else", "9.8.7");
        assert_eq!(bad.err(), Some("updateSignature"));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(get("none", FILE, "9.8.8").0.err(), Some("updateLoad"));
        // Не новіша й незрозуміла версії не доходять навіть до мережі.
        for version in [VERSION, "0.0.1", "../9.8.7", ""] {
            assert_eq!(get("old", FILE, version).0.err(), Some("update"));
        }
    }

    /// Запускає `scripts/release.py`: чи прийме програма щойно зібраний інсталятор.
    #[test]
    #[ignore = "needs a built release in target/dist"]
    fn the_release_is_signed() {
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/dist");
        let setup = dist.join(format!("DeviceHub-{VERSION}-setup.exe"));
        let signature = std::fs::read(format!("{}.sig", setup.display())).unwrap();
        let installer = std::fs::read(setup).unwrap();
        assert!(is_signed(KEY, &signature, &installer, VERSION));
    }

    #[test]
    fn the_key_in_the_program_is_empty_or_good() {
        let key = KEY.trim();
        let text = BASE64_STANDARD.decode(key).unwrap();
        assert!(key.is_empty() || PublicKey::decode(&String::from_utf8(text).unwrap()).is_ok());
    }

    #[test]
    fn own_version_can_be_compared() {
        assert!(numbers(VERSION).is_some());
    }
}
