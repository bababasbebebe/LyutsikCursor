use super::*;
use lyutsik::{
    input::Pointer,
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{Canvas, Painter, Scaler},
    runtime::Runtime,
};
use mouse::Mouse;
use surface::Surface;

pub struct Overlay {
    window: HWND,
    monitor: HMONITOR,
    bounds: RECT,
    scale: f32,
    blocked: bool,
    next_check: f64,
    showing: bool,
    model: Model,
    canvas: Canvas,
    sim: Runtime,
    painter: Painter,
    scaler: Scaler,
    dib: Option<Surface>,
    origin: POINT,
}

impl Overlay {
    pub fn new(window: HWND, p: &Profile) -> Self {
        let model = Model::new(p.shape);
        let canvas = Canvas::for_model(&model);
        Self {
            window,
            monitor: null_mut(),
            bounds: RECT::default(),
            scale: 1.,
            next_check: 0.,
            blocked: false,
            showing: false,
            model,
            canvas,
            sim: Runtime::new(model),
            painter: Painter::new(p, canvas),
            scaler: Scaler::default(),
            dib: None,
            origin: POINT::default(),
        }
    }

    fn hide(&mut self, mouse: &mut Mouse) {
        if self.showing {
            unsafe {
                ShowWindow(self.window, SW_HIDE);
            }
            self.showing = false;
            self.sim = Runtime::new(self.model);
        }
        mouse.reset();
    }

    pub fn reset(&mut self, mouse: &mut Mouse, p: &Profile) {
        self.hide(mouse);
        self.monitor = null_mut();
        self.sim = Runtime::new(self.model);
        self.clear_surface();
        self.painter = Painter::new(p, self.canvas);
        self.scaler = Scaler::default();
    }

    pub(super) fn cursor(&mut self, now: f64, percent: u32) -> Result<(Pointer, Screen), f64> {
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) } == 0 {
            self.next_check = 0.;
            return Err(0.5);
        }
        let monitor = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) };
        if monitor != self.monitor || now >= self.next_check {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if monitor.is_null() || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
                return Err(0.5);
            }
            self.bounds = info.rcMonitor;
            let (mut dx, mut dy) = (96, 96);
            if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } < 0 {
                dx = 96
            }
            let scale = percent as f32 * 0.01 * (dx as f32 / 96.).clamp(0.75, 3.);
            // Screen changes are part of the continuous pointer stream. Motion
            // rebases its scale and contact coordinates without a fresh spawn.
            self.monitor = monitor;
            self.scale = scale;
            self.blocked = unsafe { full_screen(self.bounds) };
            self.next_check = now + 0.4;
        }
        if self.blocked {
            return Err(0.4);
        }
        let r = self.bounds;
        let s = Screen {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            scale: self.scale,
        };
        Ok((Pointer { x: p.x, y: p.y }, s))
    }

    pub fn tick(&mut self, now: f64, percent: u32, mouse: &mut Mouse) -> f64 {
        match self.cursor(now, percent) {
            Ok((p, s)) => self.advance(now, p, s, mouse).0,
            Err(wait) => {
                self.hide(mouse);
                wait
            }
        }
    }

    pub(super) fn advance(
        &mut self,
        now: f64,
        p: Pointer,
        s: Screen,
        mouse: &mut Mouse,
    ) -> (f64, lyutsik::animation::Act) {
        let mut input = mouse.poll(p);
        input.fur = self.showing
            && self
                .dib
                .as_ref()
                .is_some_and(|d| d.fur(p.x - self.origin.x, p.y - self.origin.y));
        let event = self.sim.tick(now, p, s, input);
        let act = event.action.act;
        if event.redraw && !self.submit(s.scale) {
            self.hide(mouse);
            self.clear_surface();
            return (0.5, act);
        }
        if event.redraw {
            mouse.frame(act);
        }
        if !self.showing {
            // A launcher can set STARTF_USESHOWWINDOW=SW_HIDE. Show the
            // already composed overlay explicitly without taking activation.
            self.showing = unsafe {
                SetWindowPos(
                    self.window,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) != 0
                    && IsWindowVisible(self.window) != 0
            };
            if !self.showing {
                return (0.5, act);
            }
        }
        (mouse.deadline(event.period), act)
    }
    fn clear_surface(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
        }
        self.dib = None;
    }

    fn submit(&mut self, scale: f32) -> bool {
        let (w, h) = self.canvas.dimensions(scale);
        if self.dib.as_ref().is_none_or(|d| (d.w, d.h) != (w, h)) {
            self.clear_surface();
            self.dib = Surface::new(w, h);
            if let Some(surface) = &self.dib {
                unsafe {
                    SetWindowLongPtrW(self.window, GWLP_USERDATA, surface.dc as isize);
                }
            }
        }
        let Some(dib) = self.dib.as_mut() else {
            return false;
        };
        let m = &self.sim.motion;
        self.painter
            .draw(&self.sim.pose, m.angle, self.sim.eye, scale);
        dib.copy(&self.painter, &mut self.scaler);
        let pos = POINT {
            x: (m.x - self.canvas.x * scale).round() as i32,
            y: (m.y - self.canvas.y * scale).round() as i32,
        };
        self.origin = pos;
        dib.present(self.window, pos)
    }
    #[cfg(test)]
    pub(super) fn motion(&self) -> &lyutsik::motion::Motion {
        &self.sim.motion
    }

    #[cfg(test)]
    pub(super) fn visible_width(&self) -> i32 {
        unsafe {
            let mut r = RECT::default();
            if IsWindowVisible(self.window) == 0 {
                return 0;
            }
            assert_ne!(GetWindowRect(self.window, &mut r), 0);
            r.right - r.left
        }
    }
    #[cfg(test)]
    pub(super) fn trial(&mut self, step: usize, scale: f32) -> bool {
        let time = step as f64 / 60.;
        let t = time as f32;
        let px = Pointer {
            x: (800. + 340. * (4. * t).sin()) as i32,
            y: (510. + 140. * (5. * t).sin()) as i32,
        };
        self.sim.step(
            time,
            px,
            Screen {
                left: 0,
                top: 0,
                right: 1600,
                bottom: 1000,
                scale,
            },
            None,
        );
        self.submit(scale)
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

unsafe fn full_screen(bounds: RECT) -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null()
        || fg == GetShellWindow()
        || fg == GetDesktopWindow()
        || IsIconic(fg) != 0
        || GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION != 0
    {
        return false;
    }
    let mut name = [0u16; 64];
    let count = GetClassNameW(fg, name.as_mut_ptr(), name.len() as i32);
    let name = &name[..count as usize];
    if name.iter().copied().eq("WorkerW".encode_utf16())
        || name.iter().copied().eq("Progman".encode_utf16())
    {
        return false;
    }
    let mut r = RECT::default();
    GetWindowRect(fg, &mut r) != 0
        && r.left <= bounds.left
        && r.top <= bounds.top
        && r.right >= bounds.right
        && r.bottom >= bounds.bottom
}
pub unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        // PrintWindow can inspect the last frame without capturing the desktop.
        // Only our premultiplied surface is copied. The UI thread owns both
        // its lifetime and window dispatch, and clears the handle before Drop.
        WM_PRINT | WM_PRINTCLIENT => {
            let dc = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HDC;
            let mut r = RECT::default();
            if !dc.is_null() && GetClientRect(hwnd, &mut r) != 0 {
                BitBlt(wp as HDC, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
                GdiFlush();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
