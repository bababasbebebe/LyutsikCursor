use super::text::{Query, Worker};
use super::*;
use lyutsik::input::{Button, Clicks, Gesture, Input, Phase, Pointer, Selection};
use lyutsik::{animation::Act, input::Wheel};
use std::{fs::File, io::Write, time::Duration};
use windows_sys::Win32::{
    System::Performance::QueryPerformanceCounter,
    UI::Input::{KeyboardAndMouse::*, *},
};

#[derive(Default)]
pub struct Mouse {
    raw: bool,
    keyboard: bool,
    previous: Option<[bool; 3]>,
    pub clicks: Clicks,
    gesture: Gesture,
    interrupted: bool,
    key_held: bool,
    shortcut: bool,
    pending_key: Option<Instant>,
    worker: Option<Worker>,
    window: usize,
    last_request: Option<Instant>,
    last_baseline: Option<Instant>,
    baseline: bool,
    trace: Option<File>,
    wheel: Wheel,
    shown: Option<Act>,
    caret: Option<lyutsik::context::Rect>,
    field_changed: bool,
    point: Option<Pointer>,
    travelled: bool,
}
const PERIOD: Duration = Duration::from_millis(32);
const MAX_AGE: Duration = Duration::from_millis(200);
impl Mouse {
    pub fn space(&mut self, signal: &str) {
        if self.trace.is_some() {
            self.record("space", format_args!("Some({signal})"));
        }
    }
    pub fn test_trace(&mut self, path: &std::path::Path) {
        if std::env::var("LYUTSIK_TEST_SIGNALS").as_deref() == Ok("1") {
            self.trace = File::create_new(path.with_extension("signals")).ok();
        }
    }
    pub fn frame(&mut self, act: Act) {
        if self.trace.is_some() {
            if self.shown != Some(act) {
                if matches!(self.shown, Some(Act::Dig { .. })) && !matches!(act, Act::Dig { .. }) {
                    self.log("digend", None);
                }
                if let Act::Dig { right, up } = act {
                    let paw = if right { "right" } else { "left" };
                    let direction = if up { "up" } else { "down" };
                    self.record("dig", format_args!("Some({paw}{direction})"));
                } else {
                    self.record("pose", format_args!("Some({act:?})"));
                }
                self.shown = Some(act);
            }
            self.log("frame", None);
        }
    }
    fn log(&mut self, kind: &str, signal: Option<Selection>) {
        self.record(kind, format_args!("{signal:?}"));
    }
    fn record(&mut self, kind: &str, signal: std::fmt::Arguments<'_>) {
        if let Some(file) = &mut self.trace {
            let mut count = 0;
            unsafe {
                QueryPerformanceCounter(&mut count);
            }
            let _ = writeln!(
                file,
                "{count},{},{kind},{:?},{}",
                self.gesture.ticket().gesture(),
                self.gesture.phase(),
                signal
            );
        }
    }
    fn transition(&mut self, old: Phase) {
        if old != self.gesture.phase() {
            if matches!(
                self.gesture.phase(),
                Phase::Grab | Phase::Lick | Phase::Cancel
            ) {
                self.interrupted = true;
                self.clicks.take();
            }
            self.log("state", None);
        }
    }
    pub fn enable(&mut self, window: HWND) {
        if !self.raw {
            self.raw = register(window, 2, RIDEV_INPUTSINK);
        }
        if !self.keyboard {
            self.keyboard = register(window, 6, RIDEV_INPUTSINK);
        }
        self.reset();
        self.previous = Some(buttons());
    }
    pub fn reset(&mut self) {
        self.caret = None;
        self.field_changed = false;
        self.point = None;
        self.travelled = false;
        self.wheel = Wheel::default();
        self.shown = None;
        self.previous = None;
        self.clicks.take();
        self.key_held = false;
        self.shortcut = false;
        self.pending_key = None;
        self.baseline = false;
        self.window = 0;
        self.last_request = None;
        self.last_baseline = None;
        let old = self.gesture.phase();
        self.gesture.end(false);
        self.transition(old);
        self.interrupted = false;
        if let Some(w) = &self.worker {
            w.offer(None);
        }
    }
    pub fn disable(&mut self) {
        if self.raw {
            register(null_mut(), 2, RIDEV_REMOVE);
        }
        if self.keyboard {
            register(null_mut(), 6, RIDEV_REMOVE);
        }
        self.keyboard = false;
        self.raw = false;
        self.reset();
    }
    fn request(&mut self) {
        if self.last_request.is_some_and(|t| t.elapsed() < PERIOD) {
            return;
        }
        if self.worker.is_none() {
            self.worker = Worker::spawn();
        }
        let query = Query {
            ticket: self.gesture.ticket(),
            window: self.window,
            key: self.pending_key.is_some(),
            sent: Instant::now(),
        };
        if self.worker.as_ref().is_some_and(|w| w.offer(Some(query))) {
            self.log("request", None);
            self.last_request = Some(query.sent);
            self.last_baseline = Some(query.sent);
            self.baseline = false;
        }
    }
    // Prime the collapsed range in the focused field while stationary.
    // The worker expires its private snapshot after two seconds. A baseline
    // never counts as typing and cannot start a selection gesture.
    pub fn prime(&mut self) {
        if self.pending_key.is_none()
            && !self.gesture.active()
            && self
                .last_baseline
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(1350))
        {
            self.focus();
            self.baseline = true;
        }
    }
    fn focus(&mut self) {
        let w = unsafe { GetForegroundWindow() } as usize;
        if w != self.window {
            self.field_changed = true;
            let old = self.gesture.phase();
            self.window = w;
            self.gesture.invalidate();
            self.pending_key = None;
            self.transition(old);
        }
    }
    fn service(&mut self) -> bool {
        if self.pending_key.is_some_and(|t| t.elapsed() > MAX_AGE) {
            self.pending_key = None;
        }
        if self.gesture.active() || self.baseline || self.pending_key.is_some() {
            self.focus();
        }
        let mut typing = false;
        if let Some(reply) = self.worker.as_ref().and_then(|w| w.rx.try_recv().ok()) {
            self.log("response", None);
            let q = reply.query;
            if q.ticket == self.gesture.ticket()
                && q.window == self.window
                && q.sent.elapsed() <= MAX_AGE
            {
                self.log("sample", Some(reply.selection));
                self.field_changed |= reply.field_changed || reply.selection == Selection::Password;
                if self.pending_key.is_some_and(|t| q.sent >= t) {
                    self.caret = reply.caret;
                }
                let old = self.gesture.phase();
                if reply.field_changed {
                    self.gesture.invalidate();
                } else {
                    self.gesture.observe(q.ticket, reply.selection);
                }
                self.transition(old);
                if reply.typing && self.pending_key.is_some_and(|t| q.sent >= t) {
                    typing = true;
                    self.pending_key = None;
                    self.log("typing", None);
                }
            }
        }
        if self.gesture.active() || self.baseline || self.pending_key.is_some() {
            self.request();
        }
        typing
    }
    fn down(&mut self, p: Pointer) {
        let old = self.gesture.phase();
        if self.gesture.press(p) {
            self.clicks.down(Button::Left);
            self.transition(old);
            self.pending_key = None;
            self.focus();
            self.request();
        }
    }
    fn motion(&mut self, p: Pointer) {
        self.travelled |= self.point.replace(p).is_some_and(|q| q != p);
        let old = self.gesture.phase();
        self.gesture.motion(p);
        self.transition(old);
    }
    fn up(&mut self, cancel: bool) {
        let old = self.gesture.phase();
        if old != Phase::Free {
            self.gesture.end(cancel);
            self.transition(old);
            self.baseline = !cancel;
        }
    }
    pub fn poll(&mut self, p: Pointer) -> Input {
        if !self.raw {
            self.sample(buttons(), p);
        }
        self.motion(p);
        if self.gesture.active() && held(VK_ESCAPE) {
            self.up(true);
        }
        let typing = self.service();
        let button = self.clicks.take();
        if button == Some(Button::Left) {
            self.log("hit", None);
        }
        Input {
            caret: self.caret.take(),
            field_changed: std::mem::take(&mut self.field_changed),
            travelled: std::mem::take(&mut self.travelled),
            wheel: std::mem::take(&mut self.wheel),
            held: held(VK_RBUTTON)
                || held(VK_MBUTTON)
                || held(VK_LBUTTON)
                || held(VK_XBUTTON1)
                || held(VK_XBUTTON2),
            fur: false,
            button,
            phase: self.gesture.phase(),
            typing,
            interrupted: std::mem::take(&mut self.interrupted),
        }
    }
    fn sample(&mut self, state: [bool; 3], p: Pointer) {
        if let Some(old) = self.previous.replace(state) {
            if old[0] {
                self.motion(p);
            }
            if state[0] && !old[0] {
                self.down(p);
            }
            if !state[0] && old[0] {
                self.up(false);
            }
            if !self.gesture.active() {
                if state[1] && !old[1] {
                    self.clicks.down(Button::Right);
                }
                if state[2] && !old[2] {
                    self.clicks.down(Button::Middle);
                }
            }
        }
    }
    pub fn deadline(&self, animation_period: f64) -> f64 {
        if self.raw && self.pending_key.is_none() && !self.baseline {
            animation_period
        } else {
            animation_period.min(1. / 60.)
        }
    }
    // Reduce immediately to activity, repeat or cancellation. Never translate
    // a key to a character, retain its identity or pass it to the worker.
    fn activity(&mut self, key: RAWKEYBOARD) -> bool {
        let down = key.Flags as u32 & RI_KEY_BREAK == 0;
        if key.VKey == VK_ESCAPE && down {
            self.up(true);
            self.pending_key = None;
            return true;
        }
        // A whole shortcut may be queued by the time GetAsyncKeyState runs.
        if matches!(
            key.VKey,
            VK_CONTROL
                | VK_LCONTROL
                | VK_RCONTROL
                | VK_MENU
                | VK_LMENU
                | VK_RMENU
                | VK_LWIN
                | VK_RWIN
        ) {
            self.shortcut = down;
            self.pending_key = None;
            return false;
        }
        if !matches!(key.VKey,0x20|0x30..=0x39|0x41..=0x5a|0x60..=0x6f|0xba..=0xc0|0xdb..=0xdf|0xe2)
        {
            return false;
        }
        if std::mem::replace(&mut self.key_held, down)
            || !down
            || self.shortcut
            || self.gesture.active()
            || [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(held)
        {
            return false;
        }
        self.focus();
        self.pending_key = Some(Instant::now());
        true
    }
    pub fn packet(&mut self, msg: &MSG) -> bool {
        let mut packet = RAWINPUT::default();
        let mut bytes = size_of::<RAWINPUT>() as u32;
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let n = unsafe {
            GetRawInputData(
                msg.lParam as HRAWINPUT,
                RID_INPUT,
                (&mut packet as *mut RAWINPUT).cast(),
                &mut bytes,
                header,
            )
        };
        if n != packet.header.dwSize || n < header {
            return false;
        }
        if packet.header.dwType == RIM_TYPEKEYBOARD
            && self.keyboard
            && n >= header + size_of::<RAWKEYBOARD>() as u32
        {
            return self.activity(unsafe { packet.data.keyboard });
        }
        if packet.header.dwType != RIM_TYPEMOUSE
            || !self.raw
            || n < header + size_of::<RAWMOUSE>() as u32
        {
            return false;
        }
        let flags = unsafe { packet.data.mouse.Anonymous.Anonymous.usButtonFlags } as u32;
        if flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0 {
            let delta = unsafe { packet.data.mouse.Anonymous.Anonymous.usButtonData } as i16;
            self.wheel.push(delta);
            if self.trace.is_some() {
                self.record("wheel", format_args!("Some({delta})"));
            }
        }
        let p = Pointer {
            x: msg.pt.x,
            y: msg.pt.y,
        };
        self.motion(p);
        if flags & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
            self.down(p);
        }
        if flags & RI_MOUSE_LEFT_BUTTON_UP != 0 {
            self.up(false);
        }
        if self.gesture.phase() == Phase::Free {
            if flags & RI_MOUSE_RIGHT_BUTTON_DOWN != 0 {
                self.clicks.down(Button::Right);
            }
            if flags & RI_MOUSE_MIDDLE_BUTTON_DOWN != 0 {
                self.clicks.down(Button::Middle);
            }
        }
        true
    }
}
fn held(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
fn buttons() -> [bool; 3] {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(held)
}
impl Drop for Mouse {
    fn drop(&mut self) {
        self.disable();
    }
}
fn register(hwnd: HWND, usage: u16, flags: u32) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: usage,
        dwFlags: flags,
        hwndTarget: hwnd,
    };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

