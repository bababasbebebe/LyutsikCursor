//! Procedural joint targets from Home's pose.rs. X is forward, Y is the
//! animal's left, Z is up. Body heading and camera projection happen later.
use crate::behavior::rest::{impact, LAND, TAKEOFF};
use crate::{
    behavior::Action,
    maths::{ease, V},
    model::{Frame, Model},
    motion::{Gait, Motion},
};
use std::f32::consts::{PI, TAU};

const WALK_HZ: f32 = 1.6;
const RUN_HZ: f32 = 2.6;

pub(crate) fn stride(gait: &Gait) -> (Act, f32) {
    if gait.running {
        (Act::Run, gait.phase / RUN_HZ)
    } else {
        (Act::Walk, gait.phase / WALK_HZ)
    }
}

/// Motion supplies the distance clock and four constraints. Only apply them
/// after local pose blending, so even the first stance frame has no slip.
pub(crate) fn animate(
    frame: &mut Frame,
    model: &Model,
    motion: &Motion,
    action: Action,
    look: V,
    blend: f32,
) {
    let gait = &motion.gait;
    let mut next = model.articulate(
        action.act,
        action.time,
        motion.angle.cos() < 0.,
        gait.shoulders,
        gait.tail,
        match action.act {
            Act::Look | Act::Dance => V::xyz(motion.angle, 0., 0.),
            Act::Lick => motion.lick_view,
            _ => look,
        },
    );
    let t = action.time;
    let left = motion.angle.cos() < 0.;
    // Sample transitions from their endpoints, independent of frame rate.
    let stand = match action.act {
        Act::Look | Act::Groom => 1. - ease(t / 0.42),
        Act::Stretch => 1. - ease(t / 1.1),
        _ => 0.,
    };
    if stand > 0. {
        next.blend(&model.sample(Act::Idle, 6., left), stand);
    }
    let sit = match action.act {
        Act::Hunt => ease((t - 2.30) / 0.50),
        Act::Stretch => ease((t - 1.85) / 1.05),
        _ => 0.,
    };
    if sit > 0. {
        next.blend(&model.sample(Act::Sit, 0., left), sit);
    }
    if action.act == Act::Hunt {
        let i = usize::from(!left);
        let swing = ease((t - 1.) / 0.16) * (1. - ease((t - 1.16) / 0.18));
        let hit = ease((t - 1.16) / 0.18) * (1. - ease((t - 1.39) / 0.23));
        let heel = next.paw(i).mix(impact(motion.angle), hit) + V::xyz(2., 0., 26.) * swing;
        next.place_paw(i, heel, 0., model.shape.paws);
    }
    frame.blend(&next, blend);
    if action.act == Act::Grab {
        motion.contact(frame, model.shape.paws);
    }
    if gait.active
        && matches!(
            action.act,
            Act::Idle | Act::Walk | Act::Run | Act::Grab | Act::Lick
        )
    {
        for (i, foot) in gait.feet.iter().enumerate() {
            if action.act == Act::Grab && i < 2 {
                continue;
            }
            frame.place_paw(i, foot.heel, foot.yaw, model.shape.paws);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Hunt,
    Land,
    Groom,
    Look,
    Idle,
    Sit,
    Nap,
    Walk,
    Run,
    LeftPaw,
    RightPaw,
    BothPaws,
    Stretch,
    Grab,
    Lick,
    Dance,
    Recover,
    Fall,
    Watch,
    Rise,
    Pet,
    Dig { right: bool, up: bool },
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Pose {
    pub hip: V,
    pub chest: V,
    pub head: V,
    pub feet: [V; 4],
    pub hip_r: f32,
    pub chest_r: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub ear_back: f32,
    pub tail_base: V,
    pub tail_up: f32,
    pub tail_side: f32,
    pub tail_curl: f32,
    pub tail_side_curl: f32,
    pub tail_wave: f32,
    pub squash: f32,
    pub lift: f32,
    pub tumble: f32,
    pub tuck: f32,
}

impl Pose {
    pub(crate) fn rest() -> Self {
        Self {
            hip: V::xyz(-17.0, 0.0, 33.0),
            chest: V::xyz(11.0, 0.0, 34.0),
            head: V::xyz(23.0, 0.0, 58.0),
            feet: [
                V::xyz(13.0, 7.0, 5.0),
                V::xyz(13.0, -7.0, 5.0),
                V::xyz(-20.0, 7.5, 5.0),
                V::xyz(-20.0, -7.5, 5.0),
            ],
            hip_r: 14.5,
            chest_r: 13.5,
            pitch: 0.24,
            tail_base: V::xyz(-11.0, 0.0, 7.0),
            tail_up: 0.98,
            tail_curl: 0.135,
            tail_wave: 0.1,
            ..Self::default()
        }
    }

    fn breathe(&mut self, time: f32) {
        let b = (time * 2.4).sin();
        self.head.z += b * 0.7;
        self.chest.z += b * 0.4;
        self.tail_up += (time * 1.7).sin() * 0.14;
        self.tail_curl += (time * 1.7 - 0.9).sin() * 0.1;
        self.tail_side = (time * 1.1).sin() * 0.3;
    }

    fn walk(&mut self, phase: f32) {
        for (paw, (offset, height)) in
            self.feet
                .iter_mut()
                .zip([(0.0, 8.0), (0.5, 8.0), (0.58, 7.0), (0.08, 7.0)])
        {
            let p = (phase + offset).fract();
            if p < 0.55 {
                paw.x += 11.0 * (1.0 - 2.0 * p / 0.55);
            } else {
                let q = (p - 0.55) / 0.45;
                paw.x += 11.0 * (2.0 * ease(q) - 1.0);
                paw.z += height * (PI * q).sin();
            }
        }
        let w = phase * TAU;
        let bob = (w * 2.0).sin() * 1.6;
        self.hip.z += bob;
        self.chest.z -= bob * 0.6;
        self.head.z -= bob * 0.5;
        self.head.x += (w * 2.0 + 0.6).sin() * 0.9;
        self.hip.y = w.sin() * 1.2;
        self.chest.y = -w.sin();
        self.tail_up = 0.95 + (w * 2.0).sin() * 0.07;
        self.tail_side = w.sin() * 0.32;
        self.tail_curl = 0.15;
        self.tail_wave = 0.14;
        self.squash = (w * 2.0 + 0.5).sin() * 0.022;
        self.roll = w.sin() * 0.045;
    }

    fn run(&mut self, phase: f32) {
        let w = phase * TAU;
        let (s, c) = w.sin_cos();
        self.hip = V::xyz(-18.0 - s * 4.0, 0.0, 29.0 + c * 4.0);
        self.chest = V::xyz(12.0 + s * 4.0, 0.0, 30.0 - c * 3.0);
        self.head = V::xyz(27.0 + s * 3.0, 0.0, 50.0 - c * 2.5);
        self.lift = s.max(0.0) * 7.0;
        for (i, side) in [(0, 1.0), (1, -1.0)] {
            let (fs, fc) = (w - i as f32 * 0.5).sin_cos();
            let (hs, hc) = (w - i as f32 * 0.4).sin_cos();
            self.feet[i] = V::xyz(14.0 + fs * 20.0, side * 6.0, 5.0 + fc.max(0.0) * 9.0);
            self.feet[i + 2] = V::xyz(-17.0 - hs * 19.0, side * 6.5, 5.0 + (-hc).max(0.0) * 7.0);
        }
        self.squash = s * 0.05;
        self.tail_up = 0.6 + c * 0.2;
        self.tail_curl = 0.07 + s * 0.05;
        self.tail_wave = 0.16;
        self.ear_back = 0.35;
        self.hip_r = 13.5;
        self.chest_r = 12.5;
    }

    fn sit(&mut self, t: f32, side: f32) {
        let b = (t * 2.1).sin();
        self.hip = V::xyz(-8.0, 0.0, 17.0);
        self.chest = V::xyz(4.0, 0.0, 38.0 + b * 0.5);
        self.head = V::xyz(9.0, 0.0, 63.0 + b * 0.8);
        self.yaw = side * 0.5;
        self.hip_r = 18.5 + b * 0.2;
        self.chest_r = 14.5;
        self.feet = [
            V::xyz(12.0, 5.0, 5.0),
            V::xyz(12.0, -5.0, 5.0),
            V::xyz(5.0, 11.0, 5.0),
            V::xyz(5.0, -11.0, 5.0),
        ];
        self.tail_base = V::xyz(-13.0, 0.0, -10.0);
        self.tail_up = -0.1;
        self.tail_curl = 0.07 + (t * 1.3).sin().max(0.0) * 0.09;
        self.tail_side = (0.85 + (t * 0.9).sin() * 0.12) * side;
        self.tail_side_curl = (0.25 + (t * 0.9 - 0.8).sin() * 0.07) * side;
        self.tail_wave = 0.0;
        if t > 3.0 {
            self.ear_back = 0.3;
        }
    }

    fn nap(&mut self, side: f32) {
        // Bake.cs samples one resting pose and raises the face above the chest.
        let b = (1.65_f32 * 1.6).sin() * 0.5;
        self.hip = V::xyz(-12.0, 0.0, 15.0 + b);
        self.chest = V::xyz(6.0, 0.0, 14.0);
        self.head = V::xyz(23.0, 0.0, 22.0 + b);
        self.hip_r = 16.0 + b;
        self.chest_r = 14.0;
        self.feet = [
            V::xyz(14.0, 7.0, 5.0),
            V::xyz(14.0, -7.0, 5.0),
            V::xyz(-6.0, 11.0, 5.0),
            V::xyz(-6.0, -11.0, 5.0),
        ];
        self.yaw = 0.5 * side;
        self.pitch = 0.1;
        self.roll = 0.13;
        self.tail_base = V::xyz(-13.0, 0.0, -9.0);
        self.tail_up = 0.0;
        self.tail_curl = 0.0;
        self.tail_side = side;
        self.tail_side_curl = 0.42 * side;
        self.tail_wave = 0.0;
    }

    fn pounce(&mut self, t: f32) {
        let crouch = ease(t / 0.38) * (1. - ease((t - 0.44) / 0.16));
        let push = ease((t - 0.44) / 0.16) * (1. - ease((t - TAKEOFF) / 0.16));
        let u = ((t - TAKEOFF) / (LAND - TAKEOFF)).clamp(0., 1.);
        let flight = 4. * u * (1. - u);
        let sink = ease((t - 0.83) / 0.12) * (1. - ease((t - 0.95) / 0.23));
        self.lift = 27. * flight;
        self.hip.z += 4. * push - 6. * crouch - 5. * sink;
        self.chest.z += 7. * push - 12. * crouch - 10. * sink;
        self.head.z += 4. * push - 14. * crouch - 12. * sink;
        self.pitch -= 0.42 * (crouch + flight + sink);
        self.ear_back = crouch + flight;
        self.tail_up -= 0.62 * flight + 0.38 * crouch;
        for foot in &mut self.feet[..2] {
            foot.z += 9. * push;
            foot.x += 10. * flight;
        }
        for foot in &mut self.feet[2..] {
            foot.x -= 8. * flight;
            foot.z += 3. * flight;
        }
    }

    fn groom(&mut self, t: f32, side: f32) {
        self.sit(t, side);
        let raised = ease((t - 0.5) / 0.5) * (1. - ease((t - 3.25) / 0.45));
        let bow = ease((t - 1.) / 0.5) * (1. - ease((t - 3.) / 0.38));
        let foot = &mut self.feet[if side > 0. { 2 } else { 3 }];
        *foot = foot.mix(V::xyz(-21., 16. * side, 54.), raised);
        let lick = Self::lick(t);
        self.chest.y += side * 3. * bow;
        self.head = self.head.mix(V::xyz(7., 21. * side, 53. - 2. * lick), bow);
        self.yaw += side * 1.90 * bow;
        self.pitch -= bow * (0.60 + 0.10 * lick);
        self.roll = side * 0.18 * bow;
    }
    pub(crate) fn lick(t: f32) -> f32 {
        if (1.5..3.).contains(&t) {
            ((t - 1.5) * TAU).sin().powi(2)
        } else {
            0.
        }
    }

    fn stretch(&mut self, t: f32) {
        self.hip = V::xyz(-14.0, 0.0, 37.0);
        self.chest = V::xyz(15.0, 0.0, 19.0);
        self.head = V::xyz(24.0, 0.0, 34.0);
        self.pitch = 0.2;
        self.feet[0] = V::xyz(35.0, 6.0, 5.0);
        self.feet[1] = V::xyz(35.0, -6.0, 5.0);
        self.tail_up = 1.2 + (t * 6.0).sin() * 0.1;
        self.tail_curl = 0.1;
    }

    fn strike_goal(act: Act, t: f32) -> Self {
        let mut p = Self::rest();
        p.breathe(t);
        let both = act == Act::BothPaws;
        if t < 0.07 {
            p.squash = 0.07;
            if both {
                p.lift = 9.0;
                p.feet[0] = V::xyz(29.0, 6.0, 26.0);
                p.feet[1] = V::xyz(29.0, -6.0, 26.0);
                p.chest.z += 6.0;
                p.head.z += 5.0;
            } else {
                p.chest.z += 4.0;
                p.head += V::xyz(-2.0, 0.0, 4.0);
                if act == Act::LeftPaw {
                    p.feet[0] = V::xyz(25.0, 7.0, 32.0);
                } else {
                    p.feet[1] = V::xyz(25.0, -7.0, 32.0);
                }
            }
        } else if t < 0.3 {
            p.chest = V::xyz(16.0, 0.0, 26.0);
            p.head = V::xyz(28.0, 0.0, 45.0);
            p.pitch = 0.05;
            if act != Act::RightPaw {
                p.feet[0] = V::xyz(32.0, 4.0, 5.0);
            }
            if act != Act::LeftPaw {
                p.feet[1] = V::xyz(32.0, -4.0, 5.0);
            }
            p.tail_up = 1.5;
            p.squash = if both { -0.12 } else { -0.07 };
        }
        p
    }

    fn strike(&mut self, act: Act, t: f32) {
        // Replay at most 60 deterministic 120 Hz ticks. Each tick uses two
        // spring steps, independent of how often the renderer requests a pose.
        let mut velocity = Self::default();
        if act == Act::BothPaws {
            velocity.squash = 2.4;
        }
        let mut elapsed = 0.0;
        let ticks = t.min(0.5) * 120.0;
        for i in 0..ticks.ceil() as usize {
            let dt = (ticks - i as f32).min(1.0) / 120.0;
            elapsed += dt;
            let goal = Self::strike_goal(act, elapsed);
            let h = dt * 0.5;
            // Only the moving joints participate. The same typed arithmetic
            // applies to both vectors and angles without reinterpreting memory.
            macro_rules! spring {
                ($field:ident $([$index:expr])?, $speed:expr, $damping:expr) => {{
                    let x = &mut self.$field $([$index])?;
                    let v = &mut velocity.$field $([$index])?;
                    let target = goal.$field $([$index])?;
                    let w = 46.0 * $speed;
                    let drag = (1.0 + 2.0 * $damping * w * h).recip();
                    for _ in 0..2 {
                        *v = (*v + (target - *x) * (w * w * h)) * drag;
                        *x += *v * h;
                    }
                }};
            }
            spring!(chest, 1.0, 0.68);
            spring!(head, 0.82, 0.55);
            spring!(feet[0], 1.5, 1.0);
            spring!(feet[1], 1.5, 1.0);
            spring!(pitch, 0.8, 0.5);
            spring!(tail_up, 0.55, 0.75);
            spring!(tail_curl, 0.42, 0.7);
            spring!(tail_side, 0.5, 0.5);
            spring!(lift, 1.0, 0.8);
            spring!(squash, 0.9, 0.34);
            self.squash = self.squash.clamp(-0.22, 0.2);
        }
        let lift = ease(t / 0.055) * (1.0 - ease((t - 0.07) / 0.046));
        let hit = ease((t - 0.08) / 0.048) * (1.0 - ease((t - 0.17) / 0.13));
        let mut swing = V::xyz(11.0 * lift + 3.0 * hit, 8.0 * lift, 10.0 * lift);
        if act != Act::RightPaw {
            self.feet[0] += swing;
        }
        if act != Act::LeftPaw {
            swing.y = -swing.y;
            self.feet[1] += swing;
        }
        self.chest.z += 2.0 * lift - 3.0 * hit;
        self.head.x -= 5.0 * hit;
        self.pitch += 0.08 * lift - 0.16 * hit;
        self.squash -= 0.055 * hit;
    }

    pub(crate) fn sample(act: Act, t: f32, left: bool) -> Self {
        let side = if left { 1.0 } else { -1.0 };
        let mut p = Self::rest();
        match act {
            Act::Idle => {
                p.breathe(t);
                p.yaw = side * 0.25;
            }
            Act::Dance => unreachable!("dance uses a heading-aware rig"),
            Act::Recover => {
                let dip = 1. - ease((t - 0.16) / 0.14);
                p.chest.z -= 10. * dip;
                p.hip.z -= 6. * dip;
                p.head.z -= 16. * dip;
                p.pitch -= 0.5 * dip;
                p.tail_up -= 0.4 * dip;
                p.yaw = side * 0.25;
            }
            Act::Lick => {
                let wave = (t * 12.).sin();
                p.chest.z = 23.;
                p.head = V::xyz(28., 0., 35. + wave);
                p.pitch = -0.46 + 0.04 * wave;
                p.ear_back = 0.25;
                p.tail_side = 0.22 * wave;
            }
            Act::Sit => p.sit(t, side),
            Act::Look => p.sit(t, side),
            Act::Groom => p.groom(t, side),
            Act::Hunt | Act::Land => p.pounce(t),
            Act::Nap => p.nap(side),
            Act::Walk => p.walk((t * WALK_HZ).fract()),
            Act::Run => p.run((t * RUN_HZ).fract()),
            Act::LeftPaw | Act::RightPaw | Act::BothPaws => p.strike(act, t),
            Act::Stretch => p.stretch(t),
            Act::Pet => {
                p.stretch(t);
                let wave = (t * 5.).sin();
                p.pitch = 0.45 + 0.12 * wave;
                p.head.z += 3. + 1.8 * wave;
                p.yaw = 0.23 * side;
                p.ear_back = 0.35;
                p.tail_side = 0.35 * (t * 4.).sin();
                for foot in &mut p.feet[..2] {
                    foot.x += 2. * wave;
                }
            }
            Act::Fall | Act::Watch | Act::Rise => {
                let q = match act {
                    Act::Fall => ease((t - 0.13) / 0.67),
                    Act::Rise => 1. - ease(t / 0.75),
                    _ => 1.,
                };
                let wobble = if act == Act::Fall {
                    let a = (t - 0.68).max(0.);
                    (a * 21.).sin() * 0.32 * (-6. * a).exp()
                } else {
                    0.
                };
                p.tumble = side * (q * 3.04 + wobble);
                p.tuck = q;
                let dip = (PI * q).sin();
                p.chest.z -= dip * 7.;
                p.head = p.head.mix(V::xyz(30., 0., 34.), q);
                p.pitch -= 1.18 * q;
                p.yaw = -side * 0.45 * q;
                p.ear_back = q;
                for (j, foot) in p.feet.iter_mut().enumerate() {
                    foot.x += if j < 2 { 5. * q } else { 9. * q };
                    foot.y *= 1. + 0.3 * q;
                    foot.z += q * (if j % 2 == 0 { 3. } else { 7. }) + dip * 7.;
                }
                p.tail_base.z -= 7. * q;
                p.tail_side = side * q * 0.6;
                p.tail_up *= 1. - q;
                p.tail_curl *= 1. - q;
                p.tail_wave *= 1. - q;
            }
            Act::Dig { right, up } => {
                let q = t.clamp(0., 1.);
                let reach = (PI * q).sin();
                let sweep = (TAU * q).sin() * if up { 1. } else { -1. };
                let side = if right { -1. } else { 1. };
                p.hip.z = 31.;
                p.chest = V::xyz(14., -side * 1.6 * reach, 25. + 2. * reach);
                p.head = V::xyz(21., -side * 2. * reach, 43. + 2. * reach);
                p.pitch = -0.13;
                p.ear_back = 0.28;
                p.tail_up = 1.15;
                p.tail_side = 0.23 * side * reach;
                for foot in &mut p.feet[..2] {
                    foot.x = 23.;
                }
                let foot = &mut p.feet[usize::from(right)];
                foot.x += 6. * reach + 10. * sweep;
                foot.y += side * 2. * reach;
                foot.z += reach * (10. + 5. * (PI * q).cos());
            }
            Act::Grab => {
                // Home drag: keep the walking hind pair, bow from the hips.
                let wave = (TAU * t).sin();
                p.hip = V::xyz(-13., wave, 35.);
                p.chest = V::xyz(15., 0., 24.);
                p.head = V::xyz(20., 0., 41.);
                p.pitch = 0.05;
                p.feet[0] = V::xyz(35., 5., 7.);
                p.feet[1] = V::xyz(35., -5., 7.);
                p.tail_side = 0.22 * wave;
                p.ear_back = 0.3;
            }
        }
        // The extra reach disappears when the pelvis is lowered to sit.
        let stand = ease((p.hip.z - 17.0) / 10.0);
        let reach = 13.0 * stand;
        p.hip.x -= reach;
        p.chest.x += reach;
        p.head += V::xyz(reach + 7.0 * stand, 0.0, -4.0 * stand);
        for foot in &mut p.feet[..2] {
            foot.x += reach;
        }
        for foot in &mut p.feet[2..] {
            foot.x -= reach;
        }
        p
    }
}
