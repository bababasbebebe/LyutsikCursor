//! One selection per uninterrupted quiet interval. Absolute time keeps
//! selection and landing independent of the desktop's presentation cadence.
use super::space::Space;
use crate::{
    animation::Act,
    behavior::Action,
    input::{Button, Input, Phase, Pointer, Wheel},
    maths::{ease, V},
    model::Frame,
    motion::{Motion, Screen},
    render::{project, GROUND_Y},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Episode {
    Hunt,
    Groom,
    Stretch,
    Look,
}
impl Episode {
    fn action(self) -> (Act, f32) {
        match self {
            Self::Hunt => (Act::Hunt, 2.8),
            Self::Groom => (Act::Groom, 3.8),
            Self::Stretch => (Act::Stretch, 3.),
            Self::Look => (Act::Look, 4.),
        }
    }
}

#[derive(Default)]
pub(crate) struct Rest {
    current: Option<Episode>,
    spent: bool,
    previous: Option<Episode>,
    pub forced: Option<Episode>,
    offset: V,
    start: f64,
    landing: bool,
    button: Option<Button>,
    wheel: Wheel,
}

pub(crate) const TAKEOFF: f32 = 0.6;
pub(crate) const LAND: f32 = 0.9;
pub(crate) fn travel(t: f32) -> f32 {
    ((t - TAKEOFF) / (LAND - TAKEOFF)).clamp(0., 1.) * (1. - ease((t - 1.64) / 0.66))
}
pub(crate) fn impact(angle: f32) -> V {
    V::xyz(38., if angle.cos() < 0. { 8. } else { -8. }, 5.)
}

impl Rest {
    pub fn hunting(&self) -> bool {
        self.current == Some(Episode::Hunt)
    }
    pub fn in_jump(&self, now: f64) -> bool {
        self.hunting() && now < self.start + 2.8
    }
    pub fn reset(&mut self) {
        self.current = None;
        self.spent = false;
    }
    pub fn relocate(&mut self) {
        // A quiet spot changes the location, not the user's idle interval.
        self.spent |= self.current.take().is_some();
    }
    pub fn display(&self, m: &mut Motion, time: f32) {
        let delta = self.offset * travel(time);
        m.x += delta.x;
        m.y += delta.y;
    }
    pub fn landing(&self) -> bool {
        self.landing
    }
    /// Two diagonal pairs step back. Each foot stays in world space while
    /// loaded, then clears the floor as the other pair takes the weight.
    pub fn step_back(&self, frame: &mut Frame, m: &Motion, s: Screen, t: f32, paws: f32) {
        if !(1.64..2.30).contains(&t) {
            return;
        }
        let (sn, cs) = m.angle.sin_cos();
        let (dx, dy) = (
            self.offset.x / s.scale,
            -self.offset.y / (s.scale * GROUND_Y),
        );
        let local = V::xyz(dx * cs + dy * sn, dy * cs - dx * sn, 0.);
        let q = (t - 1.64) / 0.66;
        for i in 0..4 {
            let swing = (2. * q - if i == 0 || i == 3 { 0. } else { 1. }).clamp(0., 1.);
            let heel = frame.paw(i)
                + local * (ease(q) - ease(swing))
                + V::xyz(0., 0., 32. * swing * (1. - swing));
            frame.place_paw(i, heel, 0., paws);
        }
    }

    /// The airborne body must touch down before responding. Keep a short
    /// down/up pair even when both packets arrived during the jump.
    pub fn interrupt(
        &mut self,
        now: f64,
        input: &mut Input,
        active: bool,
        m: &mut Motion,
    ) -> Option<f32> {
        if self.hunting() && (active || self.landing) {
            let time = (now - self.start) as f32;
            if time > TAKEOFF && time < LAND {
                self.landing = true;
                if input.button.is_some() {
                    self.button = input.button;
                }
                if input.wheel.first != 0 {
                    self.wheel = input.wheel;
                }
                if input.interrupted
                    || matches!(input.phase, Phase::Grab | Phase::Lick | Phase::Cancel)
                {
                    self.button = None;
                    self.wheel = Wheel::default();
                }
                return Some(time);
            }
            if self.landing {
                self.landing = false;
                input.button = input.button.or(self.button.take());
                if input.wheel.first == 0 {
                    input.wheel = self.wheel;
                }
                self.wheel = Wheel::default();
            }
            // Keep the last displayed position on an interrupted return.
            m.plant();
            self.reset();
        }
        if active {
            self.reset();
        }
        None
    }

    pub fn select(
        &mut self,
        a: &mut Action,
        start: f64,
        m: &Motion,
        s: Screen,
        p: Pointer,
        space: &Space,
    ) {
        if a.act != Act::Sit || self.spent {
            return;
        }
        let ep = *self.current.get_or_insert_with(|| {
            let paw = project(impact(m.angle), m.angle) * s.scale;
            let x = p.x as f32 - paw.x;
            let y = p.y as f32 + paw.y;
            self.offset = V::xyz(x - m.x, y - m.y, 0.);
            let len = m.length * s.scale;
            let along = self.offset.x * m.angle.cos() - self.offset.y / GROUND_Y * m.angle.sin();
            let hunt = space.can_hunt(x, y, s, len)
                && (0.08 * len..0.55 * len).contains(&along)
                && self.offset.x.hypot(self.offset.y / GROUND_Y) < 0.6 * len;
            let allowed = |e| match e {
                Episode::Look => m.angle.sin() <= 0.,
                Episode::Hunt => hunt,
                _ => true,
            };
            let options = [
                Episode::Groom,
                Episode::Hunt,
                Episode::Stretch,
                Episode::Look,
            ];
            let next = self
                .previous
                .and_then(|e| options.iter().position(|v| *v == e))
                .map_or(0, |i| i + 1);
            let e = self
                .forced
                .take()
                .filter(|e| allowed(*e))
                .unwrap_or_else(|| {
                    options
                        .into_iter()
                        .cycle()
                        .skip(next)
                        .find(|e| allowed(*e))
                        .unwrap()
                });
            self.start = start;
            self.previous = Some(e);
            e
        });
        let (act, duration) = ep.action();
        if a.time < duration {
            a.act = act;
        } else {
            a.time -= duration;
        }
    }
}