#[test]
fn polling_fallback_suppresses_held_buttons_and_resets() {
    let mut m = Mouse::default();
    assert_eq!(m.deadline(0.25), 1. / 60.);
    for (i, b) in [Button::Left, Button::Right, Button::Middle]
        .into_iter()
        .enumerate()
    {
        let mut down = [false; 3];
        down[i] = true;
        m.reset();
        m.sample(down, Pointer { x: 0, y: 0 });
        assert_eq!(m.clicks.take(), None);
        m.sample([false; 3], Pointer { x: 0, y: 0 });
        m.sample(down, Pointer { x: 0, y: 0 });
        assert_eq!(m.clicks.take(), Some(b));
        m.sample(down, Pointer { x: 0, y: 0 });
        assert_eq!(m.clicks.take(), None);
        m.sample([false; 3], Pointer { x: 0, y: 0 });
        m.sample(down, Pointer { x: 0, y: 0 });
        m.reset();
        assert_eq!(m.clicks.take(), None);
    }
}

#[test]
fn full_mailbox_does_not_block_frames_or_reanimate_reset_input() {
    use std::sync::mpsc::sync_channel;
    let (tx, stalled) = sync_channel(1);
    let (late, rx) = sync_channel(1);
    let mut m = Mouse::default();
    m.worker = Some(Worker { tx, rx });
    let p = Pointer { x: -1, y: 0 };
    let q = Pointer { x: 0, ..p };
    m.down(p);
    let start = Instant::now();
    for _ in 0..1000 {
        m.last_request = None;
        m.motion(q);
        m.service();
        assert_eq!(m.gesture.phase(), Phase::Grab);
    }
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_millis(100));
    println!("full UIA channel: 1000 nonblocking services {elapsed:?}");
    let query = stalled.recv().unwrap().unwrap();
    m.reset();
    m.down(q);
    late.send(text::Reply {
        caret: None,
        query,
        selection: Selection::Changed,
        typing: false,
        field_changed: false,
    })
    .unwrap();
    m.motion(p);
    m.service();
    assert_eq!(m.gesture.phase(), Phase::Grab);
    m.up(true);
    m.down(q);
    m.motion(p);
    assert_eq!(m.gesture.phase(), Phase::Cancel);
}

#[test]
fn queued_paste_and_navigation_are_not_typing() {
    let mut m = Mouse::default();
    for (key, flags) in [
        (VK_CONTROL, 0),
        (VK_V, 0),
        (VK_V, RI_KEY_BREAK),
        (VK_CONTROL, RI_KEY_BREAK),
        (VK_LEFT, 0),
        (VK_INSERT, 0),
    ] {
        assert!(!m.activity(RAWKEYBOARD {
            VKey: key,
            Flags: flags as u16,
            ..Default::default()
        }));
        assert!(m.pending_key.is_none());
    }
}
