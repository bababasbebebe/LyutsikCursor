//! Materials are resolved once per profile. Fur coordinates stay on the skeleton.
use super::{raster::Sample, Frame, V};
use crate::maths::ease;
use crate::profile::{Marking, Pattern, Profile};
use std::f32::consts::PI;

pub const PAPER: V = V::xyz(250., 250., 247.);
const INK: V = V::xyz(32., 25., 29.);
fn rgb(c: [u8; 3]) -> V {
    V::xyz(c[0] as f32, c[1] as f32, c[2] as f32)
}
pub fn pack(c: V) -> u32 {
    let channel = |v: f32| (v + 0.5) as u8;
    u32::from_le_bytes([channel(c.z), channel(c.y), channel(c.x), 255])
}
fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}
pub fn cover(d: f32, width: f32) -> f32 {
    (0.5 - d / width).clamp(0., 1.)
}
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    ease((x - a) / (b - a))
}
fn sine(v: f32) -> f32 {
    let u = v * (0.5 / PI);
    let u = u - (u + 0.5).floor();
    let y = 8. * u * (1. - 2. * u.abs());
    y * (0.775 + 0.225 * y.abs())
}

pub struct Palette {
    base: V,
    dark: V,
    light: V,
    eyes: V,
    ear: V,
    nose: V,
    stripes: bool,
    bib: bool,
    blaze: bool,
    socks: [bool; 4],
    tip: bool,
    eye_size: f32,
}
impl Palette {
    pub fn new(p: &Profile) -> Self {
        use Marking::*;
        let has = |m| p.markings.contains(&m);
        let c = p.coat;
        Self {
            base: rgb(c.base),
            dark: rgb(c.secondary),
            light: rgb(c.light),
            eyes: rgb(c.eyes),
            ear: rgb(c.inner_ear),
            nose: rgb(c.nose),
            stripes: c.pattern == Pattern::Tabby,
            bib: has(Chest),
            blaze: has(Blaze),
            socks: [FrontLeft, FrontRight, HindLeft, HindRight].map(has),
            tip: has(TailTip),
            eye_size: p.shape.eyes,
        }
    }
}

