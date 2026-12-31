//! Вікно програми. Створюється, коли його відкривають, і знищується при закритті,
//! щоб WebView2 не займав пам'ять постійно.

use crate::hub::Hub;
use crate::shell::{Page, Palette, apps_are_light};
use hub_core::settings::Settings;
use hub_core::themes::SYSTEM;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute};

const LABEL: &str = "main";

/// `None` - заголовок і вікна вибору самі йдуть за Windows.
fn theme_of(settings: &Settings) -> Option<tauri::Theme> {
    if settings.theme == SYSTEM {
        return None;
    }
    let dark = settings.window_theme(apps_are_light()).dark;
    Some(if dark {
        tauri::Theme::Dark
    } else {
        tauri::Theme::Light
    })
}

pub fn open(app: &AppHandle, hub: &Hub, page: Page) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return app.emit("page", page.name());
    }
    let settings = hub.settings();
    let back = Palette::from(settings.window_theme(apps_are_light()))
        .bg
        .to_color_u8();
    let url = WebviewUrl::App(PathBuf::from(format!("index.html#{}", page.name())));
    let mut builder = WebviewWindowBuilder::new(app, LABEL, url)
        .title("Device Hub")
        .inner_size(1000.0, 700.0)
        .min_inner_size(900.0, 600.0)
        .theme(theme_of(&settings))
        // Без цього вікно блимає білим, доки сторінка не намалювалася.
        .background_color(tauri::window::Color(
            back.red(),
            back.green(),
            back.blue(),
            255,
        ));
    if let Some(dir) = std::env::var_os("HUB_DATA_DIR") {
        builder = builder.data_directory(PathBuf::from(dir).join("webview"));
    }
    let window = builder.build()?;
    paint_caption(&window, &settings);
    window.set_focus()
}

/// Застосовує тему до вже відкритого вікна.
pub fn apply_theme(app: &AppHandle, settings: &Settings) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_theme(theme_of(settings));
        paint_caption(&window, settings);
    }
}

/// Заголовок лишається рідним (розкладки Windows, кнопки), але кольору бокового меню.
pub fn paint_caption(window: &WebviewWindow, settings: &Settings) {
    let Ok(hwnd) = window.hwnd() else { return };
    let palette = Palette::from(settings.window_theme(apps_are_light()));
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, palette.bg),
        (DWMWA_TEXT_COLOR, palette.text),
    ] {
        let c = color.to_color_u8();
        let value = COLORREF(u32::from_le_bytes([c.red(), c.green(), c.blue(), 0]));
        // SAFETY: розмір відповідає типу значення; на старіших Windows просто поверне помилку.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&raw const value).cast(),
                size_of::<COLORREF>() as u32,
            )
        };
    }
}
