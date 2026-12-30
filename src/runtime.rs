//! The desktop and the replay harness share this clock-driven simulation.
use crate::{
    animation::{animate, stride, Act},
    behavior::{
        rest::{Episode, Rest},
        routine::Routine,
        space::{Change, Space},
        Action, Behavior,
    },
    context::Series,
    input::{Button, Input, Phase, Pointer},
    maths::{ease, V},
    model::{Frame, Model},
    motion::{Motion, Screen},
    reactions::Reactions,
};

// A programmatic pointer move need not generate WM_INPUT. Reserve part of
// the two-frame budget for the first active frame, without repainting a nap.
const SLEEP_POLL: f64 = 1. / 40.;

pub struct Runtime {
    pub trail: crate::effects::Trail,
    model: Model,
    behavior: Behavior,
    rest: Rest,
    reactions: Reactions,
    series: Series,
    routine: Routine,
    pub space: Space,
    last: Option<f64>,
    licking: Option<f64>,
    asleep: bool,
    pub pose: Frame,
    pub motion: Motion,
    pub eye: f32,
}
pub struct Tick {
    pub dance_ready: bool,
    pub action: Action,
    pub phase: Phase,
    pub front_pair: Option<Pointer>,
    pub rear_steps: bool,
    pub trail: bool,
    pub period: f64,
    pub redraw: bool,
}

impl Runtime {
    pub fn new(model: Model) -> Self {
        let motion = Motion::new(&model);
        Self {
            trail: Default::default(),
            space: Space::new(&model, motion.length),
            series: Series::default(),
            routine: Routine::default(),
            model,
            behavior: Behavior::default(),
            rest: Rest::default(),
            reactions: Reactions::default(),
            motion,
            last: None,
            licking: None,
            pose: Frame::default(),
            eye: 1.,
            asleep: false,
        }
    }
    pub fn step(&mut self, now: f64, p: Pointer, screen: Screen, button: Option<Button>) -> Tick {
        self.tick(
            now,
            p,
            screen,
            Input {
                button,
                ..Input::default()
            },
        )
    }

    /// One-shot override for replay. Eligibility still applies.
    pub fn force_episode(&mut self, episode: Episode) {
        self.rest.forced = Some(episode);
    }

