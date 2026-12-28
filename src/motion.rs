//! Baseline follow. All positions are in physical pixels except for the local rig.
use crate::{animation::Act, behavior::Action, input::Pointer, model::Model, render::project};
use std::f32::consts::{FRAC_PI_4, PI, TAU};
#[derive(Clone, Copy)]
pub struct Screen {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub scale: f32,
}

pub struct Motion {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub length: f32,
    reach: f32,
    target: f32,
    phase: f32,
    fast: bool,
    following: bool,
    pub last: Option<Pointer>,
}

impl Motion {
    pub fn new(model: &Model) -> Self {
        let home = model.sample(Act::Idle, 0., false);
        let d = project(home.nose - home.tail_base, 0.);
        Self {
            x: 0.,
            y: 0.,
            angle: -FRAC_PI_4,
            target: -FRAC_PI_4,
            phase: 0.,
            fast: false,
            following: false,
            length: (d.x * d.x + d.y * d.y).sqrt(),
            reach: home.nose.x,
            last: None,
        }
    }

    pub fn follow(&mut self, dt: f32, p: Pointer, s: Screen, a: &mut Action) {
        let first = self.last.is_none();
        let k = s.scale;
        if first {
            if (s.right - p.x) as f32 > self.length * k && ((p.x - s.left) as f32) < self.length * k
            {
                self.target = -3. * FRAC_PI_4;
            }
            self.angle = self.target;
        }
        if let Some(prev) = self.last {
            if p != prev && !a.striking() {
                self.following = true;
                self.target = (-(p.y - prev.y) as f32 * 1.6).atan2((p.x - prev.x) as f32);
            }
        }
        self.last = Some(p);
        let delta = (self.target - self.angle + PI).rem_euclid(TAU) - PI;
        self.angle += (delta * (1. - (-dt * 16.).exp())).clamp(-8. * dt, 8. * dt);
        self.angle = (self.angle + PI).rem_euclid(TAU) - PI;
        let (sn, cs) = self.angle.sin_cos();
        let reach = (self.reach - if a.striking() { 6. } else { 0. }) * k;
        let margin = (0.5 * self.length * k).min((s.right - s.left) as f32 * 0.45);
        let top = s.top as f32 + (110. * k).min((s.bottom - s.top) as f32 * 0.7);
        let goal_x =
            (p.x as f32 - cs * reach).clamp(s.left as f32 + margin, s.right as f32 - margin);
        let goal_y =
            (p.y as f32 + sn * reach * 0.42).clamp(top, top.max(s.bottom as f32 - 24. * k));
        let dx = goal_x - self.x;
        let dy = goal_y - self.y;
        let dist = (dx * dx + dy * dy).sqrt() / k;
        if first || dist > 1800. {
            self.x = goal_x;
            self.y = goal_y;
            return;
        }
        let weight = 1. - (-dt * if a.striking() { 26. } else { 11. }).exp();
        self.x += dx * weight;
        self.y += dy * weight;
        let speed = dist * 11.;
        // A paw strike briefly shortens the reach. Undoing that offset is
        // part of the strike recovery and must never start a walking cycle.
        if a.striking() || speed <= 23. || a.idle >= 0.45 {
            self.following = false;
        }
        if self.following {
            self.fast = speed > if self.fast { 195. } else { 270. };
            let (act, hz, period) = if self.fast {
                (Act::Run, (speed / 170.).clamp(2.1, 3.35), 1. / 2.6)
            } else {
                (Act::Walk, (speed / 90.).clamp(1.05, 2.2), 0.625)
            };
            self.phase = (self.phase + dt * hz).fract();
            a.act = act;
            a.time = self.phase * period;
        }
    }
}
