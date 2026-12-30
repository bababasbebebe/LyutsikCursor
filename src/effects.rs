//! Short-lived tongue contacts in physical desktop pixels.
use crate::{context::Rect, input::Pointer};

const LIFETIME: f64 = 0.6;

#[derive(Clone, Copy)]
struct Stroke {
    from: Pointer,
    to: Pointer,
    radius: f32,
    expires: f64,
}

impl Stroke {
    fn bounds(&self) -> Rect {
        let r = self.radius.floor() as i32;
        Rect::new(
            self.from.x.min(self.to.x).saturating_sub(r),
            self.from.y.min(self.to.y).saturating_sub(r),
            self.from.x.max(self.to.x).saturating_add(r + 1),
            self.from.y.max(self.to.y).saturating_add(r + 1),
        )
    }
}

#[derive(Default)]
pub struct Trail {
    // Fixed ring, enough for a full lifetime even at 240 Hz.
    ring: [[Option<Stroke>; 32]; 5],
    next: usize,
    count: usize,
    previous: Option<(Pointer, f64)>,
    now: f64,
}

impl Trail {
    pub fn update(&mut self, now: f64, contact: Option<Pointer>, length: f32) {
        self.now = now;
        let ring = self.ring.as_flattened_mut();
        while self.count > 0 {
            let first = (self.next + ring.len() - self.count) % ring.len();
            if ring[first].is_some_and(|s| s.expires > now) {
                break;
            }
            ring[first] = None;
            self.count -= 1;
        }
        let Some(to) = contact.filter(|_| length.is_finite() && length > 0.) else {
            self.previous = None;
            return;
        };
        let mut from = to;
        if let Some((p, time)) = self.previous.replace((to, now)) {
            if p == to {
                return;
            }
            // Never join across an interruption, a skipped burst of frames,
            // or a pointer jump. Keep the two separate contact dots instead.
            let distance = (to.x.abs_diff(p.x) as f32).hypot(to.y.abs_diff(p.y) as f32);
            if now - time <= 0.1 && distance <= (0.45 * length).min(256.) {
                from = p;
            }
        }
        ring[self.next] = Some(Stroke {
            from,
            to,
            // Allow for a pixel's half diagonal even at the smallest scale.
            radius: (0.035 * length).min(0.05 * length - 0.71).clamp(0.5, 14.),
            expires: now + LIFETIME,
        });
        self.next = (self.next + 1) % ring.len();
        self.count = (self.count + 1).min(ring.len());
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn strokes(&self) -> impl Iterator<Item = &Stroke> {
        let ring = self.ring.as_flattened();
        (1..=self.count)
            .filter_map(move |i| ring[(self.next + ring.len() - i) % ring.len()].as_ref())
    }

    /// Newest first, so a bounded window pool favours the current contact.
    pub fn regions(&self) -> impl Iterator<Item = Rect> + '_ {
        self.strokes().map(Stroke::bounds)
    }

