//! Four adjacent samples per block. SSE2 is part of the Windows x64 baseline.
//! No unaligned pointer access. All SIMD values are local or aligned by Rust.
use super::{Canvas, Frame};
use std::arch::x86_64::*;
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy)]
struct Quad(__m128);
impl From<f32> for Quad {
    #[inline]
    fn from(x: f32) -> Self {
        unsafe { Self(_mm_set1_ps(x)) }
    }
}
macro_rules! op {
    ($trait:ident,$method:ident,$func:ident) => {
        impl<T: Into<Quad>> $trait<T> for Quad {
            type Output = Quad;
            #[inline]
            fn $method(self, x: T) -> Quad {
                unsafe { Quad($func(self.0, x.into().0)) }
            }
        }
    };
}
op!(Add, add, _mm_add_ps);
op!(Mul, mul, _mm_mul_ps);
op!(Sub, sub, _mm_sub_ps);
impl Quad {
    #[inline]
    fn abs(self) -> Self {
        unsafe { Self(_mm_andnot_ps(_mm_set1_ps(-0.), self.0)) }
    }
    #[inline]
    fn min(self, b: Self) -> Self {
        unsafe { Self(_mm_min_ps(self.0, b.0)) }
    }
    #[inline]
    fn pos(self) -> Self {
        unsafe { Self(_mm_max_ps(self.0, _mm_setzero_ps())) }
    }
    #[inline]
    fn sat(self) -> Self {
        self.pos().min(1.0.into())
    }
    #[inline]
    fn sqrt(self) -> Self {
        unsafe { Self(_mm_sqrt_ps(self.0)) }
    }
    #[inline]
    fn select(mask: __m128, yes: Self, no: Self) -> Self {
        unsafe {
            Self(_mm_or_ps(
                _mm_and_ps(mask, yes.0),
                _mm_andnot_ps(mask, no.0),
            ))
        }
    }
    #[inline]
    fn lanes(self) -> [f32; 4] {
        let mut lanes = [0.; 4];
        unsafe { _mm_storeu_ps(lanes.as_mut_ptr(), self.0) };
        lanes
    }
}

#[derive(Clone, Copy)]
pub(super) struct Block {
    edge: Quad,
    depth: Quad,
    t: Quad,
    bone: Quad,
}
impl Block {
    fn empty() -> Self {
        Self {
            edge: 1000.0.into(),
            depth: (-1000.0).into(),
            t: 0.0.into(),
            bone: 0.0.into(),
        }
    }
    #[inline]
    pub fn sample(self, i: usize) -> Sample {
        Sample {
            edge: self.edge.lanes()[i],
            depth: self.depth.lanes()[i],
            t: self.t.lanes()[i],
            bone: self.bone.lanes()[i] as usize,
        }
    }
}
pub(super) struct Sample {
    pub edge: f32,
    pub depth: f32,
    pub t: f32,
    pub bone: usize,
}

#[derive(Default)]
pub(super) struct Raster {
    pub blocks: Vec<Block>,
    pub rows: Vec<(usize, usize)>,
    pub stride: usize,
}

impl Raster {
    pub fn draw(&mut self, frame: &Frame, view: Canvas, scale: f32, w: usize, h: usize) {
        self.stride = w.div_ceil(4);
        self.blocks.clear();
        self.blocks.resize(self.stride * h, Block::empty());
        self.rows.clear();
        self.rows.resize(h, (w, 0));
        let pad = 6. + 1.27 / scale;
        let step = scale.recip();
        for (i, bone) in frame.bones.iter().chain(&frame.tongue).enumerate() {
            let (p, q, k) = (bone.a, bone.b, bone.up.w);
            let d = q - p;
            let x0 = ((view.x + (p.x - p.w).min(q.x - q.w) - pad) * scale) as usize;
            let x1 = w.min(((view.x + (p.x + p.w).max(q.x + q.w) + pad) * scale + 1.) as usize);
            let y0 = ((view.y - (p.y + p.w).max(q.y + q.w) - pad) * scale) as usize;
            let y1 = h.min(((view.y - (p.y - p.w).min(q.y - q.w) + pad) * scale + 1.) as usize);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let len = d.x * d.x + d.y * d.y;
            let inv = len.max(0.001).recip();
            let slope = d.w / (len - d.w * d.w).max(0.0001).sqrt();
            let sphere = len <= d.w * d.w + 0.0001;
            let start = Quad(unsafe { _mm_setr_ps(0.5, 1.5, 2.5, 3.5) }) + (x0 & !3) as f32;
            let soft = if k > 0.0 { 0.25 / k } else { 0.0 };
            for y in y0..y1 {
                let (l, r) = &mut self.rows[y];
                *l = (*l).min(x0);
                *r = (*r).max(x1);
                let dy = Quad::from(view.y - (y as f32 + 0.5) * step - p.y);
                let offset = y * self.stride;
                let mut index = start;
                for z in &mut self.blocks[offset + x0 / 4..offset + x1.div_ceil(4)] {
                    let dx = index * step - view.x - p.x;
                    index = index + 4.;
                    let along = dx * d.x + dy * d.y;
                    let point = if sphere {
                        Quad::from(if d.w >= 0. { 1. } else { 0. })
                    } else {
                        ((along + (dx * d.y - dy * d.x).abs() * slope) * inv).sat()
                    };
                    let ax = dx - point * d.x;
                    let ay = dy - point * d.y;
                    let dist = (ax * ax + ay * ay).sqrt() - (point * d.w + p.w);
                    if unsafe { _mm_movemask_ps(_mm_cmple_ps(dist.0, _mm_set1_ps(pad))) } == 0 {
                        continue;
                    }
                    let v = (along * inv).sat();
                    let ox = dx - v * d.x;
                    let oy = dy - v * d.y;
                    let radius = v * d.w + p.w;
                    let depth = v * d.z + p.z + (radius * radius - ox * ox - oy * oy).pos().sqrt();
                    // Silhouette smooth union and nearest visible material are distinct.
                    let (front, take) = unsafe {
                        let front = _mm_and_ps(
                            _mm_cmplt_ps(dist.0, _mm_setzero_ps()),
                            _mm_cmpgt_ps(depth.0, z.depth.0),
                        );
                        let near = _mm_and_ps(
                            _mm_cmplt_ps(z.depth.0, _mm_set1_ps(-900.)),
                            _mm_cmplt_ps(dist.0, z.edge.0),
                        );
                        (front, _mm_or_ps(front, near))
                    };
                    z.depth = Quad::select(front, depth, z.depth);
                    z.bone = Quad::select(take, (i as f32).into(), z.bone);
                    z.t = Quad::select(take, v, z.t);
                    let gap = (Quad::from(k) - (dist - z.edge).abs()).pos();
                    z.edge = z.edge.min(dist) - gap * gap * soft;
                }
            }
        }
    }
}
