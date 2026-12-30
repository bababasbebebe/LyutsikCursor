use crate::{
    animation::Act,
    context::{Activity, Rect},
    input::Pointer,
    model::Model,
    motion::{Motion, Screen},
    render::GROUND_Y,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Away,
    Corner,
    Arrived,
    Return,
}

#[derive(Clone, Copy)]
struct Destination {
    point: Pointer,
    corner: bool,
    arrived: bool,
}

/// Screen-space envelope for any resting heading, including the outline,
/// tail, ears and ground shadow. Measured from the active model, once.
struct Envelope {
    side: f32,
    above: f32,
    below: f32,
}
impl Envelope {
    fn new(model: &Model, length: f32) -> Self {
        let mut e = Self {
            side: 0.5 * length,
            above: 0.93 * length,
            below: 0.24 * length,
        };
        for act in [Act::Idle, Act::Sit, Act::Nap] {
            for i in 0..=12 {
                for b in model.sample(act, i as f32 * 0.5, false).bones {
                    for p in [b.a, b.b] {
                        let r = p.x.hypot(p.y);
                        let pad = p.w + 6.;
                        e.side = e.side.max(r + pad);
                        e.above = e.above.max(r * GROUND_Y + p.z * 0.9075 + pad);
                        e.below = e.below.max(r * GROUND_Y - p.z * 0.9075 + pad);
                    }
                }
            }
        }
        // The dance cancels the heading in the rig. Reserve its projected
        // outline too, so a standing turn doesn't cover the cleared line.
        for i in 0..162 {
            for b in model.sample(Act::Dance, i as f32 / 30., false).bones {
                for p in [b.a, b.b] {
                    let v = crate::render::project(p, 0.);
                    let pad = p.w + 6.;
                    e.side = e.side.max(v.x.abs() + pad);
                    e.above = e.above.max(v.y + pad);
                    e.below = e.below.max(-v.y + pad);
                }
            }
        }
        e
    }
    fn bounds(&self, p: Pointer, k: f32) -> Rect {
        let side = (self.side * k).ceil() as i32 + 2;
        Rect::new(
            p.x - side,
            p.y - (self.above * k).ceil() as i32 - 2,
            p.x + side,
            p.y + (self.below * k).ceil() as i32 + 2,
        )
    }
}

