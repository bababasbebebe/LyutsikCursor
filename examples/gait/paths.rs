//! Shared physical cursor paths for telemetry and frame capture.
use lyutsik::{input::Pointer, motion::Screen, render::GROUND_Y};
use std::f64::consts::{FRAC_PI_4, TAU};

#[derive(Clone, Copy, PartialEq)]
pub enum Path {
    Straight(u8, bool),
    Walk,
    Run,
    Jump,
    Circle(i8),
    Eight,
    Seam(bool),
}

impl Path {
    pub fn name(self) -> String {
        match self {
            Self::Straight(i, edge) => format!(
                "{}{}",
                if edge { "edge" } else { "center" },
                u16::from(i) * 45
            ),
            Self::Walk => "walk".into(),
            Self::Run => "run".into(),
            Self::Jump => "jump".into(),
            Self::Circle(1) => "circle".into(),
            Self::Circle(_) => "clockwise".into(),
            Self::Eight => "eight".into(),
            Self::Seam(scaled) => if scaled { "dpi" } else { "seam" }.into(),
        }
    }

    pub fn duration(self) -> u32 {
        match self {
            Self::Straight(..) => 23,
            Self::Walk => 10,
            Self::Run | Self::Jump | Self::Seam(_) => 6,
            Self::Circle(_) | Self::Eight => 14,
        }
    }

    pub fn sample(self, time: f64, length: f32, scale: f32) -> (Pointer, Screen) {
        let l = f64::from(length * scale);
        let mut s = Screen {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
            scale,
        };
        let (cx, cy) = (1920., 1080.);
        let (x, y) = match self {
            Self::Straight(i, edge) => {
                let (dy, dx) = (FRAC_PI_4 * f64::from(i)).sin_cos();
                let radius = if edge {
                    (cx / dx.abs()).min(cy / dy.abs()) - 1.
                } else {
                    0.
                };
                // The directions are defined on screen, speed on the ground.
                let d = radius - (4. - time.min(4.)) * l / dx.hypot(dy / f64::from(GROUND_Y));
                let tremor = if (11.5..11.6).contains(&time) { 1. } else { 0. };
                (cx + dx * d - tremor * dx.signum(), cy - dy * d)
            }
            Self::Walk => (cx + (time.min(8.) - 4.) * l, cy),
            Self::Run => (cx + (time.min(4.) - 2.) * l * 3., cy),
            Self::Jump => (
                cx + if (0.5..1.5).contains(&time) {
                    300.
                } else {
                    -300.
                },
                cy,
            ),
            Self::Circle(sign) => {
                let (y, x) = (time.min(12.) * TAU / 6.).sin_cos();
                (cx + x * 1.55 * l, cy - y * 1.55 * l * f64::from(sign))
            }
            Self::Eight => {
                let q = time.min(12.) * TAU / 6.;
                (cx + q.sin() * 2. * l, cy - (2. * q).sin() * 0.64 * l)
            }
            Self::Seam(scaled) => {
                let x = -l * 2. * (time.min(4.) * TAU / 4.).cos();
                if x.round() < 0. {
                    s.left = -1920;
                    s.right = 0;
                    s.top = -240;
                    s.bottom = 840;
                } else {
                    s.right = 1920;
                    s.bottom = 1080;
                    if scaled {
                        s.scale *= 1.5;
                    }
                }
                (x, 400.)
            }
        };
        let p = Pointer {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        assert!((s.left..s.right).contains(&p.x) && (s.top..s.bottom).contains(&p.y));
        (p, s)
    }
}
