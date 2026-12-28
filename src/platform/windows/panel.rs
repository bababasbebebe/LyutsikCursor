//! Native tab-order controls. The banner is our own precomposed portrait.
use super::*;
use lyutsik::{
    animation::Act,
    model::Model,
    profile::Profile,
    render::{Canvas, Painter, Scaler},
};
use settings::Settings;
use surface::{Surface, BLEND};
use windows_sys::Win32::UI::Controls::*;

pub const ENABLE: usize = 10;
pub const LOGIN: usize = 11;
pub const SLIDER: usize = 12;
pub const DONE: usize = 13;
pub const OPEN: usize = 14;
pub const EXIT: usize = 15;
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const WIDTH: i32 = 396;
const ERROR_WIDTH: i32 = 345;
// CommCtrl.h defines this as WM_USER, with no offset.
const TBM_GETPOS: u32 = WM_USER;
const BG: u32 = 0x00f2f7fa;
const TEXT: u32 = 0x002f322b;
const TEAL: u32 = 0x00586b1b;

struct Font(HFONT);
impl Font {
    fn new(height: i32, weight: i32) -> Self {
        Self(unsafe {
            CreateFontW(
                -height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe UI"),
            )
        })
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
fn px(dpi: u32, x: i32) -> i32 {
    (x * dpi as i32 + 48) / 96
}

// Measure the actual localized message at the current DPI. A Windows file
// error can take several more lines than a short JSON diagnostic.
unsafe fn error_height(label: HWND, font: &Font, dpi: u32) -> i32 {
    if label.is_null() {
        return 0;
    }
    let mut text = vec![0; GetWindowTextLengthW(label) as usize + 1];
    let len = GetWindowTextW(label, text.as_mut_ptr(), text.len() as i32);
    let dc = GetDC(label);
    if dc.is_null() {
        return 120;
    }
    let old = SelectObject(dc, font.0);
    let mut rect = RECT {
        right: px(dpi, ERROR_WIDTH),
        ..Default::default()
    };
    let height = DrawTextW(
        dc,
        text.as_ptr(),
        len,
        &mut rect,
        DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    ReleaseDC(label, dc);
    if height <= 0 {
        return 120;
    }
    // Round up when converting the measured pixels back to layout units.
    (height as u32 * 96).div_ceil(dpi) as i32 + 4
}

#[test]
fn profile_error_reserves_every_line_at_each_dpi() {
    let message = wide("cat.json — Не удалось открыть файл\nПроцесс не может получить\nдоступ к файлу, так как он\nзанят другим процессом.\nКод ошибки 32");
    unsafe {
        let label = CreateWindowExW(
            0,
            w!("STATIC"),
            message.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!label.is_null());
        for dpi in [96, 120, 144, 192, 288] {
            let font = Font::new(px(dpi, 17), 400);
            let height = px(dpi, error_height(label, &font, dpi));
            let dc = GetDC(label);
            assert!(!dc.is_null());
            let previous = SelectObject(dc, font.0);
            let mut metrics = TEXTMETRICW::default();
            assert_ne!(GetTextMetricsW(dc, &mut metrics), 0);
            SelectObject(dc, previous);
            ReleaseDC(label, dc);
            let minimum = 5 * metrics.tmHeight;
            println!("profile error dpi={dpi} height={height} expected at least {minimum} px");
            assert!(height >= minimum);
            assert_eq!(error_height(null_mut(), &font, dpi), 0);
        }
        DestroyWindow(label);
    }
}

pub struct Panel {
    pub window: HWND,
    enable: HWND,
    login: HWND,
    slider: HWND,
    value: HWND,
    done: HWND,
    exit: HWND,
    error: HWND,
    font: Option<Font>,
    banner: Option<Box<Surface>>,
}
impl Panel {
    pub fn create(
        instance: HINSTANCE,
        class: PCWSTR,
        profile: &Profile,
        error: Option<&str>,
    ) -> Option<Self> {
        unsafe {
            let window = CreateWindowExW(
                0,
                class,
                wide(&profile.name).as_ptr(),
                STYLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                400,
                400,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                return None;
            }
            let control = |class, label: &str, id: usize, style: u32| {
                CreateWindowExW(
                    0,
                    class,
                    wide(label).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    1,
                    1,
                    window,
                    id as HMENU,
                    instance,
                    null(),
                )
            };
            let check = WS_TABSTOP | BS_AUTOCHECKBOX as u32;
            let button = w!("BUTTON");
            let enable = control(button, "Показывать кота", ENABLE, check);
            let login = control(button, "Запускать при входе в Windows", LOGIN, check);
            let slider = control(TRACKBAR_CLASSW, "Размер", SLIDER, WS_TABSTOP | TBS_NOTICKS);
            let value = control(w!("STATIC"), "", 16, 0);
            let exit = control(button, "Выйти", EXIT, WS_TABSTOP);
            let done = control(button, "Готово", DONE, WS_TABSTOP | BS_DEFPUSHBUTTON as u32);
            let has_error = error.is_some();
            let error = if let Some(reason) = error {
                control(w!("STATIC"), reason, 17, 0x80)
            } else {
                null_mut()
            };
            let panel = Self {
                window,
                enable,
                login,
                slider,
                value,
                done,
                exit,
                error,
                font: None,
                banner: None,
            };
            if (has_error && error.is_null())
                || [enable, login, slider, value, exit, done]
                    .iter()
                    .any(|h| h.is_null())
            {
                return None;
            }
            SendMessageW(slider, TBM_SETRANGEMIN, 0, 50);
            SendMessageW(slider, TBM_SETRANGEMAX, 1, 150);
            SendMessageW(slider, TBM_SETPAGESIZE, 0, 5);
            Some(panel)
        }
    }

    pub fn layout(&mut self, profile: &Profile, s: &Settings, center: bool) {
        unsafe {
            let dpi = GetDpiForWindow(self.window).max(96);
            let n = |x| px(dpi, x);
            let font = Font::new(n(17), 400);
            let extra = error_height(self.error, &font, dpi);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: n(WIDTH),
                bottom: n(375 + extra),
            };
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            let mut area = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST),
                &mut area,
            );
            let a = area.rcWork;
            let mut prev = RECT::default();
            GetWindowRect(self.window, &mut prev);
            let x = if center {
                (a.left + a.right - w) / 2
            } else {
                prev.left
            };
            let y = if center {
                (a.top + a.bottom - h) / 2
            } else {
                prev.top
            };
            SetWindowPos(
                self.window,
                null_mut(),
                x.min(a.right - w).max(a.left),
                y.min(a.bottom - h).max(a.top),
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let place = |ctrl, x, y, w, h| {
                SendMessageW(ctrl, WM_SETFONT, font.0 as WPARAM, 0);
                MoveWindow(ctrl, n(x), n(y), n(w), n(h), 1);
            };
            place(self.enable, 29, 127, 339, 33);
            place(self.login, 29, 168, 339, 33);
            place(self.value, 29, 216, 339, 28);
            place(self.slider, 23, 248, 350, 43);
            if extra > 0 {
                place(self.error, 27, 291, ERROR_WIDTH, extra);
            }
            place(self.exit, 27, 307 + extra, 119, 42);
            place(self.done, 158, 307 + extra, 211, 42);
            self.font = Some(font);
            self.sync(s);
            self.header(profile, s);
        }
    }
    pub fn sync(&self, s: &Settings) {
        unsafe {
            SendMessageW(self.enable, BM_SETCHECK, s.enabled as usize, 0);
            SendMessageW(self.login, BM_SETCHECK, s.startup as usize, 0);
            SendMessageW(self.slider, TBM_SETPOS, 1, s.size as isize);
            SetWindowTextW(
                self.value,
                wide(&format!("Размер     {} %", s.size)).as_ptr(),
            );
        }
    }
    pub fn size(&self) -> u32 {
        unsafe { SendMessageW(self.slider, TBM_GETPOS, 0, 0) as u32 }
    }
    pub fn show(&self) {
        unsafe {
            ShowWindow(self.window, SW_RESTORE);
            if IsWindowVisible(self.window) == 0 {
                ShowWindow(self.window, SW_SHOW);
            }
            SetForegroundWindow(self.window);
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.enable);
        }
    }
    pub fn header(&mut self, p: &Profile, s: &Settings) {
        unsafe {
            let dpi = GetDpiForWindow(self.window).max(96);
            let n = |x| px(dpi, x);
            let Some(banner) = Surface::new(n(WIDTH) as usize, n(117) as usize).map(Box::new)
            else {
                return;
            };
            let dc = banner.dc;
            let bounds = RECT {
                left: 0,
                top: 0,
                right: n(WIDTH),
                bottom: n(117),
            };
            SetDCBrushColor(dc, BG);
            FillRect(dc, &bounds, GetStockObject(DC_BRUSH));
            let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let old_brush = SelectObject(dc, GetStockObject(DC_BRUSH));
            SetDCBrushColor(dc, 0x00c5e5fb);
            Ellipse(dc, n(266), n(10), n(367), n(111));
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            let model = Model::new(p.shape);
            let mut painter = Painter::new(p, Canvas::LITE);
            let act = if s.enabled { Act::Sit } else { Act::Nap };
            let pose = model.sample(act, if s.enabled { 3.8 * 5. / 22. } else { 1.65 }, true);
            painter.draw(
                &pose,
                -std::f32::consts::FRAC_PI_4 * 3.,
                s.enabled as u8 as f32,
                dpi as f32 / 96.,
            );
            if let Some(mut pic) = Surface::new(painter.w, painter.h) {
                pic.copy(&painter, &mut Scaler::default());
                AlphaBlend(
                    dc,
                    n(197),
                    -n(if s.enabled { 45 } else { 56 }),
                    n(240),
                    n(206),
                    pic.dc,
                    0,
                    0,
                    pic.w as i32,
                    pic.h as i32,
                    BLEND,
                );
            }
            SetBkMode(dc, TRANSPARENT as i32);
            let text = |value: &str, top, size, weight, color| {
                let font = Font::new(n(size), weight);
                let old = SelectObject(dc, font.0);
                let mut rect = RECT {
                    left: n(27),
                    top: n(top),
                    right: n(253),
                    bottom: n(top + size + 14),
                };
                SetTextColor(dc, color);
                DrawTextW(
                    dc,
                    wide(value).as_ptr(),
                    -1,
                    &mut rect,
                    DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(dc, old);
            };
            text(&p.name, 18, 33, 700, TEXT);
            text(
                if s.enabled {
                    "Рядом с курсором"
                } else {
                    "Выключен"
                },
                67,
                16,
                500,
                TEAL,
            );
            // The pointee stays put across moves of Panel. Only the UI thread reads it.
            SetWindowLongPtrW(
                self.window,
                GWLP_USERDATA,
                (&*banner as *const Surface) as isize,
            );
            self.banner = Some(banner);
            InvalidateRect(self.window, null(), 1);
        }
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            DestroyWindow(self.window);
        }
    }
}

