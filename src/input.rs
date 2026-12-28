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