pub struct Space {
    shape: Envelope,
    work: Option<Rect>,
    destination: Option<Destination>,
    activity: Option<(f64, Activity)>,
    blocked: Option<f64>,
    line: Option<(f64, Rect)>,
    since: f64,
    pub change: Option<Change>,
    pub sampling: bool,
    pub pixels: bool,
}
impl Space {
    pub fn new(model: &Model, length: f32) -> Self {
        Self {
            shape: Envelope::new(model, length),
            work: None,
            destination: None,
            activity: None,
            blocked: None,
            line: None,
            since: 0.,
            change: None,
            sampling: false,
            pixels: false,
        }
    }
    pub fn target(&self) -> Option<Pointer> {
        self.destination.map(|d| d.point)
    }
    pub fn travelling(&self) -> bool {
        self.destination.is_some_and(|d| !d.arrived)
    }
    pub fn parked(&self) -> bool {
        self.destination.is_some_and(|d| d.corner)
    }
    pub fn available(&self) -> bool {
        !self.travelling() && self.blocked.is_none()
    }
    pub(crate) fn can_hunt(&self, x: f32, y: f32, s: Screen, length: f32) -> bool {
        let work = self.work.unwrap_or_else(|| bounds(s));
        self.destination.is_none()
            && self.line.is_none()
            && self.available()
            && x > work.left as f32 + length
            && x < work.right as f32 - length
            && y > work.top as f32 + length * 1.25
            && y < work.bottom as f32 - length * 0.5
    }
    pub fn observe(&mut self, now: f64, map: Option<Activity>) {
        self.activity = map.map(|m| (now, m));
        if map.is_none() {
            self.blocked = None;
        }
    }
    pub fn area(&self, m: &Motion, s: Screen) -> Rect {
        Rect::near(
            position(m),
            m.length * s.scale,
            self.work.unwrap_or_else(|| bounds(s)),
        )
    }
    pub fn layout(&mut self, work: Rect) {
        if self.work.replace(work) != Some(work) {
            self.destination = None;
            self.clear();
        }
    }
    fn clear(&mut self) {
        self.activity = None;
        self.blocked = None;
        self.line = None;
        self.sampling = false;
    }
    pub(crate) fn prepare(
        &mut self,
        now: f64,
        moved: bool,
        caret: Option<Rect>,
        field_changed: bool,
        m: &Motion,
        s: Screen,
    ) {
        self.change = None;
        self.pixels = false;
        if moved || m.screen_changed(s) {
            if self.destination.take().is_some() && moved {
                self.change = Some(Change::Return);
            }
            self.clear();
            self.since = now;
        }
        if self.activity.is_some_and(|(t, _)| now > t + 0.38) {
            self.observe(now, None);
        }
        if field_changed || self.line.is_some_and(|(t, _)| now > t + 1.) {
            self.line = None;
        }
        if let Some(c) = caret {
            let r = (m.length * s.scale).ceil() as i32;
            self.line = Some((
                now,
                Rect::new(c.left - r, c.top - 4, c.right + r, c.bottom + 4),
            ));
        }
    }
    pub(crate) fn choose(&mut self, now: f64, m: &Motion, s: Screen, free: bool) {
        self.sampling = false;
        if !free || self.parked() || self.travelling() || m.moving() || m.last.is_none() {
            self.activity = None;
            self.blocked = None;
            return;
        }
        self.sampling = now - self.since >= 0.15;
        let here = position(m);
        let body = self.shape.bounds(here, s.scale);
        let line = self.line.map(|(_, l)| l);
        let writing = line.is_some_and(|l| l.intersects(body));
        let map = self
            .activity
            .as_ref()
            .map(|(_, a)| a)
            .filter(|a| a.area == self.area(m, s));
        let active = map.is_some_and(|a| a.changes(body) >= 6);
        if !active && !writing {
            self.blocked = None;
            return;
        }
        let work = self.work.unwrap_or_else(|| bounds(s));
        let length = m.length * s.scale;
        // Search a disk in steps of L/8. Compare actual rounded distances.
        let mut best = None;
        let mut distance = f32::INFINITY;
        for j in -16i32..=16 {
            for i in -16i32..=16 {
                if i * i + j * j > 256 {
                    continue;
                }
                let dx = (i as f32 * length / 8.).round();
                let dy = (j as f32 * length / 8.).round();
                let d = dx * dx + dy * dy;
                if d >= distance || d > 4. * length * length {
                    continue;
                }
                let point = Pointer {
                    x: here.x + dx as i32,
                    y: here.y + dy as i32,
                };
                let b = self.shape.bounds(point, s.scale);
                // A partially visible cell may become fully visible on the
                // next grid after arrival. Leave one cell of clearance.
                let gap = (length * 6.5 / 48.).ceil() as i32;
                let around = Rect::new(b.left - gap, b.top - gap, b.right + gap, b.bottom + gap);
                if !work.contains(b)
                    || line.is_some_and(|l| l.intersects(b))
                    || map.is_some_and(|a| !a.area.contains(b) || a.changes(around) > 0)
                {
                    continue;
                }
                best = Some(point);
                distance = d;
            }
        }
        let (point, corner) = if let Some(p) = best {
            (p, false)
        } else if active && now > *self.blocked.get_or_insert(now) + 1. {
            let gap = (length * 0.09).ceil() as i32;
            let point = Pointer {
                x: work.right - gap - (body.right - here.x),
                y: work.bottom - gap - (body.bottom - here.y),
            };
            if !work.contains(self.shape.bounds(point, s.scale)) {
                return;
            }
            (point, true)
        } else {
            return;
        };
        self.change = Some(if corner { Change::Corner } else { Change::Away });
        self.pixels = active;
        self.destination = Some(Destination {
            point,
            corner,
            arrived: false,
        });
        self.clear();
    }
    pub(crate) fn settle(&mut self, now: f64, m: &Motion, s: Screen) {
        if let Some(d) = &mut self.destination {
            if !d.arrived
                && !m.moving()
                && !m.gait.active
                && (m.x - d.point.x as f32).hypot(m.y - d.point.y as f32)
                    < 1. + 0.006 * m.length * s.scale
            {
                d.arrived = true;
                self.since = now;
                self.change = Some(Change::Arrived);
            }
        }
    }
}
fn position(m: &Motion) -> Pointer {
    Pointer {
        x: m.x.round() as i32,
        y: m.y.round() as i32,
    }
}
fn bounds(s: Screen) -> Rect {
    Rect::new(s.left, s.top, s.right, s.bottom)
}
