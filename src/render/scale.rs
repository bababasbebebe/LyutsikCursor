//! Two horizontal rows, fixed-point bilinear interpolation as in ScaleExperiment.h.
#[derive(Default)]
struct Row {
    source: Option<usize>,
    left: usize,
    right: usize,
    data: Vec<u32>,
}
#[derive(Default)]
pub struct Scaler {
    rows: [Row; 2],
    mapping: Vec<usize>,
    input: usize,
}

#[inline]
fn mix(a: u32, b: u32, k: u32) -> u32 {
    const MASK: u32 = 0xff00ff;
    let rb = ((a & MASK) * (256 - k) + (b & MASK) * k) >> 8;
    let ga = ((a >> 8) & MASK) * (256 - k) + ((b >> 8) & MASK) * k;
    (rb & MASK) | (ga & 0xff00ff00)
}

impl Row {
    fn prepare(&mut self, image: &[u32], w: usize, y: usize, map: &[usize]) {
        if self.source == Some(y) {
            return;
        }
        self.source = Some(y);
        self.data[self.left..self.right].fill(0);
        self.data.resize(map.len(), 0);
        let src = &image[w * y..w * (y + 1)];
        self.left = 0;
        self.right = 0;
        if let Some(first) = src.iter().position(|&x| x != 0) {
            let end = src.iter().rposition(|&x| x != 0).unwrap() + 1;
            self.left = map.partition_point(|&u| u < first.saturating_sub(1) << 16);
            self.right = map.partition_point(|&u| u < end << 16);
            let range = self.left..self.right;
            for (dst, &u) in self.data[range.clone()].iter_mut().zip(&map[range]) {
                let i = u >> 16;
                *dst = mix(src[i], src[i + 1], ((u >> 8) & 255) as u32);
            }
        }
    }
}
impl Scaler {
    pub fn copy(
        &mut self,
        src: &[u32],
        w: usize,
        h: usize,
        dst: &mut [u32],
        width: usize,
        height: usize,
    ) {
        assert!(w > 1 && h > 1 && src.len() == w * h && dst.len() == width * height);
        if w == width && h == height {
            dst.copy_from_slice(src);
            return;
        }
        if self.input != w || self.mapping.len() != width {
            self.input = w;
            let du = ((w - 1) << 16) / width;
            self.mapping.clear();
            self.mapping.extend((0..width).map(|x| du * x));
        }
        for r in &mut self.rows {
            r.source = None
        }
        let dv = ((h - 1) << 16) / height;
        for (j, out) in dst.chunks_exact_mut(width).enumerate() {
            let v = j * dv;
            let y = v >> 16;
            let k = ((v >> 8) & 255) as u32;
            for r in y..=y + 1 {
                self.rows[r % 2].prepare(src, w, r, &self.mapping)
            }
            let a = &self.rows[y % 2];
            let b = &self.rows[1 - y % 2];
            let l = a.left.min(b.left);
            let r = a.right.max(b.right);
            out[..l].fill(0);
            out[r..].fill(0);
            interpolate(&a.data[l..r], &b.data[l..r], &mut out[l..r], k);
        }
    }
}

fn interpolate(a: &[u32], b: &[u32], out: &mut [u32], k: u32) {
    use std::arch::x86_64::*;
    assert_eq!(a.len(), out.len());
    assert_eq!(b.len(), out.len());
    let prefix = out.len() / 4 * 4;
    // x64 always supports SSE2. Only complete groups of 16 bytes are loaded.
    unsafe {
        let weight = _mm_set1_epi16(k as i16);
        let zero = _mm_setzero_si128();
        let lerp = |u, v| {
            let diff = _mm_mullo_epi16(_mm_sub_epi16(v, u), weight);
            _mm_srli_epi16(_mm_add_epi16(_mm_slli_epi16(u, 8), diff), 8)
        };
        for x in (0..prefix).step_by(4) {
            let u = _mm_loadu_si128(a.as_ptr().add(x).cast());
            let v = _mm_loadu_si128(b.as_ptr().add(x).cast());
            let lo = lerp(_mm_unpacklo_epi8(u, zero), _mm_unpacklo_epi8(v, zero));
            let hi = lerp(_mm_unpackhi_epi8(u, zero), _mm_unpackhi_epi8(v, zero));
            _mm_storeu_si128(out.as_mut_ptr().add(x).cast(), _mm_packus_epi16(lo, hi));
        }
    }
    for i in prefix..out.len() {
        out[i] = mix(a[i], b[i], k)
    }
}

#[test]
fn matches_scalar_with_padding_and_odd_sizes() {
    let mut scaler = Scaler::default();
    for (w, h, dw, dh) in [
        (13, 23, 29, 44),
        (15, 17, 37, 35),
        (9, 7, 9, 7),
        (9, 7, 21, 15),
        (9, 7, 14, 9),
    ] {
        let src: Vec<u32> = (0..w * h)
            .map(|i| {
                if i % w < 3 || i % w > w - 3 || (i / w) % 3 == 0 {
                    0
                } else {
                    (i as u32).wrapping_mul(123456789)
                }
            })
            .collect();
        let mut dst = vec![!0; dw * dh];
        scaler.copy(&src, w, h, &mut dst, dw, dh);
        if (w, h) == (dw, dh) {
            assert_eq!(dst, src);
            continue;
        }
        for (i, val) in dst.into_iter().enumerate() {
            let u = i % dw * (((w - 1) << 16) / dw);
            let v = i / dw * (((h - 1) << 16) / dh);
            let j = (v >> 16) * w + (u >> 16);
            let horiz = |j: usize| mix(src[j], src[j + 1], ((u >> 8) & 255) as u32);
            assert_eq!(val, mix(horiz(j), horiz(j + w), ((v >> 8) & 255) as u32))
        }
    }
}
