//! Cursor, body and contacts live in one ground plane. The renderer projects
//! its second axis onto the shorter vertical axis of the screen.
mod gait;
use crate::{
    animation::Act,
    input::Pointer,
    maths::{ease, V},
    model::{Frame, Model},
    render::{project, GROUND_Y},
};
use gait::Placement;
pub use gait::{Foot, Gait};
use std::f32::consts::{FRAC_PI_4, PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub scale: f32,
}

impl Screen {
    // Limit only the destination. Clamping the turning reference would
    // change the heading on reaching the top or a corner.
    fn contain(self, point: V, length: f32) -> V {
        let w = (self.right - self.left) as f32;
        let h = (self.bottom - self.top) as f32;
        let side = (0.50 * length).min(w * 0.45);
        let top = self.top as f32 + (0.93 * length).min(h * 0.70);
        let bottom = self.bottom as f32 - (0.24 * length).min(h * 0.25);
        V::xyz(
            point
                .x
                .clamp(self.left as f32 + side, self.right as f32 - side),
            point.y.clamp(-bottom / GROUND_Y, -top / GROUND_Y),
            0.,
        )
    }
}

fn ground(p: Pointer) -> V {
    V::xyz(p.x as f32, -(p.y as f32) / GROUND_Y, 0.)
}

fn norm(v: V) -> f32 {
    v.dot(v).sqrt()
}

fn direction(theta: f32) -> V {
    let (sin, cos) = theta.sin_cos();
    V::xyz(cos, sin, 0.)
}

