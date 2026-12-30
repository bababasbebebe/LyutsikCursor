//! Short-lived observations in physical screen coordinates.
use crate::input::Pointer;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

impl Rect {
    pub fn intersects(self, b: Self) -> bool {
        self.left < b.right && self.top < b.bottom && self.right > b.left && self.bottom > b.top
    }
    pub fn contains(self, b: Self) -> bool {
        self.left <= b.left && self.top <= b.top && self.right >= b.right && self.bottom >= b.bottom
    }
    pub fn near(p: Pointer, l: f32, work: Self) -> Self {
        let r = (3.25 * l).ceil() as i32;
        Self::new(
            (p.x - r).max(work.left),
            (p.y - r).max(work.top),
            (p.x + r).min(work.right),
            (p.y + r).min(work.bottom),
        )
    }
}

/// One bit per cell. No screen colours cross into the animation thread.
pub const GRID: usize = 48;
#[derive(Clone, Copy, Debug)]
pub struct Activity {
    pub area: Rect,
    pub rows: [u64; GRID],
}
impl Activity {
    pub fn empty(area: Rect) -> Self {
        Self {
            area,
            rows: [0; GRID],
        }
    }
    fn span(&self, b: Rect) -> (u64, std::ops::Range<usize>) {
        let a = self.area;
        let edge = |x: i32, lo: i32, hi: i32, upper: bool| {
            let d = (hi - lo).max(1);
            (((x - lo) * GRID as i32 + if upper { d - 1 } else { 0 }) / d).clamp(0, GRID as i32)
                as usize
        };
        let mask = (1u64 << edge(b.right, a.left, a.right, true))
            - (1u64 << edge(b.left, a.left, a.right, false));
        (
            mask,
            edge(b.top, a.top, a.bottom, false)..edge(b.bottom, a.top, a.bottom, true),
        )
    }
    pub fn mark(&mut self, b: Rect) {
        let (mask, ys) = self.span(b);
        for y in ys {
            self.rows[y] |= mask;
        }
    }
    pub fn changes(&self, b: Rect) -> u32 {
        let (mask, ys) = self.span(b);
        ys.map(|y| (self.rows[y] & mask).count_ones()).sum()
    }
}

/// A cell must change twice within a short burst. Reject a lone blink,
/// sporadic noise and gaps in observation. Only coarse statistics survive.
pub struct History {
    area: Rect,
    last: f64,
    mean: [u32; GRID * GRID],
    recent: [u8; GRID * GRID],
    hot: [u8; GRID * GRID],
}
impl Default for History {
    fn default() -> Self {
        Self {
            area: Rect::default(),
            last: 0.,
            mean: [0; GRID * GRID],
            recent: [0; GRID * GRID],
            hot: [0; GRID * GRID],
        }
    }
}
impl History {
    pub fn observe(
        &mut self,
        now: f64,
        area: Rect,
        averages: &[u32; GRID * GRID],
    ) -> Option<Activity> {
        let fresh = area != self.area || now - self.last > 0.42;
        self.area = area;
        self.last = now;
        if fresh {
            self.recent.fill(0);
            self.hot.fill(0);
            self.mean.copy_from_slice(averages);
            return None;
        }
        let mut map = Activity::empty(area);
        for (i, &sample) in averages.iter().enumerate() {
            let prev = std::mem::replace(&mut self.mean[i], sample);
            if sample == u32::MAX || prev == u32::MAX {
                self.recent[i] = 0;
                self.hot[i] = 0;
                continue;
            }
            let changed = [0, 8, 16]
                .iter()
                .any(|shift| ((prev >> shift) & 255u32).abs_diff((sample >> shift) & 255u32) >= 18);
            if changed && self.recent[i] > 0 {
                self.hot[i] = 4;
            }
            if changed {
                self.recent[i] = 3;
            } else {
                self.recent[i] = self.recent[i].saturating_sub(1);
            }
            if self.hot[i] > 0 {
                self.hot[i] -= 1;
                map.rows[i / GRID] |= 1 << (i % GRID);
            }
        }
        Some(map)
    }
}

#[derive(Default)]
pub(crate) struct Series {
    times: Option<(u64, u64)>,
    due: bool,
    started: bool,
}
impl Series {
    pub fn running(&self) -> bool {
        self.started
    }
    pub fn tick(&mut self, now: f64, reset: bool, typing: bool) {
        // Compare timestamps in integral nanoseconds. For example, 4.001
        // rounds above 3.001 + 1.0 in binary floating point.
        const SECOND: u64 = 1_000_000_000;
        let now = (now * SECOND as f64).round() as u64;
        if reset
            || self
                .times
                .is_some_and(|(_, last)| now.saturating_sub(last) > SECOND)
        {
            *self = Self::default();
        }
        if typing {
            let (start, last) = self.times.get_or_insert((now, now));
            *last = now;
            self.due |= now.saturating_sub(*start) >= 5 * SECOND;
        }
    }
    pub fn ready(&mut self, free: bool) -> bool {
        let ready = self.due && !self.started && free;
        self.started |= ready;
        ready
    }
}
