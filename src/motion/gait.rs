//! One footfall clock, four independent contacts. The stride advances by
//! distance on the ground, including the arc swept by a turning shoulder.
use super::{angle_difference, direction, norm};
use crate::{
    maths::{ease, V},
    model::Frame,
};

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub root: V,
    pub angle: f32,
    pub scale: f32,
    pub length: f32,
}

fn rotate(v: V, forward: V) -> V {
    V::xyz(
        v.x * forward.x - v.y * forward.y,
        v.y * forward.x + v.x * forward.y,
        v.z,
    )
}

fn inverse(v: V, forward: V) -> V {
    rotate(v, V::xyz(forward.x, -forward.y, 0.))
}

fn horizontal(v: V) -> V {
    V::xyz(v.x, v.y, 0.)
}

fn bounded(v: V, extent: f32) -> V {
    v * (extent / norm(v).max(extent))
}

/// Anatomical order FL, FR, HL, HR. The heel is the proximal end of the
/// main Paw capsule. A planted pad also keeps its toes facing the same way.
#[derive(Clone, Copy, Debug)]
pub struct Foot {
    pub planted: bool,
    pub heel: V,
    pub yaw: f32,
    home: V,
    anchor: V,
    facing: f32,
    previous: f32,
    release: f32,
    landing_delay: f32,
    resume: Option<f32>,
    elapsed: f32,
}

impl Foot {
    fn new(home: V) -> Self {
        Self {
            home,
            heel: home,
            yaw: 0.,
            planted: true,
            anchor: V::default(),
            facing: 0.,
            previous: 0.,
            release: 0.,
            landing_delay: 0.,
            resume: None,
            elapsed: 1.,
        }
    }

    pub fn lift(&self) -> f32 {
        self.heel.z - self.home.z
    }

    fn plant(&mut self, body: Placement, forward: V) {
        self.anchor = body.root + rotate(horizontal(self.heel), forward) * body.scale;
        self.facing = body.angle + self.yaw;
        if !self.planted {
            self.elapsed = 0.;
        }
        self.planted = true;
    }

    // Halt the phase clock when the body stops. Finish an airborne foot
    // first, then replace the diagonal pairs in succession under the body.
    fn finish(&mut self, i: usize, time: f32, start: bool) {
        if start {
            self.resume = None;
            self.anchor = self.heel;
            self.facing = self.yaw;
            self.landing_delay = if !self.planted {
                0.
            } else if i == 0 || i == 3 {
                0.105
            } else {
                0.22
            };
        }
        let q = ((time - self.landing_delay) / 0.11).clamp(0., 1.);
        if q <= 0. {
            return;
        }
        let height = (norm(self.anchor - self.home) * 0.45).min(6.);
        if height < 0.0001 && self.facing.abs() < 0.0001 {
            self.planted = true;
            return;
        }
        self.heel = self.anchor.mix(self.home, ease(q));
        self.heel.z += height * (4. * q * (1. - q));
        self.yaw = self.facing * (1. - ease(q));
        if q >= 1. && !self.planted {
            self.elapsed = 0.;
        }
        self.planted = q >= 1.;
    }
}

pub struct Gait {
    pub feet: [Foot; 4],
    pub phase: f32,
    pub running: bool,
    pub active: bool,
    pub(crate) shoulders: f32,
    pub(crate) tail: f32,
    blend: f32,
    settling: f32,
}

// Touchdown phases of the walk (alternating diagonals) and bound (front
// pair followed by hind pair). Signed offsets keep the transition continuous.
const WALK: [f32; 4] = [0., 0.50, 0.62, 0.12];
const RUN: [f32; 4] = [-0.34, 0.58, 0.205, 0.125];

impl Gait {
    pub(super) fn new(home: &Frame) -> Self {
        Self {
            feet: std::array::from_fn(|i| Foot::new(home.paw(i).with_w(0.))),
            phase: 0.15,
            running: false,
            active: false,
            shoulders: 0.,
            tail: 0.,
            blend: 0.,
            settling: 0.,
        }
    }

    pub(super) fn reset(&mut self) {
        self.active = false;
        self.settling = 0.;
        self.blend = 0.;
        self.running = false;
        self.phase = 0.15;
        self.shoulders = 0.;
        self.tail = 0.;
        for foot in &mut self.feet {
            *foot = Foot {
                elapsed: foot.elapsed,
                ..Foot::new(foot.home)
            };
        }
    }

