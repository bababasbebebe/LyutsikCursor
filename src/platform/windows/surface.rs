use super::*;
use lyutsik::render::{Painter, Scaler};

pub const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};

/// Own the original selection until the bitmap has been detached from its DC.
pub struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    bits: *mut u32,
    pub w: usize,
    pub h: usize,
}
impl Surface {
    /// Caller has flushed all GDI commands on the owning thread.
    pub(super) unsafe fn pixels(&mut self) -> &mut [u32] {
        std::slice::from_raw_parts_mut(self.bits, self.w * self.h)
    }
    /// Hit test the presented, scaled DIB. The shadow's maximum alpha is
    /// 56. This image belongs to the pet and never contains desktop pixels.
    pub fn fur(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x as usize, y as usize);
        x < self.w && y < self.h && unsafe { *self.bits.add(y * self.w + x) >> 24 >= 160 }
    }

    pub fn new(w: usize, h: usize) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut raw = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
            let original = if bitmap.is_null() {
                null_mut()
            } else {
                SelectObject(dc, bitmap)
            };
            if original.is_null() || original as isize == -1 || raw.is_null() {
                DeleteDC(dc);
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                original,
                bits: raw.cast(),
                w,
                h,
            })
        }
    }
    pub fn copy(&mut self, p: &Painter, scaler: &mut Scaler) {
        // The DIB has exactly w*h 32-bit pixels. GDI commands on this thread
        // complete before the exclusive Rust slice is borrowed for this call.
        unsafe {
            GdiFlush();
            let dst = std::slice::from_raw_parts_mut(self.bits, self.w * self.h);
            scaler.copy(&p.pixels, p.w, p.h, dst, self.w, self.h)
        }
    }
    pub fn present(&self, window: HWND, at: POINT) -> bool {
        let size = SIZE {
            cx: self.w as i32,
            cy: self.h as i32,
        };
        unsafe {
            UpdateLayeredWindow(
                window,
                null_mut(),
                &at,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &BLEND,
                ULW_ALPHA,
            ) != 0
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.original);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