/// Short signed difference, including the seam between -PI and PI.
pub fn angle_difference(to: f32, from: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

// Limits in body lengths and radians per second, independent of DPI.
const TOP_SPEED: f32 = 5.6;
const ACCELERATION: f32 = 18.;
const BRAKING: f32 = 26.;
const MAX_TURN: f32 = 7.6;
const TURN_ACCELERATION: f32 = 64.;

pub struct Motion {
    /// Origin shown in physical pixels, including the small lunge of a strike.
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    /// Projected length from the nose to the base of the tail at unit scale.
    pub length: f32,
    pub last: Option<Pointer>,
    // Ground positions in physical pixels before projection. The pointer
    // pulls a point at nose distance, allowing short movements within reach.
    root: V,
    lead: V,
    aim: V,
    reference: V,
    quiet: f32,
    reach: f32,
    grip: V,
    velocity: V,
    omega: f32,
    screen: Option<Screen>,
    lunge: f32,
    returning: bool,
    pub gait: Gait,
}

impl Motion {
    pub(crate) fn plant(&mut self) {
        self.root = V::xyz(self.x, -self.y / GROUND_Y, 0.);
        self.lead = self.root;
    }
    pub fn new(model: &Model) -> Self {
        let home = model.sample(Act::Idle, 0., false);
        let d = project(home.nose - home.tail_base, 0.);
        Self {
            x: 0.,
            y: 0.,
            angle: -FRAC_PI_4,
            length: d.x.hypot(d.y),
            last: None,
            root: V::default(),
            lead: V::default(),
            aim: V::default(),
            reference: V::default(),
            quiet: 0.,
            reach: home.nose.x,
            grip: model.sample(Act::Grab, 0., false).paw(0),
            velocity: V::default(),
            omega: 0.,
            screen: None,
            lunge: 0.,
            returning: false,
            gait: Gait::new(&home),
        }
    }

    pub fn speed(&self) -> f32 {
        norm(self.velocity)
    }

    pub fn turn_rate(&self) -> f32 {
        self.omega
    }

    pub fn moving(&self) -> bool {
        self.velocity.dot(self.velocity) > 0. || self.omega != 0.
    }

    pub(crate) fn screen_changed(&self, screen: Screen) -> bool {
        self.screen != Some(screen)
    }

    fn set_screen(&mut self, p: Pointer, s: Screen) {
        if let (Some(old), Some(last)) = (self.screen.replace(s), self.last) {
            // Only the units change. Preserve facing, fractional stride and
            // world contacts across a seam, including a change of DPI.
            if p == last && !self.moving() && !self.gait.active {
                // A stationary DPI or layout notification only invalidates
                // the surface. Keep a seated or sleeping cat at rest.
                self.root = s.contain(self.root, self.length * s.scale);
                self.lead = self.root;
                self.aim = direction(self.angle);
                self.reference = ground(p);
            } else if old.scale != s.scale {
                let cursor = ground(last);
                self.lead = cursor + (self.lead - cursor) * (s.scale / old.scale);
            }
            return;
        }
        let size = self.length * s.scale;
        if ((p.x - s.left) as f32) < size && (s.right - p.x) as f32 > size {
            self.angle = -3. * FRAC_PI_4;
        }
        self.aim = direction(self.angle);
        self.reference = ground(p);
        self.lead = self.reference - self.aim * (self.reach * s.scale);
        self.root = s.contain(self.lead, size);
    }

    /// Pull the body by the projected midpoint of the heels. Limit chase
    /// speed even if the pointer jumps across the whole virtual desktop.
    pub(crate) fn tow(&mut self, dt: f32, p: Pointer, s: Screen) {
        if self.screen_changed(s) {
            self.set_screen(p, s);
        }
        let moving = self.last.replace(p) != Some(p);
        let target = ground(p) - V::xyz(0., self.grip.z * 0.9075 * s.scale / GROUND_Y, 0.);
        let offset = target - self.root;
        let size = self.length * s.scale;
        let turn = if moving && norm(offset) > size * 0.16 {
            let yaw = angle_difference(offset.y.atan2(offset.x), self.angle);
            (yaw * 12.).clamp(-5., 5.) * dt
        } else {
            0.
        };
        self.angle = angle_difference(self.angle + turn, 0.);
        self.omega = turn / dt;
        self.aim = direction(self.angle);
        let goal = s.contain(target - self.aim * (self.grip.x * s.scale), size);
        let delta = goal - self.root;
        let distance = norm(delta);
        let shift = if distance < 0.03 {
            delta
        } else {
            delta * (1. - (-dt * 30.).exp()).min(TOP_SPEED * size * dt / distance)
        };
        self.root += shift;
        self.velocity = shift * (size * dt).recip();
        self.gait.step(
            Placement {
                root: self.root,
                angle: self.angle,
                scale: s.scale,
                length: self.length,
            },
            shift * s.scale.recip(),
            turn,
            dt,
        );
        self.lead = self.root;
        self.reference = ground(p);
        self.lunge = 0.;
        self.x = self.root.x;
        self.y = -self.root.y * GROUND_Y;
    }

    /// Solve the small residual at the wrists after blending. The same
    /// correction goes to both sides, with the elbows rebuilt from the shoulders.
    pub(crate) fn contact(&self, frame: &mut Frame, paws: f32) {
        let s = self.screen.unwrap().scale;
        let heels = (frame.paw(0) + frame.paw(1)) * 0.5;
        let target = (ground(self.last.unwrap()) - self.root) * s.recip();
        let forward = direction(self.angle);
        let dy = target.y - heels.z * 0.9075 / GROUND_Y;
        let error = V::xyz(
            target.x * forward.x + dy * forward.y - heels.x,
            dy * forward.x - target.x * forward.y - heels.y,
            0.,
        );
        let reach = V::xyz(heels.x - self.grip.x, heels.y, 0.);
        let requested = reach + error;
        let offset = requested * (12. / norm(requested).max(12.)) - reach;
        for i in 0..2 {
            frame.place_paw(i, frame.paw(i) + offset, 0., paws);
        }
    }

    pub(crate) fn brake(&mut self, dt: f32, p: Pointer, s: Screen, time: f32) {
        let velocity = self.velocity;
        let remaining = (norm(velocity) - BRAKING * dt).max(0.);
        let next = velocity.unit() * remaining;
        self.root += (velocity + next) * (0.5 * dt * self.length * s.scale);
        // Roll onto the visible side while the shoulders take the weight.
        let rest = -PI * 0.5 + 0.98f32.copysign(self.angle.cos());
        let delta = angle_difference(rest, self.angle);
        self.angle += delta * (dt / (0.70 - time).max(dt)).min(1.);
        self.hold(p, s);
        self.velocity = next;
    }

    /// Keep a local activity planted. Rebase the pursuit reference so
    /// resuming it won't replay the path covered while resting.
    pub(crate) fn hold(&mut self, p: Pointer, s: Screen) {
        self.returning = false;
        if self.screen_changed(s) {
            self.set_screen(p, s);
        }
        self.last = Some(p);
        self.aim = direction(self.angle);
        self.lead = self.root;
        self.reference = ground(p);
        self.omega = 0.;
        self.velocity = V::default();
        self.lunge = 0.;
        self.x = self.root.x;
        self.y = -self.root.y * GROUND_Y;
        self.gait.reset();
    }

    fn track(&mut self, cursor: V, s: Screen) {
        let reach = self.reach * s.scale;
        let offset = cursor - self.lead;
        let distance = norm(offset);
        if distance > reach {
            self.lead = cursor - offset * (reach / distance);
        }
        let delta = cursor - self.reference;
        // A single-pixel tremor wakes the cat but does not redirect its body.
        // Accumulating from the last accepted sample preserves a slow sweep.
        if delta.x.hypot(delta.y * GROUND_Y) >= 1.5 && distance > reach * 0.24 {
            self.reference = cursor;
            self.aim = offset * distance.recip();
        }
    }

    fn advance(&mut self, dt: f32, s: Screen) {
        let length = self.length * s.scale;
        let offset = (s.contain(self.lead, length) - self.root) * length.recip();
        let distance = norm(offset);
        let mut target = self.aim;
        if distance > 0.6 {
            // On a long chase face the path first and the cursor on arrival.
            target = target.mix(offset * distance.recip(), ease((distance - 0.6) * 0.8));
        }
        let mut yaw = angle_difference(target.y.atan2(target.x), self.angle);
        // Keep turning the same way through a near-exact about-face.
        if yaw.abs() > PI - 0.03 && self.omega.abs() > 0.3 {
            yaw = yaw.abs().copysign(self.omega);
        }
        let desired = (yaw * 15.).clamp(-MAX_TURN, MAX_TURN);
        let step = TURN_ACCELERATION * dt;
        self.omega += (desired - self.omega).clamp(-step, step);
        if yaw.abs() < 0.003 && self.omega.abs() < 0.05 {
            self.omega = 0.;
        }
        self.angle = angle_difference(self.angle + self.omega * dt, 0.);

        let turn_limit = ease(1. - yaw.abs() / 1.5);
        // Reserve this tick's trapezoidal travel before budgeting the
        // remaining braking distance. Using sqrt(2*a*d) alone would make
        // a sprint overshoot the cursor and reverse for the last few pixels.
        let half = 0.5 * dt * BRAKING;
        let available = (distance - self.speed() * (0.5 * dt)).max(0.);
        let stop = (2. * BRAKING * available + half * half).sqrt() - half;
        let speed = TOP_SPEED.min(distance * 11.).min(stop.max(0.));
        // On leaving a refuge take a small step towards the pointer during
        // the pivot. Keep normal contact anchoring, acceleration and braking.
        self.returning &= yaw.abs() > 1. && distance > 0.1;
        let pace = if self.returning {
            (turn_limit * speed).max(0.32_f32.min(speed))
        } else {
            turn_limit * speed
        };
        let target_v = if distance > 0.003 {
            offset * (pace / distance)
        } else {
            V::default()
        };
        let braking = self.velocity.dot(target_v - self.velocity) < 0.
            && self.velocity.dot(self.velocity) > (dt * BRAKING).powi(2);
        let limit = dt * if braking { BRAKING } else { ACCELERATION };
        let dv = target_v - self.velocity;
        let old = self.velocity;
        let dv_len = norm(dv);
        self.velocity = if dv_len <= limit {
            target_v
        } else {
            old + dv * (limit / dv_len)
        };
        let travel = (old + self.velocity) * (0.5 * dt);
        self.root += travel * length;
        self.gait.step(
            Placement {
                root: self.root,
                angle: self.angle,
                scale: s.scale,
                length: self.length,
            },
            travel * self.length,
            self.omega * dt,
            dt,
        );
    }

    /// A local destination controls the same acceleration, turn and gait
    /// integrator as pursuit, without synthesizing cursor movement.
    pub(crate) fn route(&mut self, point: Pointer) {
        self.returning = false;
        let next = ground(point);
        if self.lead != next {
            self.lead = next;
            let delta = next - self.root;
            if norm(delta) > 0.5 {
                self.aim = delta.unit();
            }
        }
    }

    pub(crate) fn resume(&mut self, p: Pointer, s: Screen) {
        self.returning = true;
        // A move and return in the input queue still ends the refuge.
        self.track(ground(p), s);
    }

    pub(crate) fn follow(&mut self, dt: f32, p: Pointer, s: Screen, striking: bool) {
        if self.screen.is_none() {
            self.set_screen(p, s);
        }
        // A sample (including its monitor) becomes known only at its timestamp.
        // Rewriting the prior interval by interpolating to the new sample would
        // give a 30 Hz display an artificial head start on every footfall.
        let steps = ((dt * 120. - 0.0001).ceil() as usize).max(1);
        let h = dt / steps as f32;
        for _ in 1..steps {
            self.advance(h, self.screen.unwrap());
        }
        if self.screen_changed(s) {
            self.set_screen(p, s);
        }
        let last = self.last.replace(p).unwrap_or(p);
        self.quiet += dt;
        if p != last {
            if self.quiet >= 0.20 {
                self.reference = ground(last);
            }
            self.quiet = 0.;
            self.track(ground(p), s);
        }
        self.advance(h, s);
        // Keep the strike reach separate from locomotion and step distance.
        let lunge = if striking { 6. } else { 0. };
        self.lunge += (lunge - self.lunge) * (1. - (-26. * dt).exp());
        if self.lunge < 0.001 {
            self.lunge = 0.;
        }
        let pos = self.root + direction(self.angle) * (self.lunge * s.scale);
        self.x = pos.x;
        self.y = -pos.y * GROUND_Y;
    }
}
