//! Short, interruptible reactions measured on the input clock.
use crate::{
    animation::Act,
    input::{Input, Pointer, Wheel},
    maths::V,
    motion::Motion,
};
use std::f64::consts::PI;

struct Sweep {
    start: f64,
    duration: f64,
    right: bool,
    up: bool,
    pending: i32,
    next: bool,
}

#[derive(Default)]
pub(crate) struct Reactions {
    sweep: Option<Sweep>,
    path: Circles,
    rest: Option<Rest>,
    stroke: Option<Stroke>,
    pet: Option<f64>,
    pub eyes: V,
    pub head: V,
}
impl Reactions {
    pub fn cancel(&mut self) {
        self.stroke = None;
        self.pet = None;
        self.sweep = None;
        self.rest = None;
        self.path.clear();
        self.eyes = V::default();
        self.head = V::default();
    }
    pub fn digging(&mut self, now: f64, wheel: Wheel) -> Option<(Act, f32)> {
        if wheel.first != 0 {
            let s = self.sweep.get_or_insert(Sweep {
                start: now,
                duration: period(wheel.first.into()),
                right: false,
                up: wheel.first > 0,
                pending: 0,
                next: true,
            });
            s.pending = wheel.burst;
            s.next = true;
        }
        let s = self.sweep.as_mut()?;
        while now >= s.start + s.duration {
            if !s.next {
                self.sweep = None;
                return None;
            }
            s.start += s.duration;
            s.duration = period(s.pending);
            s.up = s.pending > 0;
            s.right = !s.right;
            s.next = false;
        }
        Some((
            Act::Dig {
                right: s.right,
                up: s.up,
            },
            ((now - s.start) / s.duration) as f32,
        ))
    }
}
fn period(delta: i32) -> f64 {
    0.19 - 0.058 * (delta.unsigned_abs() as f64 / 180.).min(1.)
}

// Use signed turning of successive chords in screen space, independent
// of the cat's foreshortening. Bound history and ignore quantization jitter.
#[derive(Clone, Copy, Default)]
struct Segment {
    from: f64,
    length: f64,
    turn: f64,
}
const CAP: usize = 256;
struct Circles {
    history: [Segment; CAP],
    next: usize,
    count: usize,
    last: Option<(Pointer, f64)>,
    bearing: Option<(f64, f64)>,
}
impl Default for Circles {
    fn default() -> Self {
        Self {
            history: [Segment::default(); CAP],
            next: 0,
            count: 0,
            last: None,
            bearing: None,
        }
    }
}
impl Circles {
    fn clear(&mut self) {
        self.last = None;
        self.bearing = None;
        self.count = 0;
    }
    fn observe(&mut self, t: f64, p: Pointer, len: f32) -> bool {
        let Some((q, from)) = self.last else {
            self.last = Some((p, t));
            return false;
        };
        if t - from > 1.5 {
            self.clear();
            self.last = Some((p, t));
            return false;
        }
        let dx = p.x as f64 - q.x as f64;
        let dy = p.y as f64 - q.y as f64;
        let length = dx.hypot(dy) / len as f64;
        if length < 0.043 || t - from < 0.005 {
            return false;
        }
        self.last = Some((p, t));
        let turn = self
            .bearing
            .replace((dx, dy))
            .map_or(0., |(x, y)| (x * dy - y * dx).atan2(x * dx + y * dy));
        // A reversal on a line has no well-defined winding direction.
        if turn.abs() > PI - 0.18 {
            self.count = 0;
        }
        self.history[self.next] = Segment { from, length, turn };
        self.next = (self.next + 1) % CAP;
        self.count = (self.count + 1).min(CAP);
        let (mut arc, mut distance) = (0f64, 0f64);
        for i in 1..=self.count {
            let seg = self.history[(self.next + CAP - i) % CAP];
            if t - seg.from > 1.5 {
                break;
            }
            distance += seg.length;
            // Do not count the turn into the oldest chord from outside the window.
            // Accumulate in double precision, round once to the model’s precision.
            if distance as f32 >= 3. && arc.abs() as f32 >= (3. * PI) as f32 {
                return true;
            }
            arc += seg.turn;
        }
        false
    }
}

pub const FALL: f64 = 1.1;
pub const RISE: f64 = 0.85;
struct Rest {
    onset: f64,
    moved: f64,
    rising: Option<f64>,
}

