//! Home's procedural cat rig in Lite model coordinates, before heading and
//! camera projection. The four head vectors and bone order follow Bake.cs.
use crate::animation::{Act, Pose};
use crate::maths::{ease, V};
use crate::profile::Shape;

pub const COUNT: usize = 75;
const TAIL_SEGMENTS: usize = 18;
const LEG_BONES: usize = 6;
const LEGS: usize = COUNT - TAIL_SEGMENTS - 4 * LEG_BONES;
const UP: V = V::xyz(0.0, 0.0, 1.0);

#[repr(i32)]
#[derive(Clone, Copy)]
enum Part {
    Body = 0,
    Neck = 1,
    Head = 2,
    Foreleg = 3,
    Forelow = 4,
    Hindleg = 5,
    Hindlow = 6,
    Paw = 7,
    Ear = 8,
    Tail = 9,
    Muzzle = 12,
    Tongue = 13,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bone {
    pub a: V,
    pub b: V,
    pub up: V,
    pub id: i32,
    pub side: f32,
    pub t0: f32,
    pub t1: f32,
    /// Anatomical limb, in order FL, FR, HL, HR. -1 for all other parts.
    pub paw: i32,
}

impl Bone {
    fn new(part: Part, a: (V, f32), b: (V, f32), up: V, softness: f32) -> Self {
        Self {
            a: a.0.with_w(a.1),
            b: b.0.with_w(b.1),
            up: up.with_w(softness),
            id: part as i32,
            side: 0.0,
            t0: 0.0,
            t1: 1.0,
            paw: -1,
        }
    }

    fn interval(self, t0: f32, t1: f32) -> Self {
        Self { t0, t1, ..self }
    }

    fn side(self, side: f32) -> Self {
        Self { side, ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub tongue: Option<Bone>,
    pub gaze: V,
    pub bones: [Bone; COUNT],
    pub head: V,
    pub f: V,
    pub l: V,
    pub u: V,
    pub nose: V,
    pub tail_base: V,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            bones: [Bone::default(); COUNT],
            tongue: None,
            gaze: V::default(),
            head: V::default(),
            f: V::default(),
            l: V::default(),
            u: V::default(),
            nose: V::default(),
            tail_base: V::default(),
        }
    }
}

impl Frame {
    pub(crate) fn mouth(&self) -> V {
        self.head.with_w(0.) + (self.f * 15. - self.u * 11.) * (self.head.w / 19.)
    }

    /// Constrain the tip in the image plane. Retain the depth of a forward
    /// stroke only to the extent allowed by the remaining tongue length.
    pub(crate) fn lick(&mut self, angle: f32, target: V, length: f32) -> bool {
        use crate::render::{project, GROUND_Y};
        let mouth = self.mouth();
        let stroke = V::xyz(0.045, 0., -0.105) * length;
        let miss = target - project(mouth, angle);
        // The camera uses rounded coefficients. Invert the projected
        // vertical axis with its actual squared length.
        let norm2 = GROUND_Y * GROUND_Y + 0.9075 * 0.9075;
        let dy = miss.y / norm2;
        let (sn, cs) = angle.sin_cos();
        let plane = V::xyz(
            cs * miss.x + sn * dy * GROUND_Y,
            -sn * miss.x + cs * dy * GROUND_Y,
            0.9075 * dy,
        );
        let depth = V::xyz(-sn * 0.9075, -cs * 0.9075, GROUND_Y) * norm2.sqrt().recip();
        let radius = (self.head.w * 0.15).min(0.024 * length);
        let limit = length * 0.20 - 2. * radius;
        let distance2 = plane.dot(plane);
        let slack = limit * limit - distance2;
        let tip = if slack < 0. {
            // A distant target may still be above or behind the head.
            // Keep the tongue at the lips until the muzzle catches up.
            let distance = distance2.sqrt();
            let tucked = (self.f - self.u) * (0.035 * length);
            let out = plane * (limit / distance);
            mouth + out.mix(tucked, ease((distance - limit) / (0.08 * length)))
        } else {
            let room = slack.sqrt();
            mouth + plane + depth * stroke.dot(depth).clamp(-room, room)
        };
        self.tongue = Some(Bone::new(
            Part::Tongue,
            (mouth, radius),
            (tip, radius * 0.9),
            self.u,
            0.5,
        ));
        slack >= 0.
    }
    pub fn shoulder(&self, index: usize) -> V {
        self.bones[LEGS + index * LEG_BONES].a
    }