    pub(super) fn step(&mut self, body: Placement, delta: V, turn: f32, dt: f32) {
        for foot in &mut self.feet {
            foot.elapsed += dt;
        }
        let l = body.length;
        let linear = norm(delta) / l;
        let arc = 0.355 * turn;
        let path = linear.hypot(arc);
        self.shoulders +=
            (turn / (dt * super::MAX_TURN) - self.shoulders) * (1. - (-dt * 17.).exp());
        self.tail += (self.shoulders - self.tail) * (1. - (-dt * 8.).exp());
        if path < 1e-7 {
            if self.active {
                let start = self.settling == 0.;
                self.settling += dt;
                for (i, foot) in self.feet.iter_mut().enumerate() {
                    foot.finish(i, self.settling, start);
                }
                if self.settling >= 0.34 {
                    self.reset();
                }
            }
            return;
        }
        if !self.active || self.settling > 0. {
            let from = Placement {
                root: body.root - delta * body.scale,
                angle: body.angle - turn,
                ..body
            };
            let forward = direction(from.angle);
            for (i, foot) in self.feet.iter_mut().enumerate() {
                if foot.planted {
                    foot.plant(from, forward);
                } else {
                    // Finish the short, already started recovery arc even if
                    // a new turn interrupts the stop halfway through it.
                    foot.resume = Some(self.settling);
                }
                foot.previous =
                    (self.phase + WALK[i] + (RUN[i] - WALK[i]) * self.blend).rem_euclid(1.);
            }
            self.settling = 0.;
            self.active = true;
        }

        let speed = linear / dt;
        self.running = speed > if self.running { 1.65 } else { 2.1 };
        let stride = 0.46 + 0.48 * self.blend;
        let step = path / stride;
        self.phase = (self.phase + step).fract();
        // Keep all four clocks moving forward while changing gait.
        let rate = 1.25 * step;
        self.blend += ((self.running as u8 as f32) - self.blend).clamp(-rate, rate);
        let duty = 0.59 - 0.29 * self.blend;
        let forward = direction(body.angle);
        let per_cycle = inverse(delta, forward) * step.recip();
        let curvature = turn / step;

        for (i, foot) in self.feet.iter_mut().enumerate() {
            let phase = (self.phase + WALK[i] + (RUN[i] - WALK[i]) * self.blend).rem_euclid(1.);
            let wrapped = phase < foot.previous;
            foot.previous = phase;
            if let Some(t) = foot.resume {
                foot.finish(i, t + dt, false);
                if foot.planted {
                    foot.resume = None;
                    foot.plant(body, forward);
                } else {
                    foot.resume = Some(t + dt);
                }
                continue;
            }
            let source = inverse(foot.anchor - body.root, forward) * body.scale.recip();
            let origin = source + V::xyz(0., 0., foot.home.z);
            let yaw = angle_difference(foot.facing, body.angle);
            let grounded = foot.planted;
            if grounded {
                foot.heel = origin;
                foot.yaw = yaw;
                let drift = norm(origin - foot.home);
                // A fresh touchdown has to take weight even during a pivot.
                if foot.elapsed < 0.04 || (phase < duty && drift <= l * 0.205 && yaw.abs() < 0.52) {
                    continue;
                }
                foot.planted = false;
                foot.release = phase;
                foot.elapsed = 0.;
                // At release the heel still touches the ground. Keep its
                // world anchor through this sample: the swing reach limit
                // would otherwise pull it sideways before any lift.
                continue;
            } else if wrapped {
                foot.release -= 1.;
            }

            // Instantaneous velocity of this foot's attachment = translation
            // + angular velocity crossed with the attachment radius.
            let tangent = V::xyz(-foot.home.y, foot.home.x, 0.);
            let stride = per_cycle + tangent * curvature;
            // After a late release (e.g. a pivot interrupted by a DPI
            // change), finish the swing even if the phase has rolled over.
            let until = if foot.release < 0. { 0. } else { 1. };
            let q = ((phase - foot.release) / (until - foot.release)).min(foot.elapsed / 0.055);
            let advance = duty * 0.5 - phase + until;
            let lead = bounded(stride * advance, 0.31 * l);
            let landing = foot.home + lead;
            let facing = (curvature * advance).clamp(-0.4, 0.4);
            if q >= 1. {
                foot.heel = landing;
                foot.yaw = facing;
                foot.plant(body, forward);
            } else {
                let transfer = ease(q);
                let swing = origin.mix(landing, transfer);
                let lift = if i < 2 { 0.082 } else { 0.072 } + self.blend * 0.05;
                foot.heel = foot.home + bounded(swing - foot.home, 0.235 * l);
                foot.heel.z += l * lift * (4. * q * (1. - q));
                foot.yaw = yaw + angle_difference(facing, yaw) * transfer;
            }
        }
    }
}
