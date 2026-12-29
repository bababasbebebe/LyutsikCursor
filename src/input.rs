//! Only sanitized pointer observations cross into the simulation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
}

/// A short down/up pair between two presentations must survive until the next tick.
#[derive(Default)]
pub struct Clicks {
    pending: Option<Button>,
}
impl Clicks {
    pub fn down(&mut self, button: Button) {
        if self.pending != Some(Button::Left) {
            self.pending = Some(button)
        }
    }
    pub fn take(&mut self) -> Option<Button> {
        self.pending.take()
    }
}

/// States belong to the physical press, independent of presentation cadence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Free,
    Pressed,
    Grab,
    Lick,
    Cancel,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Unknown,
    Empty,
    Unchanged,
    Changed,
    Lost,
    Password,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Ticket {
    gesture: u64,
    source: u64,
}
impl Ticket {
    pub fn gesture(self) -> u64 {
        self.gesture
    }
}
#[derive(Default)]
pub struct Gesture {
    ticket: Ticket,
    phase: Phase,
    origin: Option<Pointer>,
    confirmed: bool,
}
impl Gesture {
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }
    pub fn active(&self) -> bool {
        self.origin.is_some()
    }

    pub fn press(&mut self, p: Pointer) -> bool {
        if self.phase != Phase::Free {
            return false;
        }
        self.ticket.gesture = self.ticket.gesture.wrapping_add(1);
        self.origin = Some(p);
        self.phase = Phase::Pressed;
        true
    }
    pub fn motion(&mut self, p: Pointer) {
        if self.phase == Phase::Pressed && self.origin != Some(p) {
            self.phase = Phase::Grab;
            self.resolve();
        }
    }
    fn resolve(&mut self) {
        if matches!(self.phase, Phase::Grab | Phase::Lick) {
            self.phase = if self.confirmed {
                Phase::Lick
            } else {
                Phase::Grab
            };
        }
    }
    pub fn invalidate(&mut self) {
        self.ticket.source = self.ticket.source.wrapping_add(1);
        self.confirmed = false;
        self.resolve();
    }
    pub fn observe(&mut self, ticket: Ticket, selection: Selection) {
        if self.ticket != ticket || !self.active() {
            return;
        }
        match selection {
            Selection::Unknown | Selection::Unchanged => return,
            Selection::Lost | Selection::Password => return self.invalidate(),
            Selection::Empty => self.confirmed = false,
            Selection::Changed => self.confirmed = true,
        }
        self.resolve();
    }
    pub fn end(&mut self, cancelled: bool) {
        self.origin = None;
        self.phase = if cancelled {
            Phase::Cancel
        } else {
            Phase::Free
        };
        self.invalidate();
    }
}

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub caret: Option<crate::context::Rect>,
    pub field_changed: bool,
    /// Also records a move and return between displayed frames.
    pub travelled: bool,
    pub wheel: Wheel,
    pub fur: bool,
    pub held: bool,
    pub button: Option<Button>,
    pub phase: Phase,
    pub typing: bool,
    /// Also set when press, movement and release all precede one tick.
    pub interrupted: bool,
}

/// Keep the leading direction as well as the most recent signed burst.
/// Opposite high-resolution packets between frames must not cancel out.
#[derive(Default, Clone, Copy)]
pub struct Wheel {
    pub first: i16,
    pub burst: i32,
}
impl Wheel {
    pub fn push(&mut self, delta: i16) {
        if delta == 0 {
            return;
        }
        if self.first == 0 {
            self.first = delta;
        }
        if self.burst.signum() != i32::from(delta.signum()) {
            self.burst = 0;
        }
        self.burst = self.burst.saturating_add(i32::from(delta));
    }
}