    /// Replace the transparent tile with a premultiplied BGRA image.
    pub fn paint(&self, origin: Pointer, width: usize, pixels: &mut [u32]) {
        pixels.fill(0);
        if width == 0 {
            return;
        }
        let height = pixels.len() / width;
        let x = |v: i32| v.saturating_sub(origin.x).clamp(0, width as i32) as usize;
        let y = |v: i32| v.saturating_sub(origin.y).clamp(0, height as i32) as usize;
        for s in self.strokes() {
            let b = s.bounds();
            let (left, right) = (x(b.left), x(b.right));
            if left >= right {
                continue;
            }
            let dx = (s.to.x - s.from.x) as f32;
            let dy = (s.to.y - s.from.y) as f32;
            let inv = (dx * dx + dy * dy).max(1.).recip();
            let alpha = 112. * ((s.expires - self.now) / LIFETIME) as f32;
            for j in y(b.top)..y(b.bottom) {
                let py = (origin.y + j as i32 - s.from.y) as f32;
                let row = &mut pixels[j * width..][left..right];
                for (i, dst) in row.iter_mut().enumerate() {
                    let px = (origin.x + (left + i) as i32 - s.from.x) as f32;
                    let t = ((px * dx + py * dy) * inv).clamp(0., 1.);
                    let (u, v) = (px - t * dx, py - t * dy);
                    let edge = s.radius - (u * u + v * v).sqrt();
                    let a = (alpha * edge.clamp(0., 1.)).round() as u32;
                    // Soft blue. Maximum coverage keeps joints translucent,
                    // independent of sampling rate and draw order.
                    if a > *dst >> 24 {
                        *dst = (a << 24) | ((a * 135 / 255) << 16) | ((a * 225 / 255) << 8) | a;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i32, y: i32) -> Pointer {
        Pointer { x, y }
    }

    #[test]
    fn diagonal_four_lengths_stays_centred_and_translucent() {
        for (length, hz) in [(60., 30), (129.22, 60), (550., 120)] {
            let run = (length * 4. * std::f32::consts::FRAC_1_SQRT_2).round() as i32;
            let mut trail = Trail::default();
            for i in 0..=hz / 2 {
                let d = 2 * run * i / hz;
                trail.update(i as f64 / hz as f64, Some(p(d - run, d)), length);
            }
            let size = run as usize + 41;
            let mut image = vec![0; size * size];
            trail.paint(p(-run - 20, -20), size, &mut image);
            let mut width = 0f32;
            for i in 20..=20 + run as usize {
                assert!(image[i * size + i] > 0, "missing centre at {i}");
            }
            for (j, row) in image.chunks_exact(size).enumerate() {
                for (i, &pixel) in row.iter().enumerate().filter(|(_, c)| **c != 0) {
                    let a = pixel >> 24;
                    assert!((1..=112).contains(&a));
                    assert!([0, 8, 16].iter().all(|shift| (pixel >> shift) & 255 <= a));
                    let distance = (i.abs_diff(j) as f32 + 1.) * std::f32::consts::FRAC_1_SQRT_2;
                    width = width.max(2. * distance / length);
                    assert!(2. * distance <= 0.10 * length);
                    assert_eq!(image[i * size + j], pixel);
                }
            }
            println!("T01 L={length} Hz={hz} width<={width:.6}L centre=0 (symmetric)");
        }
    }

    #[test]
    fn right_angle_leaves_corner_clear_across_tile_seams() {
        let mut trail = Trail::default();
        for i in 0..=20 {
            let point = p(9 * (i - 10).min(0), 9 * (i - 10).max(0));
            trail.update(i as f64 * 0.02, Some(point), 100.);
        }
        let mut image = [0; 128 * 128];
        trail.paint(p(-96, -8), 128, &mut image);
        for y in 0..128 {
            for x in 0..128 {
                let visible = image[y * 128 + x] != 0;
                if (y == 8 && (6..=96).contains(&x)) || (x == 96 && (8..=98).contains(&y)) {
                    assert!(visible);
                }
                if x < 92 && y > 12 {
                    assert!(!visible);
                }
            }
        }
        let mut tile = [0; 16 * 128];
        for x in (0..128).step_by(16) {
            trail.paint(p(x as i32 - 96, -8), 16, &mut tile);
            for y in 0..128 {
                assert_eq!(&tile[y * 16..][..16], &image[y * 128 + x..][..16]);
            }
        }
    }

    #[test]
    fn jumps_breaks_and_missing_frames_do_not_draw_bridges() {
        let mut trail = Trail::default();
        for (time, x) in [
            (0., Some(0)),
            (0.02, Some(100)),
            (0.03, None),
            (0.04, Some(120)),
            (0.2, Some(140)),
        ] {
            trail.update(time, x.map(|x| p(x, 0)), 100.);
        }
        let mut row = [0; 141];
        trail.paint(p(0, 0), 141, &mut row);
        for i in [0, 100, 120, 140] {
            assert_ne!(row[i], 0);
        }
        for i in [50, 110, 130] {
            assert_eq!(row[i], 0);
        }
    }

    #[test]
    fn each_contact_fades_on_its_own_clock_and_release_adds_nothing() {
        let mut trail = Trail::default();
        let mut row = [0; 101];
        for (now, point, expected) in [
            (0., Some(0), [112, 0]),
            (0.15, Some(0), [84, 0]),
            (0.3, Some(100), [56, 112]),
            (0.45, None, [28, 84]),
            (0.6, None, [0, 56]),
            (0.9, None, [0, 0]),
        ] {
            trail.update(now, point.map(|x| p(x, 0)), 100.);
            trail.paint(p(0, 0), row.len(), &mut row);
            assert_eq!([row[0] >> 24, row[100] >> 24], expected);
            println!("T02 t={now} alpha={expected:?}");
        }
        assert!(trail.is_empty());
        assert!(row.iter().all(|&pixel| pixel == 0));
    }

    #[test]
    fn fixed_ring_preserves_the_full_lifetime_at_240_hz() {
        let mut trail = Trail::default();
        for i in 0..=720 {
            trail.update(i as f64 / 240., Some(p(-i, 0)), 100.);
        }
        assert!((144..=145).contains(&trail.regions().count()));
        trail.update(3.6, None, 100.);
        assert!(trail.is_empty());
    }
}
