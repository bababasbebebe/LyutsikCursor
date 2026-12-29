//! One MTA owns every COM reference. Only fixed-size metadata crosses threads.
//! No join on shutdown: a hung foreign provider must not hold up the pet or exit.
use lyutsik::{
    context::Rect,
    input::{Selection, Ticket},
};
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::mpsc::{sync_channel, Receiver, SyncSender},
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::POINT,
        Graphics::Gdi::ClientToScreen,
        System::{Com::*, Ole::*},
        UI::{
            Accessibility::*,
            Controls::{EM_GETPASSWORDCHAR, EM_GETSEL},
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Clone, Copy)]
pub struct Query {
    pub ticket: Ticket,
    pub window: usize,
    pub key: bool,
    pub sent: Instant,
}
pub struct Reply {
    pub caret: Option<Rect>,
    pub query: Query,
    pub selection: Selection,
    pub typing: bool,
    pub field_changed: bool,
}

pub struct Worker {
    pub(super) tx: SyncSender<Option<Query>>,
    pub rx: Receiver<Reply>,
}
impl Worker {
    pub fn spawn() -> Option<Self> {
        let (tx, requests) = sync_channel::<Option<Query>>(1);
        let (answers, rx) = sync_channel(1);
        std::thread::Builder::new()
            .name("UIA".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) } < 0 {
                    return;
                }
                if let Some(client) = Client::new() {
                    let mut last = None;
                    loop {
                        let query = match requests.recv_timeout(if last.is_some() {
                            Duration::from_secs(2)
                        } else {
                            Duration::MAX
                        }) {
                            Ok(Some(q)) => q,
                            Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                last = None;
                                continue;
                            }
                            Err(_) => break,
                        };
                        if query.sent.elapsed() > Duration::from_millis(200) {
                            continue;
                        }
                        let mut reply = Reply {
                            caret: None,
                            query,
                            selection: Selection::Lost,
                            typing: false,
                            field_changed: false,
                        };
                        if unsafe { GetForegroundWindow() } as usize == query.window {
                            client.sample(&mut last, &mut reply);
                        }
                        let _ = answers.try_send(reply);
                    }
                }
                unsafe { CoUninitialize() };
            })
            .ok()?;
        Some(Self { tx, rx })
    }
    pub fn offer(&self, q: Option<Query>) -> bool {
        self.tx.try_send(q).is_ok()
    }
}

// Minimal typed ABI subset of UIAutomationClient.h. Each interface is obtained
// via its IID or a typed out parameter. No ValuePattern, GetText or clipboard.
type Raw = *mut c_void;
type Out = *mut Raw;
type Get = unsafe extern "system" fn(Raw, Out) -> i32;
type Int = unsafe extern "system" fn(Raw, *mut i32) -> i32;
#[repr(C)]
struct Unknown {
    skip: [usize; 2],
    release: unsafe extern "system" fn(Raw) -> u32,
}
#[repr(C)]
struct Automation {
    base: Unknown,
    compare: unsafe extern "system" fn(Raw, Raw, Raw, *mut i32) -> i32,
    skip: [usize; 4],
    focused: Get,
}
#[repr(C)]
struct Element {
    base: Unknown,
    skip: [usize; 11],
    pattern: unsafe extern "system" fn(Raw, i32, *const GUID, Out) -> i32,
    properties: [usize; 20],
    password: Int,
}
#[repr(C)]
struct Pattern {
    base: Unknown,
    skip: [usize; 2],
    selection: Get,
}
#[repr(C)]
struct Array {
    base: Unknown,
    len: Int,
    at: unsafe extern "system" fn(Raw, i32, Out) -> i32,
}
#[repr(C)]
struct Range {
    base: Unknown,
    clone_range: Get,
    compare: unsafe extern "system" fn(Raw, Raw, *mut i32) -> i32,
    endpoints: unsafe extern "system" fn(Raw, i32, Raw, i32, *mut i32) -> i32,
    expand: unsafe extern "system" fn(Raw, i32) -> i32,
    skip: [usize; 3],
    rectangles: unsafe extern "system" fn(Raw, *mut *mut SAFEARRAY) -> i32,
}
struct Com<V>(*mut *const V);
impl<V> Com<V> {
    unsafe fn get(call: impl FnOnce(Out) -> i32) -> Option<Self> {
        let mut p = null_mut();
        if call(&mut p) >= 0 && !p.is_null() {
            Some(Self(p.cast()))
        } else {
            None
        }
    }
    fn raw(&self) -> Raw {
        self.0.cast()
    }
    fn table(&self) -> &V {
        unsafe { &**self.0 }
    }
}
impl<V> Drop for Com<V> {
    fn drop(&mut self) {
        unsafe {
            ((**self.0.cast::<*const Unknown>()).release)(self.raw());
        }
    }
}
const AUTOMATION: GUID = GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);
const TEXT: GUID = GUID::from_u128(0x32eba289_3583_42c9_9c59_3b6d9a1e9b6a);
type Client = Com<Automation>;
enum Bounds {
    Native(usize, u32, u32),
    Provider(Com<Range>),
}