    pub fn tick(&mut self, now: f64, p: Pointer, screen: Screen, mut input: Input) -> Tick {
        let travel = self.motion.last.is_some_and(|last| last != p) || input.travelled;
        if input.field_changed || input.phase == Phase::Cancel || self.motion.screen_changed(screen)
        {
            self.trail = Default::default();
        }
        if input.phase != Phase::Lick {
            self.licking = None;
        }
        let activity = travel
            || input.caret.is_some()
            || input.typing
            || input.held
            || input.phase != Phase::Free
            || input.interrupted
            || input.wheel.first != 0
            || input.button.is_some();
        let landing = self.rest.landing();
        self.series
            .tick(now, travel || input.field_changed, input.typing);
        if let Some(time) = self
            .rest
            .interrupt(now, &mut input, activity, &mut self.motion)
        {
            self.last = Some(now);
            self.behavior.update(now, activity, None);
            let action = Action {
                act: Act::Land,
                time,
                idle: 0.,
            };
            self.motion.hold(self.motion.last.unwrap(), screen);
            self.rest.display(&mut self.motion, time);
            animate(
                &mut self.pose,
                &self.model,
                &self.motion,
                action,
                Default::default(),
                1.,
            );
            return Tick {
                dance_ready: false,
                action,
                phase: input.phase,
                front_pair: None,
                rear_steps: false,
                trail: false,
                period: 1. / 60.,
                redraw: true,
            };
        }
        if landing {
            // End the ballistic arc exactly on the ground, even at 30 Hz.
            animate(
                &mut self.pose,
                &self.model,
                &self.motion,
                Action {
                    act: Act::Land,
                    time: crate::behavior::rest::LAND,
                    idle: 0.,
                },
                Default::default(),
                1.,
            );
        }
        let phase = input.phase;
        let dragging = matches!(phase, Phase::Grab | Phase::Lick);
        if dragging || phase == Phase::Cancel || input.interrupted {
            self.behavior.interrupt();
        }
        let button = match phase {
            Phase::Free => input.button,
            Phase::Pressed => input.button.filter(|b| *b == Button::Left),
            _ => None,
        };
        let moved = self.motion.last.is_some_and(|last| last != p);

        self.space.prepare(
            now,
            travel,
            input.caret,
            input.field_changed,
            &self.motion,
            screen,
        );
        let mut a = self.behavior.update(
            now,
            activity || (self.space.parked() && self.space.travelling()),
            button,
        );
        if self.space.travelling() && a.act == Act::Nap {
            a = Action {
                act: Act::Idle,
                time: 0.,
                idle: 0.,
            };
        }
        let dt =
            (now - self.last.replace(now).unwrap_or(now - 1. / 60.)).clamp(0.0001, 0.05) as f32;
        if self.asleep && a.sleeping() && !self.motion.screen_changed(screen) {
            return Tick {
                dance_ready: false,
                action: a,
                phase,
                front_pair: None,
                rear_steps: false,
                trail: false,
                period: SLEEP_POLL,
                redraw: false,
            };
        }
        let waking = self.asleep;
        self.asleep = a.sleeping();
        let busy = a.striking() || phase != Phase::Free || input.interrupted;
        if busy {
            self.reactions.cancel();
        }
        let local = if busy {
            None
        } else {
            self.reactions.update(
                now,
                p,
                self.motion.length * screen.scale,
                &self.motion,
                input,
                dt,
            )
        };
        let free = !busy && local.is_none() && !self.asleep && !input.held;
        self.space
            .choose(now, &self.motion, screen, free && !self.rest.in_jump(now));
        if self.space.change == Some(Change::Corner) {
            self.rest.reset();
            a = self.behavior.update(now, true, None);
        } else if self.space.change == Some(Change::Away) {
            self.rest.relocate();
        }
        if let Some((act, t)) = local {
            if act == Act::Fall {
                self.motion.brake(dt, p, screen, t);
            } else {
                self.motion.hold(p, screen);
            }
            (a.act, a.time, a.idle) = (act, t, 0.);
        } else if dragging {
            self.motion.tow(dt, p, screen, phase == Phase::Lick);
            (a.act, a.time) = if phase == Phase::Lick {
                (Act::Lick, (now - *self.licking.get_or_insert(now)) as f32)
            } else {
                (Act::Grab, self.motion.gait.phase)
            };
        } else {
            if let Some(point) = self.space.target() {
                self.motion.route(point);
            } else if self.space.change == Some(Change::Return) {
                self.motion.resume(p, screen);
            }
            self.motion.follow(dt, p, screen, a.striking());
        }
        if free {
            self.space.settle(now, &self.motion, screen);
        }
        let settled =
            free && self.space.available() && !self.motion.moving() && !self.motion.gait.active;
        if busy || local.is_some() {
            self.series = Series::default();
        }
        let dance_ready = self.series.ready(settled);
        if self.motion.moving() && !a.striking() && !dragging && local.is_none() {
            (a.act, a.time) = stride(&self.motion.gait);
        }
        if settled {
            self.rest.select(
                &mut a,
                self.behavior.episode_start(),
                &self.motion,
                screen,
                p,
                &self.space,
            );
            if a.act == Act::Hunt {
                self.rest.display(&mut self.motion, a.time);
            }
        }
        let weight = self
            .routine
            .update(now, settled && self.series.running(), free, &mut a);
        let episode = matches!(a.act, Act::Hunt | Act::Groom | Act::Stretch | Act::Look);
        let active = episode
            || weight.is_some()
            || !self.trail.is_empty()
            || a.striking()
            || self.motion.gait.active
            || a.idle < 0.9
            || (5.90..6.9).contains(&a.idle)
            || a.idle >= 35.;
        let rate = if a.striking() {
            90.
        } else if matches!(a.act, Act::Pet | Act::Fall | Act::Rise) {
            19.
        } else if waking || a.idle >= 6. {
            8.
        } else if active {
            37.
        } else {
            18.
        };
        animate(
            &mut self.pose,
            &self.model,
            &self.motion,
            a,
            self.reactions.head,
            weight.unwrap_or_else(|| {
                if self.asleep || episode {
                    1.
                } else {
                    1. - (-rate * dt).exp()
                }
            }),
        );
        let contact = if a.act == Act::Lick {
            let m = &self.motion;
            let target = V::xyz(p.x as f32 - m.x, m.y - p.y as f32, 0.) * screen.scale.recip();
            self.pose.lick(m.angle, target, m.length).then_some(p)
        } else {
            None
        };
        self.trail
            .update(now, contact, self.motion.length * screen.scale);
        if a.act == Act::Hunt {
            self.rest.step_back(
                &mut self.pose,
                &self.motion,
                screen,
                a.time,
                self.model.shape.paws,
            );
        }
        self.pose.gaze = if a.act == Act::Watch {
            self.reactions.eyes
        } else {
            Default::default()
        };
        let blink = (now % 3.4) as f32 - 2.7;
        self.eye = (1. - ease(blink / 0.07) * ease((0.18 - blink) / 0.09))
            * (1. - ease((a.idle - 35.) / 0.27));
        if a.act == Act::Look {
            self.eye = 1. - ease((a.time - 1.96) / 0.08) * ease((2.15 - a.time) / 0.09);
        }
        if a.act == Act::Pet {
            self.eye *= 1. - ease(a.time / 0.11) * ease((2. - a.time) / 0.12);
        }
        let period = if self.asleep {
            SLEEP_POLL
        } else if active {
            1. / 60.
        } else {
            1. / 30.
        };
        Tick {
            dance_ready,
            action: a,
            phase,
            front_pair: (phase == Phase::Grab).then_some(p),
            rear_steps: dragging && moved && self.motion.gait.active,
            trail: phase == Phase::Lick,
            period,
            redraw: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Act;
    use crate::{input::Clicks, profile::Profile};
    const SCREEN: Screen = Screen {
        left: -1600,
        top: -900,
        right: 0,
        bottom: 0,
        scale: 0.85,
    };
    const P: Pointer = Pointer { x: -500, y: -500 };
    fn runtime() -> Runtime {
        Runtime::new(Model::new(Profile::builtin().shape))
    }

    #[test]
    fn buttons_order_and_timing() {
        for (button, act, duration) in [
            (Button::Left, Act::LeftPaw, 0.425),
            (Button::Right, Act::RightPaw, 0.425),
            (Button::Middle, Act::BothPaws, 0.5),
        ] {
            let mut r = runtime();
            assert_eq!(r.step(0., P, SCREEN, Some(button)).action.act, act);
            assert_eq!(r.step(duration - 0.0001, P, SCREEN, None).action.act, act);
            assert_eq!(r.step(duration, P, SCREEN, None).action.act, Act::Idle);
            for n in 1..30 {
                assert_eq!(
                    r.step(duration + n as f64 / 60., P, SCREEN, None)
                        .action
                        .act,
                    Act::Idle
                );
            }
        }
        let mut clicks = Clicks::default();
        for b in [Button::Right, Button::Left, Button::Middle] {
            clicks.down(b)
        }
        assert_eq!(clicks.take(), Some(Button::Left));
        assert_eq!(clicks.take(), None);
    }
    #[test]
    fn stationary_sleep_does_not_redraw_and_wakes() {
        let mut r = runtime();
        for (time, act) in [
            (0., Act::Idle),
            (6., Act::Groom),
            (10., Act::Sit),
            (35., Act::Nap),
            (36., Act::Nap),
        ] {
            assert_eq!(r.step(time, P, SCREEN, None).action.act, act);
        }
        assert_eq!(r.eye, 0.);
        for n in 1..=240 {
            assert!(!r.step(36. + n as f64 / 4., P, SCREEN, None).redraw)
        }
        let next = r.step(96.01, Pointer { x: P.x + 1, ..P }, SCREEN, None);
        assert!(next.redraw && next.action.idle == 0.);
        assert!(r.motion.x < 0. && r.motion.y < 0.);
    }
}
