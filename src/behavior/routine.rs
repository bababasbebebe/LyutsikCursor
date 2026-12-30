use super::Action;
use crate::{animation::Act, maths::ease};

const ENTER: f64 = 0.25;
const CYCLE: f64 = 5.4;
const OUT: f64 = 0.30;

#[derive(Default)]
enum Phase {
    #[default]
    Off,
    Entered(f64),
    Leaving(f64),
}

// Advance from the previous *displayed* weight to the requested point on
// the same easing curve without storing another whole skeleton.
fn ramp(q: f32, last: &mut f32) -> f32 {
    let value = ease(q);
    let mix = if value >= 1. {
        1.
    } else {
        (value - *last) / (1. - *last)
    };
    *last = value;
    mix
}
#[derive(Default)]
pub(crate) struct Routine {
    state: Phase,
    last: f32,
}
impl Routine {
    pub fn update(&mut self, now: f64, play: bool, free: bool, action: &mut Action) -> Option<f32> {
        if !free {
            self.state = Phase::Off;
            return None;
        }
        if play {
            let from = match self.state {
                Phase::Entered(start) => start,
                _ => {
                    self.state = Phase::Entered(now);
                    self.last = 0.;
                    now
                }
            };
            let t = now - from;
            action.act = Act::Dance;
            action.time = ((t - ENTER).max(0.).rem_euclid(CYCLE)) as f32;
            return Some(ramp((t / ENTER) as f32, &mut self.last));
        }
        let start = match self.state {
            Phase::Off => return None,
            Phase::Entered(_) => {
                self.last = 0.;
                self.state = Phase::Leaving(now);
                now
            }
            Phase::Leaving(start) => start,
        };
        let t = now - start;
        if t >= OUT {
            self.state = Phase::Off;
        }
        // The low support precedes the rise even for a face-down spin.
        action.act = Act::Recover;
        action.time = t.min(OUT) as f32;
        Some(ramp((t / 0.16) as f32, &mut self.last))
    }
}
