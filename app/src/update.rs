//! Перевірка нової версії на GitHub. Лише після натискання кнопки, лише читання, нічого не завантажує.

use serde::Serialize;
use std::sync::mpsc;
use std::time::Duration;
use windows::Foundation::Uri;
use windows::Web::Http::{HttpClient, HttpStatusCode};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, h, w};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Останній звичайний реліз: чернеток і попередніх випусків GitHub тут не віддає.
const LATEST: &HSTRING = h!("https://api.github.com/repos/NIKON942/device-hub/releases/latest");
/// Адреса стала: з відповіді сервера посилань не беремо.
const PAGE: PCWSTR = w!("https://github.com/NIKON942/device-hub/releases/latest");
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Update {
    /// Жодного релізу ще немає.
    None,
    Latest,
    Newer {
        version: String,
    },
}

/// Чекає на мережу, тож викликати поза головним потоком.
pub fn check() -> Result<Update, &'static str> {
    let (status, body) = fetch().map_err(|_| "update")?;
    match status {
        HttpStatusCode::Ok => compare(VERSION, &body).ok_or("update"),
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

fn compare(current: &str, body: &str) -> Option<Update> {
    let release: serde_json::Value = serde_json::from_str(body).ok()?;
    let latest = numbers(release["tag_name"].as_str()?)?;
    if latest <= numbers(current)? {
        return Some(Update::Latest);
    }
    let [major, minor, patch] = latest;
    Some(Update::Newer {
        version: format!("{major}.{minor}.{patch}"),
    })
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
        compare(current, &format!(r#"{{"tag_name":"{tag}"}}"#))
    }

    #[test]
    fn versions_compare_as_numbers() {
        let newer = |version: &str| {
            Some(Update::Newer {
                version: version.into(),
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
        assert_eq!(compare("0.1.0", "<html>"), None);
        assert_eq!(compare("0.1.0", "{}"), None);
    }

    #[test]
    fn own_version_can_be_compared() {
        assert!(numbers(VERSION).is_some());
    }
}