impl Reactions {
    pub fn update(
        &mut self,
        now: f64,
        p: Pointer,
        length: f32,
        m: &Motion,
        input: Input,
        dt: f32,
    ) -> Option<(Act, f32)> {
        if let Some(sweep) = self.digging(now, input.wheel) {
            self.stroke = None;
            self.pet = None;
            self.rest = None;
            self.path.clear();
            self.head = V::default();
            self.eyes = V::default();
            return Some(sweep);
        }
        let moved = m.last != Some(p);
        if let Some(rest) = &mut self.rest {
            if moved {
                rest.moved = now;
            }
            let age = now - rest.onset;
            if age < FALL {
                return Some((Act::Fall, age as f32));
            }
            let start = (rest.onset + FALL).max(rest.moved) + 0.6;
            if now >= start {
                rest.rising.get_or_insert(start);
            }
            if let Some(at) = rest.rising {
                if moved || now - at >= RISE {
                    self.cancel();
                    return None;
                }
                return Some((Act::Rise, (now - at) as f32));
            }
            let target = V::xyz(
                ((p.x as f32 - m.x) / length).clamp(-1., 1.),
                ((m.y - p.y as f32) / length - 0.3).clamp(-1., 1.),
                0.,
            );
            self.head = self.head.mix(self.eyes, 1. - (-dt * 8.).exp());
            self.eyes = self.eyes.mix(target, 1. - (-dt * 40.).exp());
            return Some((Act::Watch, (age - FALL) as f32));
        }
        if input.held {
            self.path.clear();
            self.stroke = None;
        } else if self.path.observe(now, p, length) {
            self.stroke = None;
            self.pet = None;
            self.path.clear();
            self.rest = Some(Rest {
                onset: now,
                moved: now,
                rising: None,
            });
            return Some((Act::Fall, 0.));
        }
        if let Some(start) = self.pet {
            if now - start < 2. {
                return Some((Act::Pet, (now - start) as f32));
            }
            self.pet = None;
        }
        if !input.fur || input.held || input.typing {
            self.stroke = None;
        } else {
            let point = V::xyz(p.x as f32, p.y as f32, 0.);
            let stroke = self.stroke.get_or_insert_with(|| Stroke::new(now, point));
            if stroke.trace(now, point, length) {
                self.stroke = None;
                self.pet = Some(now);
                return Some((Act::Pet, 0.));
            }
            if stroke.axis != V::default() && now - stroke.last_move < 0.16 {
                return Some((Act::Idle, 0.));
            }
        }
        None
    }
}

/// Track extents along the first pass, not accumulated pointer noise.
/// A turn counts only when the return pass itself has enough travel.
struct Stroke {
    start: f64,
    last_move: f64,
    base: V,
    axis: V,
    peak: f32,
    reversals: u8,
}
impl Stroke {
    fn new(now: f64, base: V) -> Self {
        Self {
            start: now,
            last_move: now,
            base,
            axis: V::default(),
            peak: 0.,
            reversals: 0,
        }
    }
    fn trace(&mut self, now: f64, p: V, len: f32) -> bool {
        let delta = p - self.base;
        let d = delta.dot(delta).sqrt();
        if now - self.start > 1.5 || d > len * 1.6 {
            *self = Self::new(now, p);
            return false;
        }
        if self.axis == V::default() {
            if d == 0. {
                self.start = now;
            }
            if d < 0.04 * len {
                return false;
            }
            self.axis = delta.unit();
        }
        let x = delta.dot(self.axis);
        let lateral = (delta.x * self.axis.y - delta.y * self.axis.x).abs();
        if lateral > 0.14 * len + 0.32 * x.abs() {
            *self = Self::new(now, p);
            return false;
        }
        if x > self.peak {
            self.peak = x;
            self.last_move = now;
        } else if self.peak - x >= len * 0.025 {
            if self.peak / len >= 0.15 {
                self.reversals += 1;
            } else {
                self.reversals = 0;
            }
            self.base += self.axis * self.peak;
            self.axis = self.axis * (-1.);
            self.peak -= x;
            self.last_move = now;
        }
        self.reversals >= 2 && self.peak / len >= 0.15
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inclusive_turn_distance_and_time() {
        // Seven equal chords, six 90 degree changes of bearing.
        for sign in [-1, 1] {
            for (duration, length, expected) in
                [(1.5, 70., true), (1.5001, 70., false), (1.5, 70.1, false)]
            {
                let mut path = Circles::default();
                for i in 0..=7 {
                    let (x, y) = [(0, 0), (30, 0), (30, 30), (0, 30)][i % 4];
                    let p = Pointer { x, y: y * sign };
                    assert_eq!(
                        path.observe(i as f64 * duration / 7., p, length),
                        i == 7 && expected
                    );
                }
            }
        }
    }

    #[test]
    fn three_minimum_passes_on_deadline() {
        for (duration, distance, expected) in
            [(1.5, 15., true), (1.5001, 15., false), (1.5, 14., false)]
        {
            let mut trace = Stroke::new(0., V::default());
            for (i, x) in [distance, 0., distance].into_iter().enumerate() {
                assert_eq!(
                    trace.trace((i + 1) as f64 * duration / 3., V::xyz(x, 0., 0.), 100.),
                    i == 2 && expected
                );
            }
        }
    }
}
