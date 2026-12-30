//! Presentation-independent actions. Durations use seconds on the caller's monotonic clock.
pub mod rest;
pub(crate) mod routine;
pub mod space;
use crate::{animation::Act, input::Button};

#[derive(Default)]
pub struct Behavior {
    last_activity: Option<f64>,
    strike: Option<(Button, f64)>,
}
#[derive(Clone, Copy, Debug)]
pub struct Action {
    pub act: Act,
    pub time: f32,
    pub idle: f32,
}
impl Action {
    pub fn striking(self) -> bool {
        matches!(self.act, Act::LeftPaw | Act::RightPaw | Act::BothPaws)
    }
    pub fn sleeping(self) -> bool {
        self.idle >= 36.
    }
}
impl Behavior {
    pub fn episode_start(&self) -> f64 {
        self.last_activity.unwrap_or_default() + 6.
    }
    pub fn interrupt(&mut self) {
        self.strike = None;
    }
    pub fn update(&mut self, now: f64, moved: bool, button: Option<Button>) -> Action {
        if let Some(b) = button {
            if b == Button::Left || !matches!(self.strike,Some((Button::Left,t)) if now-t<0.425) {
                self.strike = Some((b, now));
            }
        }
        let last = self.last_activity.get_or_insert(now);
        if moved || button.is_some() {
            *last = now
        }
        let idle = (now - *last).max(0.) as f32;
        if let Some((b, t)) = self.strike {
            let time = (now - t).max(0.) as f32;
            let act = match b {
                Button::Left => Act::LeftPaw,
                Button::Right => Act::RightPaw,
                Button::Middle => Act::BothPaws,
            };
            if time < if b == Button::Middle { 0.5 } else { 0.425 } {
                return Action { act, time, idle };
            }
            self.strike = None;
        }
        let (act, time) = if now >= *last + 35. {
            (Act::Nap, 1.65)
        } else if now >= *last + 6. {
            (Act::Sit, (now - (*last + 6.)) as f32)
        } else {
            (Act::Idle, idle)
        };
        Action { act, time, idle }
    }
}
