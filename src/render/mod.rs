//! CPU projection, depth and lighting. Pixels in memory are premultiplied BGRA.
mod coat;
mod raster;
mod scale;
#[cfg(test)]
mod tests;
use crate::{
    animation::Act,
    maths::V,
    model::{Frame, Model},
    profile::Profile,
};
use coat::{cover, pack, smooth, Palette, Shader, PAPER};
use raster::Raster;
pub use scale::Scaler;

pub const MAX_NATIVE: f32 = 1.6;
/// Orthographic scale of a world-space displacement along the camera's ground axis.
pub const GROUND_Y: f32 = 0.42;

#[derive(Clone, Copy, Debug)]
pub struct Canvas {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
impl Canvas {
    pub const LITE: Self = Self {
        x: 120.,
        y: 150.,
        width: 240.,
        height: 206.,
    };
    /// A fixed origin for all actions prevents reallocation and subpixel jumps.
    /// Bound a full turn, including enlarged paws, halo and tail, once at startup.
    pub fn for_model(model: &Model) -> Self {
        use Act::*;
        let (mut x, mut y, mut bottom) = (120.0_f32, 150.0_f32, 56.0_f32);
        for (act, period) in [
            (Idle, 6.),
            (Walk, 0.625),
            (Run, 1. / 2.6),
            (Sit, 6.),
            (Nap, 0.),
            (LeftPaw, 0.425),
            (RightPaw, 0.425),
            (BothPaws, 0.5),
            (Stretch, 1.1),
            (Hunt, 1.5),
            (Groom, 3.8),
            (Look, 4.),
            (Grab, 1.),
            (Lick, 1.),
            (Dance, 5.4),
            (Fall, 1.1),
            (Pet, 2.),
            (
                Dig {
                    right: false,
                    up: true,
                },
                1.,
            ),
        ] {
            let steps = if act == Dance { 162 } else { 24 };
            for i in 0..=steps {
                let frame = model.sample(act, period * i as f32 / steps as f32, false);
                for b in &frame.bones {
                    for p in [b.a, b.b] {
                        let r = (p.x * p.x + p.y * p.y).sqrt();
                        let pad = p.w + 12.;
                        x = x.max(r + pad);
                        y = y.max(r * 0.42 + p.z * 0.9075 + pad);
                        bottom = bottom.max(r * 0.42 - p.z * 0.9075 + pad);
                    }
                }
            }
        }
        Self {
            x: x.ceil(),
            y: y.ceil(),
            width: 2. * x.ceil(),
            height: y.ceil() + bottom.ceil(),
        }
    }
    pub fn dimensions(self, scale: f32) -> (usize, usize) {
        (
            (self.width * scale).round() as usize,
            (self.height * scale).round() as usize,
        )
    }
}

/// Camera rotation is applied after local pose blending.
pub fn project(p: V, angle: f32) -> V {
    let (s, c) = angle.sin_cos();
    view(p, s, c)
}
fn view(p: V, s: f32, c: f32) -> V {
    let y = p.x * s + p.y * c;
    V::new(
        p.x * c - p.y * s,
        y * GROUND_Y + p.z * 0.9075,
        p.z * 0.42 - y * 0.9075,
        p.w,
    )
}

pub struct Painter {
    palette: Palette,
    girth: f32,
    paws: f32,
    raster: Raster,
    pub canvas: Canvas,
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
}
impl Painter {
    pub fn new(p: &Profile, canvas: Canvas) -> Self {
        Self {
            palette: Palette::new(p),
            girth: p.shape.girth,
            paws: p.shape.paws,
            raster: Raster::default(),
            canvas,
            w: 0,
            h: 0,
            pixels: Vec::new(),
        }
    }
    /// Threshold excludes the shadow and translucent halo.
    pub fn hit(&self, x: usize, y: usize) -> bool {
        x < self.w && y < self.h && self.pixels[y * self.w + x] >> 24 >= 160
    }
    fn shadow(&mut self, p: V, rx: f32, ry: f32, alpha: f32, scale: f32) {
        let x = self.canvas.x + p.x;
        let y = self.canvas.y - p.y + 1.;
        let x0 = ((x - rx) * scale) as usize;
        let x1 = self.w.min(((x + rx) * scale + 1.) as usize);
        let y0 = ((y - ry) * scale) as usize;
        let y1 = self.h.min(((y + ry) * scale + 1.) as usize);
        for j in y0..y1 {
            let v = ((j as f32 + 0.5) / scale - y) / ry;
            for i in x0..x1 {
                let u = ((i as f32 + 0.5) / scale - x) / rx;
                let f = (1. - u * u - v * v).max(0.);
                let dst = &mut self.pixels[j * self.w + i];
                *dst = (*dst).max(((f * f * alpha) as u32) << 24);
            }
        }
    }

    pub fn draw(&mut self, model: &Frame, angle: f32, open: f32, scale: f32) {
        let scale = scale.min(MAX_NATIVE);
        let aa = 1.27 / scale;
        (self.w, self.h) = self.canvas.dimensions(scale);
        self.pixels.clear();
        self.pixels.resize(self.w * self.h, 0);
        let (s, c) = angle.sin_cos();
        let camera = |v| view(v, s, c);
        let mut frame = *model;
        frame.head = camera(frame.head);
        frame.f = camera(frame.f).unit();
        frame.l = camera(frame.l).unit();
        frame.u = camera(frame.u).unit();
        for (i, b) in frame.bones.iter_mut().chain(&mut frame.tongue).enumerate() {
            if i == 0 {
                for j in 0..=4 {
                    let p = b.a.mix(b.b, j as f32 * 0.25);
                    let mut foot = camera(V::xyz(p.x, p.y, 0.));
                    foot.x += 6.;
                    self.shadow(foot, 37. * self.girth, 14. * self.girth, 34., scale);
                }
            }
            if b.id == 7 && b.a.z < 18. {
                let at = camera(V::xyz(b.a.x, b.a.y, 0.));
                self.shadow(
                    at,
                    14. * self.paws,
                    6. * self.paws,
                    56. * (1. - b.a.z / 22.).clamp(0., 1.),
                    scale,
                );
            }
            b.a = camera(b.a);
            b.b = camera(b.b);
            b.up = camera(b.up);
        }
        self.raster.draw(&frame, self.canvas, scale, self.w, self.h);
        let axis = (frame.bones[0].b - frame.bones[0].a).unit();
        let shader = Shader {
            palette: &self.palette,
            frame: &frame,
            eye: open,
            aa,
            axis,
        };
        for (y, &(l, r)) in self.raster.rows.iter().enumerate() {
            let py = self.canvas.y - (y as f32 + 0.5) / scale;
            for x in l..r {
                let z = self.raster.blocks[y * self.raster.stride + x / 4].sample(x % 4);
                if z.edge > 6. + aa {
                    continue;
                }
                let dst = &mut self.pixels[y * self.w + x];
                if z.edge < 0.5 * aa {
                    let p = V::xyz((x as f32 + 0.5) / scale - self.canvas.x, py, 0.);
                    let coverage = cover(z.edge, aa);
                    *dst = pack(PAPER.mix(shader.shade(p, z), coverage));
                } else {
                    let rim = cover(z.edge - 2.48, aa);
                    let a = (((*dst >> 24) as f32) / 255.).max(0.1 * smooth(5.98, 2.48, z.edge));
                    let alpha = ((a + (1. - a) * rim) * 255. + 0.5) as u32;
                    *dst = (alpha << 24) | (((250. * rim) as u32) * 0x10100) | (247. * rim) as u32;
                }
            }
        }
    }
}
