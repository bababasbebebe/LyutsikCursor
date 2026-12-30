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
    scanner: background::Scanner,
    tiles: trail::Tiles,
    work: lyutsik::context::Rect,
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
            scanner: background::Scanner::default(),
            tiles: trail::Tiles::default(),
            work: Default::default(),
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
        self.scanner = background::Scanner::default();
        self.tiles = trail::Tiles::default();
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
            let r = info.rcWork;
            self.work = lyutsik::context::Rect::new(r.left, r.top, r.right, r.bottom);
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
        if self.work.right > self.work.left {
            self.sim.space.layout(self.work);
        }
        let event = self.sim.tick(now, p, s, input);
        if self.sim.space.sampling || (self.sim.space.parked() && !event.action.sleeping()) {
            mouse.prime();
        }
        let area = self.sim.space.area(&self.sim.motion, s);
        if self.sim.trail.is_empty() {
            self.scanner.update(
                now,
                area,
                &mut self.sim.space,
                self.dib.as_mut(),
                self.origin,
            );
        } else {
            // Avoid measuring motion from our own fading tiles.
            self.scanner.reset();
        }
        let act = event.action.act;
        if event.redraw && !self.submit(s.scale) {
            self.hide(mouse);
            self.clear_surface();
            return (0.5, act);
        }
        if event.redraw {
            use lyutsik::behavior::space::Change;
            if let Some(change) = self.sim.space.change {
                if matches!(change, Change::Away | Change::Corner) {
                    mouse.space(if self.sim.space.pixels {
                        "pixels"
                    } else {
                        "caret"
                    });
                }
                mouse.space(match change {
                    Change::Away => "away",
                    Change::Corner => "corner",
                    Change::Arrived => "arrived",
                    Change::Return => "return",
                });
            }
            if event.dance_ready {
                mouse.space("ready");
            }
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
                self.sim = Runtime::new(self.model);
                return (0.5, act);
            }
        }
        self.tiles.present(self.window, &self.sim.trail);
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
/// Only registered for the isolated hive. PrintWindow flattens the alpha
/// channel on some desktops. Return geometry/counts from the actual presented
/// bitmap, with no cross-process pointers or images.
pub unsafe extern "system" fn test_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != WM_APP + 40 && msg != WM_APP + 41 {
        return proc(hwnd, msg, wp, lp);
    }
    let dc = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HDC;
    if dc.is_null() {
        return -1;
    }
    let mut b = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    if GetObjectW(
        GetCurrentObject(dc, OBJ_BITMAP as u32),
        size,
        (&mut b as *mut BITMAP).cast(),
    ) != size
        || b.bmBits.is_null()
        || b.bmBitsPixel != 32
        || b.bmWidthBytes != 4 * b.bmWidth
    {
        return -1;
    }
    // The overlay owns a top-down DIB selected into this DC on this thread.
    let (w, h) = (b.bmWidth, b.bmHeight);
    if !(1..8192).contains(&w) || !(1..8192).contains(&h) {
        return -1;
    }
    GdiFlush();
    let pixels = std::slice::from_raw_parts(b.bmBits.cast::<u32>(), (w * h) as usize);
    let mut bounds = (w, h, 0, 0);
    let mut count = 0;
    let coord = |shift: u32| (wp >> shift) as i16 as i32;
    let (x0, y0, x1, y1) = if msg == WM_APP + 40 {
        (0, 0, w, h)
    } else {
        (
            coord(0).max(0),
            coord(16).max(0),
            coord(32).min(w),
            coord(48).min(h),
        )
    };
    for y in y0..y1 {
        for x in x0..x1 {
            if pixels[(y * w + x) as usize] >> 24 >= (lp as u32).max(1) {
                count += 1;
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x + 1),
                    bounds.3.max(y + 1),
                );
            }
        }
    }
    if msg == WM_APP + 41 || count == 0 {
        return count;
    }
    bounds.0 as isize
        | (bounds.1 as isize) << 16
        | (bounds.2 as isize) << 32
        | (bounds.3 as isize) << 48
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
