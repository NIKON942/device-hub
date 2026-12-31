//! Значок у треї та сповіщення Windows.

use super::palette::Palette;
use super::views;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Tray {
    owner: HWND,
    message: u32,
    icon: HICON,
}

fn copy(text: &str, to: &mut [u16]) {
    let room = to.len() - 1;
    let mut size = 0;
    for c in text.chars().take_while(|c| {
        size += c.len_utf16();
        size <= room
    }) {
        let start = to.iter().position(|x| *x == 0).unwrap_or(0);
        c.encode_utf16(&mut to[start..]);
    }
}

fn make_icon(dpi: u32, palette: &Palette) -> HICON {
    // SAFETY: бітові карти наші, після створення значка вони йому не потрібні.
    unsafe {
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16);
        let pixels = views::tray_icon(size, palette).bgra();
        let color = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast()));
        let mask = CreateBitmap(size, size, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

impl Tray {
    pub fn new(owner: HWND, message: u32) -> Self {
        Self {
            owner,
            message,
            icon: HICON::default(),
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.owner,
            uID: 1,
            ..Default::default()
        }
    }

    /// Показує або оновлює значок. Після перезапуску Провідника той самий виклик додає його знову.
    pub fn show(&mut self, tip: &str, dpi: u32, palette: &Palette) {
        let old = std::mem::replace(&mut self.icon, make_icon(dpi, palette));
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = self.message;
        data.hIcon = self.icon;
        copy(tip, &mut data.szTip);
        // SAFETY: структура заповнена, старий значок уже не показано.
        unsafe {
            if !Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() {
                let _ = Shell_NotifyIconW(NIM_ADD, &data);
            }
            let _ = DestroyIcon(old);
        }
    }

    pub fn notify(&self, title: &str, body: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        // Зважає на режим "Не турбувати".
        data.dwInfoFlags = NIIF_WARNING | NIIF_RESPECT_QUIET_TIME;
        copy(title, &mut data.szInfoTitle);
        copy(body, &mut data.szInfo);
        // SAFETY: структура заповнена.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: значок наш.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_and_keeps_the_final_zero() {
        let mut buffer = [0u16; 8];
        copy("Навушники", &mut buffer);
        assert_eq!(String::from_utf16_lossy(&buffer[..7]), "Навушни");
        assert_eq!(buffer[7], 0);
        // Символ із двох одиниць не розрізаємо.
        let mut buffer = [0u16; 4];
        copy("ab😀", &mut buffer);
        assert_eq!(buffer, [97, 98, 0, 0]);
    }
}
