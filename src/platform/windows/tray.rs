use super::*;
use windows_sys::Win32::UI::Shell::*;

pub struct Tray(NOTIFYICONDATAW);
impl Tray {
    pub fn new(hwnd: HWND, icon: HICON, name: &str) -> Self {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: icon,
            ..Default::default()
        };
        for (dest, ch) in data.szTip.iter_mut().zip(name.encode_utf16()) {
            *dest = ch
        }
        Self(data)
    }
    pub fn add(&self) -> bool {
        unsafe { Shell_NotifyIconW(NIM_ADD, &self.0) != 0 }
    }
    pub fn menu(&self) {
        unsafe {
            let hwnd = self.0.hWnd;
            let mut at = POINT::default();
            if GetCursorPos(&mut at) == 0 {
                return;
            }
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            AppendMenuW(menu, MF_STRING, panel::OPEN, w!("Настройки"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, panel::EXIT, w!("Выйти"));
            SetForegroundWindow(hwnd);
            TrackPopupMenu(menu, TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, null());
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.0);
        }
    }
}