// Only ask for geometry after the password and collapsed-selection checks.
// Expand a clone to one cell: a zero-width range may have no rectangles.
impl Bounds {
    fn caret(&self) -> Option<Rect> {
        unsafe {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(0, &mut info) != 0
                && !info.hwndCaret.is_null()
                && info.hwndCaret == info.hwndFocus
            {
                let r = info.rcCaret;
                let mut p = POINT {
                    x: r.left,
                    y: r.top,
                };
                if r.bottom > r.top && ClientToScreen(info.hwndCaret, &mut p) != 0 {
                    return Some(Rect::new(
                        p.x,
                        p.y,
                        p.x + (r.right - r.left).max(1),
                        p.y + (r.bottom - r.top),
                    ));
                }
            }
            let Self::Provider(range) = self else {
                return None;
            };
            let cell = Com::<Range>::get(|p| (range.table().clone_range)(range.raw(), p))?;
            if (cell.table().expand)(cell.raw(), TextUnit_Character) < 0 {
                return None;
            }
            let mut a = null_mut();
            if (cell.table().rectangles)(cell.raw(), &mut a) < 0 || a.is_null() {
                return None;
            }
            let mut v = [0f64; 4];
            let mut lo = 0;
            let mut hi = 0;
            let valid = SafeArrayGetDim(a) == 1
                && SafeArrayGetElemsize(a) == 8
                && SafeArrayGetLBound(a, 1, &mut lo) >= 0
                && SafeArrayGetUBound(a, 1, &mut hi) >= 0
                && hi.checked_sub(lo) == Some(3)
                && v.iter_mut().enumerate().all(|(i, f)| {
                    SafeArrayGetElement(a, &(lo + i as i32), (f as *mut f64).cast()) >= 0
                        && f.is_finite()
                        && f.abs() < 1e7
                });
            SafeArrayDestroy(a);
            let [x, y, w, h] = v;
            (valid && w >= 0. && h > 0.).then(|| {
                Rect::new(
                    x.floor() as i32,
                    y.floor() as i32,
                    (x + w.max(1.)).ceil() as i32,
                    (y + h).ceil() as i32,
                )
            })
        }
    }
}

