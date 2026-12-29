//! The desktop and the replay harness share this clock-driven simulation.
use crate::{
    animation::{animate, stride, Act},
    behavior::{
        space::{Change, Space},
        Action, Behavior,
    },
    context::Series,
    input::{Button, Input, Phase, Pointer},
    maths::ease,
    model::{Frame, Model},
    motion::{Motion, Screen},
    reactions::Reactions,
};

pub struct Runtime {
    model: Model,
    behavior: Behavior,
    reactions: Reactions,
    series: Series,
    pub space: Space,
    last: Option<f64>,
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
            space: Space::new(&model, motion.length),
            series: Series::default(),
            model,
            behavior: Behavior::default(),
            reactions: Reactions::default(),
            motion,
            last: None,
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

    pub fn tick(&mut self, now: f64, p: Pointer, screen: Screen, input: Input) -> Tick {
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
        let travel = moved || input.travelled;
        self.series
            .tick(now, travel || input.field_changed, input.typing);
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
            travel
                || input.caret.is_some()
                || self.space.travelling()
                || input.typing
                || phase != Phase::Free
                || input.interrupted
                || input.wheel.first != 0,
            button,
        );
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
                period: 0.25,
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
        self.space.choose(now, &self.motion, screen, free);
        if matches!(self.space.change, Some(Change::Away | Change::Corner)) {
            a = self.behavior.update(now, true, None);
        }
        if let Some((act, t)) = local {
            if act == Act::Fall {
                self.motion.brake(dt, p, screen, t);
            } else {
                self.motion.hold(p, screen);
            }
            (a.act, a.time, a.idle) = (act, t, 0.);
        } else if phase == Phase::Grab {
            self.motion.tow(dt, p, screen);
            (a.act, a.time) = (Act::Grab, self.motion.gait.phase);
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
        let dance_ready = self.series.ready(
            free && self.space.available() && !self.motion.moving() && !self.motion.gait.active,
        );
        if self.motion.moving() && !a.striking() && phase != Phase::Grab && local.is_none() {
            (a.act, a.time) = stride(&self.motion.gait);
        }
        let active = a.striking()
            || self.motion.gait.active
            || a.idle < 0.9
            || (5.99..6.9).contains(&a.idle)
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
            if self.asleep {
                1.
            } else {
                1. - (-rate * dt).exp()
            },
        );
        self.pose.gaze = if a.act == Act::Watch {
            self.reactions.eyes
        } else {
            Default::default()
        };
        let blink = (now % 3.4) as f32 - 2.7;
        self.eye = (1. - ease(blink / 0.07) * ease((0.18 - blink) / 0.09))
            * (1. - ease((a.idle - 35.) / 0.27));
        if a.act == Act::Pet {
            self.eye *= 1. - ease(a.time / 0.11) * ease((2. - a.time) / 0.12);
        }
        let period = if self.asleep {
            0.25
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
            (6., Act::Sit),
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