    /// Heel landmark shared by the simulator, painter and contact measurements.
    pub fn paw(&self, index: usize) -> V {
        let b = &self.bones[LEGS + index * LEG_BONES + 2];
        debug_assert_eq!((b.id, b.paw), (Part::Paw as i32, index as i32));
        b.a
    }

    /// Solve the distal leg from the *blended* shoulder/hip to a ground
    /// constraint. Mixing the old heel back into the solution would cause slip.
    pub(crate) fn place_paw(&mut self, index: usize, heel: V, yaw: f32, scale: f32) {
        let start = LEGS + index * LEG_BONES;
        let leg = &mut self.bones[start..start + LEG_BONES];
        let joint = leg[0].a;
        let bend = if index < 2 { -2. } else { 4. };
        let knee =
            joint.mix(heel, 0.52) + V::xyz(bend * (1. + 0.14 * (heel.z - 5.).max(0.)), 0., 0.);
        let (s, c) = yaw.sin_cos();
        let forward = V::xyz(c, s, 0.) * scale;
        let side = V::xyz(-s, c, 0.) * scale;
        let pad = heel + forward * 3.2;
        leg[0].b = knee.with_w(leg[0].b.w);
        leg[1].a = knee.with_w(leg[1].a.w);
        leg[1].b = heel.with_w(leg[1].b.w);
        leg[2].a = heel.with_w(leg[2].a.w);
        leg[2].b = pad.with_w(leg[2].b.w);
        for (toe, bone) in [-1_f32, 0., 1.].into_iter().zip(&mut leg[3..]) {
            let end = pad + forward * (6. - toe.abs()) + side * (toe * 5.) - UP * (2. * scale);
            bone.a = pad.with_w(bone.a.w);
            bone.b = end.with_w(bone.b.w);
        }
    }