fn native_edit() -> Option<Result<Bounds, Selection>> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetGUIThreadInfo(0, &mut info) == 0 {
            return None;
        }
        let h = info.hwndFocus;
        let mut class = [0u16; 16];
        if GetClassNameW(h, class.as_mut_ptr(), 16) != 4 || class[..4] != [69, 100, 105, 116] {
            return None;
        }
        let mut result = 0;
        if GetWindowLongW(h, GWL_STYLE) & ES_PASSWORD != 0
            || SendMessageTimeoutW(
                h,
                EM_GETPASSWORDCHAR,
                0,
                0,
                SMTO_ABORTIFHUNG,
                40,
                &mut result,
            ) == 0
            || result != 0
        {
            return Some(Err(Selection::Password));
        }
        let (mut a, mut b) = (0u32, 0u32);
        if SendMessageTimeoutW(
            h,
            EM_GETSEL,
            (&mut a as *mut u32) as usize,
            (&mut b as *mut u32) as isize,
            SMTO_ABORTIFHUNG,
            40,
            &mut result,
        ) == 0
        {
            return Some(Err(Selection::Unknown));
        }
        Some(Ok(Bounds::Native(h as usize, a, b)))
    }
}
struct Snapshot {
    field: Com<Element>,
    range: Bounds,
    empty: bool,
    query: Query,
}
impl Client {
    fn new() -> Option<Self> {
        unsafe {
            Self::get(|p| {
                CoCreateInstance(
                    &CUIAutomation,
                    null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &AUTOMATION,
                    p,
                )
            })
        }
    }
    fn read(&self, query: Query) -> Result<Snapshot, Selection> {
        use Selection::*;
        unsafe {
            let field =
                Com::<Element>::get(|p| (self.table().focused)(self.raw(), p)).ok_or(Lost)?;
            let mut value = 1;
            if (field.table().password)(field.raw(), &mut value) < 0 || value != 0 {
                return Err(Password);
            }
            if let Some(native) = native_edit() {
                let range = native?;
                let empty = matches!(range,Bounds::Native(_,a,b) if a==b);
                return Ok(Snapshot {
                    field,
                    range,
                    empty,
                    query,
                });
            }
            let pattern = Com::<Pattern>::get(|p| {
                (field.table().pattern)(field.raw(), UIA_TextPatternId, &TEXT, p)
            })
            .ok_or(Lost)?;
            let list = Com::<Array>::get(|p| (pattern.table().selection)(pattern.raw(), p))
                .ok_or(Unknown)?;
            if (list.table().len)(list.raw(), &mut value) < 0 {
                return Err(Unknown);
            }
            if value == 0 {
                return Err(Empty);
            }
            let range =
                Com::<Range>::get(|p| (list.table().at)(list.raw(), 0, p)).ok_or(Unknown)?;
            if (range.table().endpoints)(
                range.raw(),
                TextPatternRangeEndpoint_Start,
                range.raw(),
                TextPatternRangeEndpoint_End,
                &mut value,
            ) < 0
            {
                return Err(Unknown);
            }
            Ok(Snapshot {
                field,
                range: Bounds::Provider(range),
                empty: value == 0,
                query,
            })
        }
    }
    fn sample(&self, last: &mut Option<Snapshot>, out: &mut Reply) {
        let next = match self.read(out.query) {
            Ok(s) => s,
            Err(signal) => {
                if signal != Selection::Unknown {
                    *last = None;
                }
                out.selection = signal;
                return;
            }
        };
        if out.query.key && next.empty {
            out.caret = next.range.caret();
        }
        // A nonempty first observation is a baseline, never proof of change.
        out.selection = if next.empty {
            Selection::Empty
        } else {
            Selection::Unchanged
        };
        if let Some(prev) = last.replace(next) {
            let current = last.as_ref().unwrap();
            let mut same = 0;
            if prev.query.window != out.query.window
                || unsafe {
                    (self.table().compare)(
                        self.raw(),
                        prev.field.raw(),
                        current.field.raw(),
                        &mut same,
                    )
                } < 0
                || same == 0
            {
                out.field_changed = true;
                return;
            }
            let changed = match (&current.range, &prev.range) {
                (Bounds::Native(h, a, b), Bounds::Native(k, c, d)) if h == k => a != c || b != d,
                (Bounds::Provider(r), Bounds::Provider(old)) => {
                    prev.empty != current.empty
                        || (unsafe { (r.table().compare)(r.raw(), old.raw(), &mut same) } >= 0
                            && same == 0)
                }
                _ => {
                    out.field_changed = true;
                    return;
                }
            };
            out.typing = out.query.key && current.empty && changed;
            if !current.empty && changed && prev.query.ticket == out.query.ticket {
                out.selection = Selection::Changed;
            }
        }
    }
}