unsafe fn paint(hwnd: HWND, dc: HDC) {
    let mut bounds = RECT::default();
    GetClientRect(hwnd, &mut bounds);
    SetDCBrushColor(dc, BG);
    FillRect(dc, &bounds, GetStockObject(DC_BRUSH));
    // Set on layout, cleared before dropping the only owner in Panel::drop.
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Surface;
    if let Some(banner) = ptr.as_ref() {
        BitBlt(
            dc,
            0,
            0,
            banner.w as i32,
            banner.h as i32,
            banner.dc,
            0,
            0,
            SRCCOPY,
        );
    }
}

/// Keep reentrant Win32 notifications away from mutable application state.
/// Post commands to the outer loop, including slider callbacks from child controls.
pub unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            paint(hwnd, dc);
            EndPaint(hwnd, &ps);
        }
        WM_PRINTCLIENT => paint(hwnd, wp as HDC),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let dc = wp as HDC;
            let id = GetDlgCtrlID(lp as HWND);
            SetBkMode(dc, TRANSPARENT as i32);
            SetBkColor(dc, BG);
            SetTextColor(dc, if id == 17 { 0x0021379c } else { TEXT });
            SetDCBrushColor(dc, BG);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
        WM_DPICHANGED => {
            let r = *(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            PostMessageW(hwnd, LAYOUT, 0, 0);
        }
        WM_DISPLAYCHANGE | WM_POWERBROADCAST => {
            PostMessageW(hwnd, LAYOUT, 0, 0);
            return 1;
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_COMMAND => {
            let id = wp & 0xffff;
            if id == 2 || id == DONE {
                ShowWindow(hwnd, SW_HIDE);
            } else if wp >> 16 == 0 {
                PostMessageW(hwnd, COMMAND, id, 0);
            }
        }
        WM_HSCROLL => {
            PostMessageW(hwnd, COMMAND, SLIDER, 0);
        }
        WM_ENDSESSION if wp != 0 => PostQuitMessage(0),
        m if TASKBAR.get() == Some(&m) => {
            PostMessageW(hwnd, ADD_ICON, 0, 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
