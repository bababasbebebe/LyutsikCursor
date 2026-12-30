//! Sparse, click-through desktop tiles below the pet. UpdateLayeredWindow
//! copies the pixels, so all tiles can share one small staging bitmap.
use super::{surface::Surface, *};
use lyutsik::{effects::Trail, input::Pointer};

const EDGE: i32 = 192;
const LIMIT: usize = 32;
const CLASS: PCWSTR = w!("LyutsikRust.Trail.1");

fn origins(trail: &Trail, out: &mut [Pointer; LIMIT]) -> usize {
    let mut used = 0;
    for r in trail.regions() {
        for y in r.top.div_euclid(EDGE)..=(r.bottom - 1).div_euclid(EDGE) {
            for x in r.left.div_euclid(EDGE)..=(r.right - 1).div_euclid(EDGE) {
                let p = Pointer {
                    x: x.saturating_mul(EDGE),
                    y: y.saturating_mul(EDGE),
                };
                if !out[..used].contains(&p) {
                    out[used] = p;
                    used += 1;
                    if used == LIMIT {
                        return used;
                    }
                }
            }
        }
    }
    used
}

struct Tile {
    window: HWND,
    origin: Pointer,
}
impl Tile {
    fn new(origin: Pointer) -> Option<Self> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        unsafe {
            let instance = GetModuleHandleW(null());
            if !*REGISTERED.get_or_init(|| {
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(overlay::proc),
                    hInstance: instance,
                    lpszClassName: CLASS,
                    ..Default::default()
                }) != 0
            }) {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW,
                CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            Some(Self {
                window: hwnd,
                origin,
            })
        }
    }
}

impl Drop for Tile {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

#[derive(Default)]
pub(super) struct Tiles {
    dib: Option<Surface>,
    windows: [Option<Tile>; LIMIT],
}

impl Tiles {
    pub fn present(&mut self, pet: HWND, trail: &Trail) {
        if trail.is_empty() {
            if self.dib.is_some() {
                *self = Self::default();
            }
            return;
        }
        if self.dib.is_none() {
            self.dib = Surface::new(EDGE as usize, EDGE as usize);
        }
        let Some(dib) = self.dib.as_mut() else { return };
        let mut positions = [Pointer { x: 0, y: 0 }; LIMIT];
        let count = origins(trail, &mut positions);
        // Keep retained windows in place when the leading tile changes.
        // Only move the windows whose old cells have already faded.
        for (i, &p) in positions[..count].iter().enumerate() {
            if let Some(j) = self
                .windows
                .iter()
                .position(|tile| tile.as_ref().is_some_and(|t| t.origin == p))
            {
                self.windows.swap(i, j);
            }
        }
        self.windows[count..].fill_with(|| None);
        for (slot, &p) in self.windows.iter_mut().zip(&positions[..count]) {
            let new = slot.is_none();
            if new {
                *slot = Tile::new(p);
            }
            let Some(tile) = slot else { continue };
            tile.origin = p;
            let at = POINT { x: p.x, y: p.y };
            unsafe {
                GdiFlush();
                trail.paint(p, EDGE as usize, dib.pixels());
                if !dib.present(tile.window, at)
                    || (new
                        && SetWindowPos(
                            tile.window,
                            pet,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ) == 0)
                {
                    *slot = None;
                }
            }
        }
    }
}
