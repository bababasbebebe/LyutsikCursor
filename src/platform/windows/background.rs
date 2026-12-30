//! Low-rate bursts on a separate GDI thread. The render loop never waits
//! for a desktop readback. Only a bitset of repeated changes is returned.
use super::{surface::Surface, *};
use lyutsik::context::{Activity, History, Rect, GRID};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

#[derive(Clone, Copy)]
struct Request {
    area: Rect,
    mask: Mask,
    epoch: u64,
    sent: Instant,
}
/// One bit per reduced sample. Mark any cell touched by the overlay
/// (including its shadow) even when the compositor includes layered windows.
type Mask = [u16; GRID * GRID];

// Two means from different subsets of a textured cell are incomparable.
// In particular the moving silhouette can otherwise trigger its own retreat.
fn stable_cells(values: &mut [u32; GRID * GRID], before: &Mask, current: &Mask) {
    for (i, value) in values.iter_mut().enumerate() {
        if before[i] != current[i] {
            *value = u32::MAX;
        }
    }
}
fn mask(dib: &mut Surface, origin: POINT, area: Rect) -> Mask {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mut mask = [0; GRID * GRID];
    if w <= 0 || h <= 0 {
        return mask;
    }
    let stride = dib.w;
    let n = GRID * 3;
    let pixels = unsafe {
        GdiFlush();
        dib.pixels()
    };
    for (y, row) in pixels.chunks_exact(stride).enumerate() {
        let sy = origin.y + y as i32 - area.top;
        if !(0..h).contains(&sy) {
            continue;
        }
        let j = sy as usize * n / h as usize;
        for (x, p) in row.iter().enumerate() {
            let sx = origin.x + x as i32 - area.left;
            if p >> 24 == 0 || !(0..w).contains(&sx) {
                continue;
            }
            let i = sx as usize * n / w as usize;
            mask[(j / 3) * GRID + i / 3] |= 1 << ((j % 3) * 3 + i % 3);
        }
    }
    mask
}
struct Worker {
    tx: SyncSender<Request>,
    rx: Receiver<(Request, Option<Activity>)>,
}
impl Worker {
    fn new() -> Option<Self> {
        let (tx, requests) = sync_channel::<Request>(1);
        let (answers, rx) = sync_channel(1);
        std::thread::Builder::new()
            .name("Background".into())
            .spawn(move || {
                let mut history = History::default();
                let start = Instant::now();
                let mut epoch = 0;
                let mut previous = [0; GRID * GRID];
                let mut surface = None;
                loop {
                    use std::sync::mpsc::RecvTimeoutError::*;
                    let q = match requests.recv_timeout(if surface.is_some() {
                        std::time::Duration::from_millis(500)
                    } else {
                        std::time::Duration::MAX
                    }) {
                        Ok(q) => q,
                        Err(Timeout) => {
                            surface = None;
                            history = History::default();
                            continue;
                        }
                        Err(Disconnected) => break,
                    };
                    if q.sent.elapsed().as_millis() > 180 {
                        continue;
                    }
                    if q.epoch != epoch {
                        history = History::default();
                        epoch = q.epoch;
                    }
                    if surface.is_none() {
                        surface = Surface::new(GRID * 3, GRID * 3);
                    }
                    let data = surface
                        .as_mut()
                        .and_then(|dib| sample(dib, q.area, &q.mask));
                    let map = if let Some(mut values) = data {
                        stable_cells(&mut values, &previous, &q.mask);
                        previous = q.mask;
                        history.observe(start.elapsed().as_secs_f64(), q.area, &values)
                    } else {
                        history = History::default();
                        None
                    };
                    let _ = answers.try_send((q, map));
                }
            })
            .ok()?;
        Some(Self { tx, rx })
    }
}

fn sample(dib: &mut Surface, area: Rect, mask: &Mask) -> Option<[u32; GRID * GRID]> {
    let w = area.right - area.left;
    let h = area.bottom - area.top;
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return None;
        }
        // Do not request CAPTUREBLT (layered windows). No display-affinity
        // changes: the user can still record their pet.
        let ok = SetStretchBltMode(dib.dc, COLORONCOLOR) != 0
            && StretchBlt(
                dib.dc,
                0,
                0,
                dib.w as i32,
                dib.h as i32,
                dc,
                area.left,
                area.top,
                w,
                h,
                SRCCOPY,
            ) != 0;
        ReleaseDC(null_mut(), dc);
        let flushed = GdiFlush() != 0;
        let pixels = dib.pixels();
        let mut values = [0; GRID * GRID];
        if ok && flushed {
            for (i, v) in values.iter_mut().enumerate() {
                let base = (i / GRID * GRID * 3 + i % GRID) * 3;
                let mut rgb = [0u32; 3];
                let count = 9 - mask[i].count_ones();
                if count < 3 {
                    *v = u32::MAX;
                    continue;
                }
                for y in 0..3 {
                    for x in 0..3 {
                        if mask[i] & (1 << (y * 3 + x)) != 0 {
                            continue;
                        }
                        let p = pixels[base + y * GRID * 3 + x];
                        for (c, total) in rgb.iter_mut().enumerate() {
                            *total += (p >> (c * 8)) & 255;
                        }
                    }
                }
                *v = (rgb[0] / count) | ((rgb[1] / count) << 8) | ((rgb[2] / count) << 16);
            }
        }
        pixels.fill(0);
        (ok && flushed).then_some(values)
    }
}

#[test]
fn shifting_silhouette_is_not_background_motion() {
    let mut history = History::default();
    let area = Rect::new(0, 0, 480, 480);
    let mut previous = [0; GRID * GRID];
    for i in 0..8 {
        let mut current = [0; GRID * GRID];
        current[..GRID].fill(1 << (i % 3));
        let mut values = [if i % 2 == 0 { 0 } else { 0xffffff }; GRID * GRID];
        stable_cells(&mut values, &previous, &current);
        previous = current;
        if let Some(map) = history.observe(i as f64 * 0.1, area, &values) {
            assert_eq!(map.rows[0], 0);
            if i >= 2 {
                assert_ne!(map.rows[1], 0);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Scanner {
    worker: Option<Worker>,
    active: Option<Rect>,
    epoch: u64,
    due: f64,
    burst: u8,
}
impl Scanner {
    pub fn reset(&mut self) {
        if self.active.take().is_some() {
            self.epoch = self.epoch.wrapping_add(1);
        }
        self.due = 0.;
        self.burst = 0;
    }
    pub fn update(
        &mut self,
        now: f64,
        area: Rect,
        space: &mut lyutsik::behavior::space::Space,
        dib: Option<&mut Surface>,
        origin: POINT,
    ) {
        if !space.sampling {
            self.reset();
            return;
        }
        if self.active != Some(area) {
            self.reset();
            self.active = Some(area);
        }
        if self.worker.is_none() {
            if now < self.due {
                return;
            }
            self.worker = Worker::new();
        }
        let Some(w) = &self.worker else {
            self.due = now + 1.;
            return;
        };
        if let Ok((q, map)) = w.rx.try_recv() {
            if q.epoch == self.epoch && q.area == area && q.sent.elapsed().as_millis() <= 250 {
                space.observe(now, map);
            }
        }
        if now >= self.due {
            let Some(dib) = dib else {
                return;
            };
            let _ = w.tx.try_send(Request {
                area,
                mask: mask(dib, origin, area),
                epoch: self.epoch,
                sent: Instant::now(),
            });
            self.burst = (self.burst + 1) % 6;
            self.due = now + if self.burst == 0 { 0.19 } else { 0.105 };
        }
    }
}