    /// Mix in local coordinates so a change of heading cannot shrink the body.
    pub fn blend(&mut self, other: &Self, weight: f32) {
        if weight <= 0.0 {
            return;
        }
        if weight >= 1.0 || self.head.w == 0.0 {
            *self = *other;
            return;
        }
        self.head = self.head.mix(other.head, weight);
        self.tongue = other.tongue;
        self.f = self.f.mix(other.f, weight);
        self.l = self.l.mix(other.l, weight);
        self.u = self.u.mix(other.u, weight);
        self.nose = self.nose.mix(other.nose, weight);
        self.tail_base = self.tail_base.mix(other.tail_base, weight);
        for (bone, target) in self.bones.iter_mut().zip(&other.bones) {
            debug_assert_eq!((bone.id, bone.paw), (target.id, target.paw));
            bone.a = bone.a.mix(target.a, weight);
            bone.b = bone.b.mix(target.b, weight);
            bone.up = bone.up.mix(target.up, weight);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Model {
    /// Unscaled profile values, including the eye multiplier for the renderer.
    pub shape: Shape,
    length: f32,
    girth: f32,
    head: f32,
    ears: f32,
    fluff: f32,
    tail_step: f32,
    tail_radii: [f32; TAIL_SEGMENTS + 1],
}

impl Model {
    pub fn new(shape: Shape) -> Self {
        let fluff = 2.45 * shape.fluff;
        let tail_radii = std::array::from_fn(|i| {
            let t = i as f32 / TAIL_SEGMENTS as f32;
            6.2 + 2.5 * (fluff - 1.0) - 1.85 * t + 0.55 * (31.416 * t).sin()
        });
        Self {
            shape,
            length: 1.36 * shape.length,
            girth: 1.35 * shape.girth,
            head: 0.82 * shape.head * 1.1,
            ears: 0.78 * shape.ears,
            fluff,
            tail_step: 60.0 * (0.96 * shape.tail) / TAIL_SEGMENTS as f32,
            tail_radii,
        }
    }

    /// The time argument is in seconds. Walking cycles take 0.625 s and
    /// running cycles 1/2.6 s. The left flag selects the resting gaze and tail.
    pub fn sample(&self, act: Act, t: f32, left: bool) -> Frame {
        self.articulate(act, t, left, 0., 0., V::default())
    }

    pub(crate) fn articulate(
        &self,
        act: Act,
        t: f32,
        left: bool,
        shoulders: f32,
        tail: f32,
        look: V,
    ) -> Frame {
        let time = t.max(0.0);
        if act == Act::Dance {
            return crate::dance::pose(self, time, look.x);
        }
        let mut p = Pose::sample(act, time, left);
        // A sideways lean is a spine movement. Resizing the body along
        // that displacement would drag the three grounded feet sideways.
        let lean = if act == Act::Groom {
            std::mem::take(&mut p.chest.y)
        } else {
            0.
        };
        self.fit(&mut p);
        p.chest.y += lean;
        if act == Act::Lick {
            // Look along the top row while the shoulders remain oblique.
            p.yaw -= 0.98 * look.y;
            p.pitch += 0.78 * look.x;
            p.roll -= 0.43 * look.y;
            p.ear_back += 0.75 * look.x;
            p.tail_up -= 0.85 * look.x;
        }
        if act == Act::Look {
            let face = ease((time - 0.12) / 0.38) * (1. - ease((time - 3.65) / 0.35));
            let yaw = crate::motion::angle_difference(-std::f32::consts::FRAC_PI_2, look.x);
            p.yaw += (yaw - p.yaw) * face;
            p.pitch += (crate::render::GROUND_Y.asin() - p.pitch) * face;
        }
        if p.tuck > 0. {
            p.yaw -= 0.74 * look.x * p.tuck;
            p.pitch -= 0.45 * look.y * p.tuck;
            p.head.y -= 5. * look.x * p.tuck;
        }
        if matches!(act, Act::Walk | Act::Run | Act::Idle) {
            // The head leads into a turn, the chest and tail follow with
            // separate time constants. All offsets are in the local rig.
            p.chest.y -= 2. * shoulders;
            p.head.y += 4. * shoulders;
            p.yaw += 0.31 * shoulders;
            p.roll -= 0.12 * shoulders;
            p.tail_side += 0.74 * tail;
            p.tail_side_curl += 0.10 * tail;
        }
        self.assemble(p, time, act == Act::Groom)
    }

    pub(crate) fn rig(&self, mut p: Pose, time: f32) -> Frame {
        self.fit(&mut p);
        self.assemble(p, time, false)
    }

    fn assemble(&self, p: Pose, time: f32, groom: bool) -> Frame {
        let mut rig = Rig {
            frame: Frame::default(),
            next: 0,
        };
        rig.body(self, &p);
        rig.face(self, &p);
        if groom {
            let lick = Pose::lick(time);
            if lick > 0.01 {
                let f = &mut rig.frame;
                let mouth = f.mouth();
                let tip = mouth + (f.f * 12. - f.u * 3.) * (self.head * lick);
                f.tongue = Some(Bone::new(
                    Part::Tongue,
                    (mouth, 3.2 * self.head),
                    (tip, 2.7 * self.head),
                    f.u,
                    0.5,
                ));
            }
        }
        debug_assert_eq!(rig.next, LEGS);
        for i in 0..4 {
            rig.leg(self, &p, i);
        }
        rig.tail(self, &p, time);
        debug_assert_eq!(rig.next, COUNT);
        let mut frame = rig.frame;
        let deform = |v: V| {
            V::new(
                v.x * (1.0 - p.squash * 0.5),
                v.y * (1.0 - p.squash * 0.5),
                v.z * (1.0 + p.squash) + p.lift,
                v.w,
            )
        };
        for bone in &mut frame.bones {
            bone.a = deform(bone.a);
            bone.b = deform(bone.b);
        }
        frame.head = deform(frame.head);
        frame.tail_base = deform(frame.tail_base);
        if p.tuck > 0. {
            let (s, c) = p.tumble.sin_cos();
            let rotate = |v: V| V::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c, v.w);
            let centre = V::xyz(0., s * 17., 33. - 5. * p.tuck);
            let roll = |v: V| rotate(v - UP * 33.) + centre;
            for b in &mut frame.bones {
                b.a = roll(b.a);
                b.b = roll(b.b);
                b.up = rotate(b.up);
            }
            frame.head = roll(frame.head);
            frame.tail_base = roll(frame.tail_base);
            frame.f = rotate(frame.f);
            frame.u = rotate(frame.u);
            frame.l = rotate(frame.l);
        }
        // Same landmark as the nose painted by the Lite face shader.
        frame.nose = frame.head.with_w(0.0) + (frame.f * 0.97 - frame.u * 0.26) * frame.head.w;
        frame
    }

    fn fit(&self, p: &mut Pose) {
        let delta = (p.chest - p.hip) * (self.length - 1.0);
        let offset = V::xyz(delta.x * 0.5, delta.y * 0.5, 0.0);
        let front = offset + UP * (delta.z * 0.65);
        p.hip -= offset;
        p.chest += front;
        p.head += front;
        for foot in &mut p.feet[..2] {
            *foot += offset;
            foot.y *= 1.53 * self.shape.girth;
        }
        for foot in &mut p.feet[2..] {
            *foot -= offset;
            foot.y *= 1.65 * self.shape.girth;
        }
        // Leave the feet and tail anchored when lifting the seated rump.
        let rise = (p.hip_r * self.girth - p.hip.z).max(0.0);
        p.hip.z += rise;
        p.tail_base.z -= rise;
        let raised = ease(p.tail_up);
        p.tail_up -= 0.54 * raised;
        p.tail_side += 0.72 * raised;
        p.tail_side_curl += 0.058 * raised;
        p.hip_r *= self.girth * 1.27;
        p.chest_r *= self.girth * 1.24;
    }
}

struct Rig {
    frame: Frame,
    next: usize,
}

impl Rig {
    fn add(&mut self, bone: Bone) {
        self.frame.bones[self.next] = bone;
        self.next += 1;
    }

    fn body(&mut self, m: &Model, p: &Pose) {
        let axis = (p.chest - p.hip).unit();
        let back = V::xyz(-axis.z, 0.0, axis.x + 0.001).unit();
        let (hr, cr) = (p.hip_r, p.chest_r);
        self.add(Bone::new(Part::Body, (p.hip, hr), (p.chest, cr), back, 0.0));
        let drop = UP * (p.hip.z - hr).clamp(0.0, 4.0);
        let belly = |t| p.hip.mix(p.chest, t) - drop;
        self.add(
            Bone::new(Part::Body, (belly(0.32), hr), (belly(0.65), cr), back, 6.0)
                .interval(0.32, 0.65),
        );
        let tuft = (m.fluff - 1.0).max(0.0);
        for j in 0..5 {
            let t = 0.25 + 0.12 * j as f32;
            let r = hr + (cr - hr) * t;
            let mid = belly(t);
            for (outward, length, tip) in [
                (V::xyz(0.0, -0.87, -0.49), 1.6, 0.65),
                (V::xyz(0.0, 0.87, -0.49), 1.6, 0.65),
                (back * -1.0, 1.5, 0.6),
            ] {
                let a = mid + outward * (r - 5.0);
                let b = mid + outward * (r + length * tuft) - axis * 5.0;
                self.add(Bone::new(Part::Body, (a, 5.0), (b, tip), back, 2.0).interval(t, t));
            }
        }
        let neck = p.chest.mix(p.head, 0.6);
        self.add(Bone::new(
            Part::Neck,
            (p.chest, cr * 0.92),
            (neck, 13.0 * m.head),
            back,
            9.0,
        ));
    }

    fn face(&mut self, m: &Model, p: &Pose) {
        let (sy, cy) = p.yaw.sin_cos();
        let (sp, cp) = p.pitch.sin_cos();
        let (sr, cr) = p.roll.sin_cos();
        let f = V::xyz(cy * cp, sy * cp, sp);
        let left = V::xyz(-sy, cy, 0.0);
        let up = f.cross(left);
        let l = left * cr + up * sr;
        let u = up * cr - left * sr;
        let size = m.head;
        let h = |x, y, z| p.head + (f * x + l * y + u * z) * size;
        self.frame.f = f;
        self.frame.l = l;
        self.frame.u = u;
        self.frame.head = h(1.2, 0.0, 0.0).with_w(19.0 * size);
        self.add(Bone::new(
            Part::Head,
            (h(-1.5, 0.0, 2.0), 18.0 * size),
            (h(3.0, 0.0, -3.0), 16.0 * size),
            u,
            8.0,
        ));
        for d in [-1.0, 1.0] {
            self.add(Bone::new(
                Part::Head,
                (h(-1.0, d * 9.0, 0.0), 11.0 * size),
                (h(6.0, d * 10.0, -5.0), 10.0 * size),
                u,
                5.0,
            ));
            self.add(Bone::new(
                Part::Muzzle,
                (h(12.0, d * 4.0, -7.0), 7.0 * size),
                (h(15.0, d * 3.0, -8.0), 5.0 * size),
                u,
                3.0,
            ));
            for j in [0.0, 1.0, 2.0] {
                let y = 19.0 + 2.0 * m.fluff - j * 1.7;
                let a = h(0.0, d * (14.0 - j), 1.0 - 4.0 * j);
                let b = h(-4.0, d * y, -3.0 - 6.0 * j);
                self.add(Bone::new(Part::Head, (a, 6.0 * size), (b, 0.8), u, 2.0));
            }
        }
        let back = p.ear_back;
        let tall = (24.0 - 6.0 * back) * m.ears;
        for d in [1.0, -1.0] {
            let base = h(-2.0, d * 9.0, 7.0);
            let mid = h(-2.5 - 4.0 * back, d * (13.4 + 2.0 * back), 9.0 + tall * 0.5);
            let tip = h(-4.0 - 11.0 * back, d * (17.0 + 6.0 * back), 9.0 + tall);
            self.add(
                Bone::new(Part::Ear, (base, 10.5), (mid, 6.9), f, 6.0)
                    .interval(0.0, 0.5)
                    .side(d),
            );
            self.add(
                Bone::new(Part::Ear, (mid, 6.9), (tip, 1.5), f, 5.0)
                    .interval(0.5, 1.0)
                    .side(d),
            );
        }
    }

    fn leg(&mut self, m: &Model, p: &Pose, i: usize) {
        let front = i < 2;
        let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let (joint, upper, lower, radius) = if front {
            (
                p.chest + V::xyz(0.0, 13.0 * side * m.shape.girth, -3.0),
                Part::Foreleg,
                Part::Forelow,
                8.0,
            )
        } else {
            (
                p.hip + V::xyz(-1.0, 15.0 * side * m.shape.girth, -3.0),
                Part::Hindleg,
                Part::Hindlow,
                9.4,
            )
        };
        let paw = p.feet[i];
        let knee = joint.mix(paw, 0.52) + V::xyz(if front { -2.0 } else { 4.0 }, 0.0, 0.0);
        let scale = m.shape.paws;
        let width = 1.48 * scale;
        let pad = paw + V::xyz(3.2 * scale, 0.0, 0.0);
        let start = self.next;
        self.add(
            Bone::new(
                upper,
                (joint, radius * 1.48 * m.shape.girth),
                (knee, 6.7 * width),
                UP,
                6.0,
            )
            .interval(0.0, 0.5),
        );
        self.add(
            Bone::new(lower, (knee, 6.7 * width), (paw, 6.0 * width), UP, 4.0).interval(0.5, 1.0),
        );
        self.add(Bone::new(
            Part::Paw,
            (paw, 6.2 * width),
            (pad, 6.0 * width),
            UP,
            2.0,
        ));
        for toe in [-1.0_f32, 0.0, 1.0] {
            let end = pad + V::xyz(6.0 - toe.abs(), toe * 5.0, -2.0) * scale;
            self.add(Bone::new(
                Part::Paw,
                (pad, 5.0 * scale),
                (end, 4.1 * scale),
                UP,
                1.5,
            ));
        }
        for bone in &mut self.frame.bones[start..self.next] {
            bone.paw = i as i32;
            bone.side = side;
        }
    }

    fn tail(&mut self, m: &Model, p: &Pose, t: f32) {
        let mut base = p.hip + p.tail_base;
        self.frame.tail_base = base;
        let mut angle = p.tail_up;
        let mut turn = p.tail_side;
        let n = TAIL_SEGMENTS as f32;
        for i in 0..TAIL_SEGMENTS {
            let (s, c) = angle.sin_cos();
            let (sy, cy) = turn.sin_cos();
            let mut end = base + V::xyz(-c * cy, c * sy, s) * m.tail_step;
            end.z = end.z.max(4.5);
            let softness = if i == 0 { 7.0 } else { 1.5 };
            self.add(
                Bone::new(
                    Part::Tail,
                    (base, m.tail_radii[i]),
                    (end, m.tail_radii[i + 1]),
                    V::xyz(-1.0, 0.0, 0.0),
                    softness,
                )
                .interval(i as f32 / n, (i + 1) as f32 / n),
            );
            base = end;
            let w = i as f32 / (n - 1.0);
            let share = 7.0 / n * (0.55 + 0.9 * w);
            angle += p.tail_curl * 1.16 * share;
            turn += (p.tail_side_curl + p.tail_wave * (t * 3.2 - w * 3.4).sin()) * share;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Shape = Shape {
        length: 1.0,
        girth: 1.0,
        head: 1.0,
        ears: 1.0,
        tail: 1.0,
        fluff: 1.0,
        paws: 1.0,
        eyes: 1.0,
    };

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.0001, "{a} ≠ {b}");
    }

    #[test]
    fn reference_landmarks() {
        let m = Model::new(BASE);
        let standing = m.sample(Act::Idle, 0.0, false);
        let spine = standing.bones[0];
        near(spine.a.x, -39.72);
        near(spine.b.x, 33.72);
        near(spine.a.w, 24.86025);
        near(standing.head.w, 17.138);
        near(standing.tail_base.x, -50.72);
        near(standing.f.y, (-0.25_f32).sin() * 0.24_f32.cos());
        let sitting = m.sample(Act::Sit, 3.8 * 5.0 / 22.0, false);
        near(sitting.tail_base.x, -23.16);
        near(sitting.tail_base.z, 7.0);
        let sleep = m.sample(Act::Nap, 0.0, false);
        assert_eq!(sleep, m.sample(Act::Nap, 80.0, false));
        near(sleep.tail_base.x, -28.24);
        assert!(sleep.head.z < standing.head.z && standing.head.z < sitting.head.z);
    }

    #[test]
    fn independent_profile_multipliers() {
        let frame = |shape| Model::new(shape).sample(Act::Idle, 0.0, false);
        let base = frame(BASE);
        let changed = frame(Shape {
            length: 0.84,
            girth: 0.78,
            head: 1.08,
            paws: 0.72,
            tail: 1.08,
            ..BASE
        });
        let span = |f: &Frame| f.bones[0].b.x - f.bones[0].a.x;
        near(span(&changed) / span(&base), 0.84);
        near(changed.bones[0].a.w / base.bones[0].a.w, 0.78);
        near(changed.head.w / base.head.w, 1.08);
        let tail = |f: &Frame| {
            let d = f.bones[57].b - f.bones[57].a;
            d.dot(d).sqrt()
        };
        near(tail(&changed) / tail(&base), 1.08);
        for pad in [35, 41, 47, 53] {
            near(changed.bones[pad].a.w / base.bones[pad].a.w, 0.72);
        }
    }

    #[test]
    fn strikes_lift_and_land_the_selected_paws() {
        let m = Model::new(BASE);
        for (act, lifted) in [
            (Act::LeftPaw, [true, false]),
            (Act::RightPaw, [false, true]),
            (Act::BothPaws, [true, true]),
        ] {
            let windup = m.sample(act, 0.065, false);
            let impact = m.sample(act, 0.18, false);
            for (i, pad) in [35, 41].into_iter().enumerate() {
                let raised = windup.bones[pad].a;
                let down = impact.bones[pad].a;
                assert_eq!(raised.z > 20.0, lifted[i]);
                assert_eq!(down.x > 55.0, lifted[i]);
                assert!(down.z < 7.0);
            }
        }
    }

    #[test]
    fn topology_stays_fixed_in_all_actions_and_extreme_shapes() {
        let small = Shape {
            length: 0.7,
            girth: 0.65,
            head: 0.8,
            ears: 0.7,
            tail: 0.65,
            fluff: 0.4,
            paws: 0.65,
            eyes: 0.8,
        };
        let large = Shape {
            length: 1.15,
            girth: 1.15,
            head: 1.25,
            ears: 1.35,
            tail: 1.25,
            fluff: 1.2,
            paws: 1.2,
            eyes: 1.2,
        };
        for shape in [small, BASE, large] {
            let m = Model::new(shape);
            let mut mixed = m.sample(Act::Idle, 0.0, false);
            for act in [
                Act::Idle,
                Act::Sit,
                Act::Nap,
                Act::Walk,
                Act::Run,
                Act::LeftPaw,
                Act::RightPaw,
                Act::BothPaws,
                Act::Stretch,
            ] {
                for left in [false, true] {
                    for step in 0..=24 {
                        let frame = m.sample(act, step as f32 / 36.0, left);
                        near(frame.f.dot(frame.l), 0.0);
                        near(frame.f.cross(frame.l).dot(frame.u), 1.0);
                        let mut counts = [0; 4];
                        for (bone, initial) in frame.bones.iter().zip(&mixed.bones) {
                            assert_eq!((bone.id, bone.paw), (initial.id, initial.paw));
                            assert!(bone.a.w > 0.0 && bone.b.w > 0.0);
                            assert!(bone.a.dot(bone.b).is_finite());
                            if bone.paw >= 0 {
                                counts[bone.paw as usize] += 1;
                                assert_eq!(bone.side, if bone.paw % 2 == 0 { 1.0 } else { -1.0 });
                            }
                        }
                        assert_eq!(counts, [6; 4]);
                        assert_eq!(frame.tail_base, frame.bones[57].a.with_w(0.0));
                        for pair in frame.bones[57..].windows(2) {
                            assert_eq!(pair[0].b, pair[1].a);
                        }
                        let expected = mixed.head.mix(frame.head, 0.3);
                        mixed.blend(&frame, 0.3);
                        assert_eq!(mixed.head, expected);
                    }
                }
            }
        }
    }
}