pub struct Shader<'a> {
    pub palette: &'a Palette,
    pub frame: &'a Frame,
    pub eye: f32,
    pub aa: f32,
    pub axis: V,
}
impl Shader<'_> {
    fn face(&self, p: V, n: V, id: i32, edge: f32, t: f32) -> V {
        let pal = self.palette;
        let h = self.frame;
        let inv = h.head.w.recip();
        let mut hv = (p - h.head) * inv;
        let hh = 1. - hv.x * hv.x - hv.y * hv.y;
        hv.z = hh.max(0.).sqrt();
        let (f, x, u) = (hv.dot(h.f), hv.dot(h.l).abs(), hv.dot(h.u));
        let mut c = pal.base;
        if id == 8 {
            let inner =
                cover(edge + 2.9, self.aa * 2.) * smooth(0.15, 0.4, h.f.z) * smooth(0.12, 0.5, t);
            if pal.stripes {
                c = c.mix(pal.dark, 0.44 * smooth(0.72, 1., t))
            }
            return c.mix(pal.ear, inner) * (0.93 + 0.1 * n.z.clamp(0., 1.));
        }
        let fa = self.aa * inv * 1.14;
        if hh > 0. && f > 0. {
            if pal.stripes {
                let pads = length(x - 0.18, (u + 0.47) * 1.08);
                let brow = length(x - 0.43, (u - 0.21) * 2.1);
                c = c.mix(pal.light, 0.79 * (1. - smooth(0.1, 0.5, brow)));
                c = c.mix(pal.light, 1. - smooth(0.21, 0.37, pads));
                let fork = (x - 0.16 * (u - 0.22))
                    .abs()
                    .min((x - 0.13 - 0.31 * u * u).abs());
                let m = 0.77
                    * (1. - smooth(0.006, 0.073, fork))
                    * smooth(0.06, 0.46, u)
                    * (1. - 0.6 * smooth(0.62, 0.99, u));
                let sweep = u + 0.42 - 0.64 * (x - 0.56) * (x - 0.56);
                let cheek = (sweep - 0.18).abs().min(sweep.abs());
                let m = m.max(0.61 * smooth(0.41, 0.83, x) * (1. - smooth(0.008, 0.076, cheek)));
                c = c.mix(pal.dark, m * smooth(0.02, 0.25, f));
            } else {
                c = c * (0.87 + 0.15 * hv.z);
            }
            if pal.blaze {
                c = c.mix(
                    pal.light,
                    cover(x - 0.105 - 0.16 * u.abs(), fa) * smooth(-0.74, -0.46, u),
                );
            }
            let size = 0.255 * pal.eye_size;
            let ex = (x - 0.43) / size;
            let ey = (u - 0.03) / size;
            let fw = fa / size / f.max(0.32);
            if self.eye > 0.24 {
                let ey = ey / (0.4 + 0.6 * self.eye);
                let r = length(ex, ey);
                c = c.mix(INK, cover(r - 1.16, fw));
                c = c.mix(
                    pal.eyes * (1.18 - 0.52 * smooth(-0.55, 0.65, ey)),
                    cover(r - 1., fw),
                );
                // Project eye travel onto the local face axes. Mirror only
                // the horizontal component for the opposite eye.
                let gx = ex - 0.36 * hv.dot(h.l).signum() * h.gaze.dot(h.l);
                let gy = ey - 0.36 * h.gaze.dot(h.u);
                c = c.mix(INK, cover(length(gx, gy) - 0.65, fw));
                c = c.mix(
                    V::xyz(255., 255., 255.),
                    cover(length(gx + 0.24, gy - 0.30) - 0.2, fw),
                );
            } else {
                let v = 0.45 - ey;
                c = c.mix(
                    INK,
                    cover(((length(ex, v) - 1.).abs() - 0.17).max(0.25 - v), fw),
                );
            }
            let lip = ((u + 0.48 + 0.18 * x - 1.41 * x * x).abs() - 0.017).max(x - 0.23);
            let seam = (x - 0.018).max((u + 0.42).abs() - 0.08);
            c = c.mix(INK, cover(lip.min(seam), fa));
            let whisk = ((u + 0.42 + 0.22 * x * x).abs() - 0.066).abs() - 0.017;
            c = c.mix(pal.light, cover(whisk, fa) * smooth(0.25, 0.56, x));
        }
        if h.f.z > -0.25 {
            let g = hv - h.f * 0.97 + h.u * 0.26;
            let len = length(h.u.x, h.u.y).max(0.001);
            let nx = (g.x * h.u.y - g.y * h.u.x).abs() / (len * h.f.z.abs().max(0.56));
            let ny = (g.x * h.u.x + g.y * h.u.y) / len + 0.042;
            let nd = (nx - 0.64 * ny - 0.082).max(ny - 0.053);
            c = c.mix(INK.mix(pal.nose, cover(nd + 0.033, fa)), cover(nd, fa));
        }
        c
    }

    pub fn shade(&self, mut p: V, z: Sample) -> V {
        let pal = self.palette;
        let body = &self.frame.bones[0];
        if z.bone == self.frame.bones.len() {
            return V::xyz(239., 113., 136.).mix(V::xyz(255., 168., 173.), z.t);
        }
        let b = &self.frame.bones[z.bone];
        let center = b.a.mix(b.b, z.t);
        p.z = z.depth.max(center.z);
        let n = (p - center) * center.w.max(0.1).recip();
        let t = b.t0 + (b.t1 - b.t0) * z.t;
        if matches!(b.id, 2 | 8 | 12) {
            return self.face(p, n, b.id, z.edge, t);
        }
        let mut c = pal.base;
        let mut m = 0.;
        let mut light = 0.;
        match b.id {
            0 | 1 | 3 | 5 => {
                let rel = p - body.a;
                let height = rel.dot(b.up) / body.a.w;
                let bib = smooth(0.34, 0.94, (p - body.b).dot(self.frame.f) / body.b.w);
                if pal.stripes {
                    let along = rel.dot(self.axis);
                    let wave =
                        along * 0.51 + 2.7 * height + 1.26 * sine(5. * height + along * 0.27);
                    let bars = sine(wave)
                        + 0.39 * sine(2. * wave + height * 15.)
                        + 0.17 * sine(3. * along - height * 31.);
                    m = 0.32 * smooth(-0.26, 1.28, bars) * smooth(-0.94, 0.36, height)
                        + 0.31 * smooth(0.62, 1.05, height);
                    c = c.mix(pal.light, (0.6 * smooth(0.35, 1., -height)).max(0.92 * bib));
                    m *= 1. - bib;
                    if matches!(b.id, 3 | 5) {
                        m *= 1. - smooth(0.1, 0.5, t)
                    }
                }
                if pal.bib && b.id <= 1 {
                    light = smooth(0.12, 0.37, (p - body.b).dot(self.axis) / body.b.w);
                }
            }
            9 => {
                if pal.stripes {
                    m = (0.84 * smooth(0.39, 0.9, 0.5 + 0.5 * sine(t * 10. * PI + PI * 0.5)))
                        .max(smooth(0.86, 0.92, t))
                }
                if pal.tip {
                    light = smooth(0.78, 0.84, t)
                }
            }
            4 | 6 if pal.stripes => {
                m = 0.62 * smooth(0.17, 0.96, sine(28. * t + 0.46 * n.x + PI * 0.5))
            }
            7 if pal.stripes => c = c.mix(pal.light, 0.54) * (0.9 + 0.1 * smooth(-0.4, 0.65, n.y)),
            _ => {}
        }
        if matches!(b.id, 4 | 6 | 7) && b.paw >= 0 && pal.socks[b.paw as usize] {
            light = if b.id == 7 { 1. } else { smooth(0.75, 0.85, t) };
        }
        let brightness = 0.93 + 0.1 * n.dot(V::xyz(-0.32, 0.62, 0.72)).clamp(0., 1.);
        c = (c.mix(pal.light, light) * brightness).mix(pal.dark, m * (1. - light));
        c * (0.935 + 0.065 * smooth(-3., -0.6, (p.y - self.frame.head.y) / self.frame.head.w))
    }
}
