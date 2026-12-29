//! A01–A05. Same input types, clock, pose solver, hit mask and premultiplied
//! CPU renderer as the overlay. No desktop data or external image assets.
use lyutsik::{
    animation::Act,
    input::{Button, Input, Phase, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter},
    runtime::Runtime,
};
use std::{
    f32::consts::TAU,
    fs::{self, File},
    io::{self, BufWriter, Write},
};

const S: Screen = Screen {
    left: 0,
    right: 1920,
    top: 0,
    bottom: 1080,
    scale: 1.5,
};
fn point(x: f32, y: f32) -> Pointer {
    Pointer {
        x: x.round() as i32,
        y: y.round() as i32,
    }
}
fn main() -> io::Result<()> {
    let dir = std::path::Path::new("target/reactions");
    fs::create_dir_all(dir)?;
    let profile = Profile::builtin();
    let model = Model::new(profile.shape);
    let c = Canvas::for_model(&model);
    let k = S.scale;
    for (name, frames, expected) in [
        ("grab", 400, Act::Grab),
        (
            "dig",
            180,
            Act::Dig {
                right: false,
                up: true,
            },
        ),
        ("fall", 590, Act::Watch),
        ("pet", 230, Act::Pet),
    ] {
        let mut pixels =
            BufWriter::with_capacity(1 << 20, File::create(dir.join(format!("{name}.bgra")))?);
        let mut log = BufWriter::new(File::create(dir.join(format!("{name}.csv")))?);
        writeln!(
            log,
            "t,act,x,y,px,py,L,w,h,f0x,f0y,f1x,f1y,f2x,f2y,f3x,f3y,mark"
        )?;
        let mut sim = Runtime::new(model);
        let len = sim.motion.length * k;
        let mut paint = Painter::new(&profile, c);
        let (mut x, mut y) = (0, 0);
        let mut found = false;
        let mut centre = (0., 0.);
        let mut last = None;
        for i in 0..frames {
            let time = i as f64 / 60.;
            let t = time as f32;
            let mut input = Input::default();
            let at = |u: f32, v: f32| point(800. + u * len, 560. + v * len);
            let ramp = |start: i32, n: i32| ((i - start) as f32 / n as f32).clamp(0., 1.);
            let mut mark = "";
            let p = match name {
                "grab" => {
                    if i == 18 {
                        input.button = Some(Button::Left);
                    }
                    if (18..26).contains(&i) {
                        input.phase = Phase::Pressed;
                        mark = "Нажатие";
                    }
                    if (26..365).contains(&i) {
                        input.phase = Phase::Grab;
                        mark = match i {
                            26..=115 => "Вправо · 1L/с",
                            116..=235 => "Пауза 2 с",
                            236..=295 => "По диагонали",
                            _ => "Смена направления",
                        };
                    } else if i >= 365 {
                        mark = "Отпускание";
                    }
                    let q = ramp(235, 60) * 0.707;
                    at(1.5 * ramp(25, 90) + q - ramp(295, 69), q)
                }
                "dig" => {
                    if i == 20 {
                        input.wheel.push(120);
                    }
                    if (66..141).contains(&i) && i % 4 == 2 {
                        input.wheel.push(if i < 102 { 30 } else { -30 });
                    }
                    mark = match i {
                        20..=47 => "Один шаг +120",
                        66..=101 => "Плавно +30",
                        102..=141 => "Реверс −30",
                        142.. => "Завершение",
                        _ => "",
                    };
                    at(0., 0.)
                }
                "fall" => {
                    let angle = TAU * 2. * ramp(12, 84);
                    if i < 98 {
                        mark = "Два круга за 1,4 с";
                        at(0.65 * angle.cos(), 0.65 * angle.sin())
                    } else {
                        if i == 98 {
                            centre = (sim.motion.x, sim.motion.y);
                        }
                        let q = ramp(98, 365);
                        let a = q * TAU * 2.7;
                        if i >= 464 {
                            mark = "Указатель остановлен";
                        }
                        if i >= 562 {
                            mark = "Возврат к погоне";
                        }
                        point(
                            centre.0 + len * (a.sin() * 1.1 + 2. * ramp(561, 28)),
                            centre.1 + len * (0.5 * a.cos() - 0.35),
                        )
                    }
                }
                _ if i < 25 => at(0., 0.),
                _ => {
                    if i == 25 {
                        centre = (sim.motion.x, sim.motion.y - 33. * k);
                    }
                    let q = ramp(25, 20) - ramp(45, 20) + ramp(65, 20);
                    mark = match i {
                        25..=44 => "Первый проход",
                        45..=64 => "Второй проход",
                        65..=85 => "Третий проход",
                        _ => "",
                    };
                    point(centre.0 + len * (q - 0.5) * 0.30, centre.1)
                }
            };
            input.fur = paint.hit((p.x - x) as usize, (p.y - y) as usize);
            let tick = sim.tick(time, p, S, input);
            let action = tick.action.act;
            if last != Some(action) {
                println!("{name} {t:.3} {action:?}");
                last = Some(action);
            }
            found |= action == expected;
            let act = if matches!(action, Act::Dig { .. }) {
                "Dig".to_string()
            } else {
                format!("{action:?}")
            };
            let m = &sim.motion;
            paint.draw(&sim.pose, m.angle, sim.eye, k);
            x = (m.x - k * c.x).round() as i32;
            y = (m.y - k * c.y).round() as i32;
            write!(
                log,
                "{time:.6},{act},{x},{y},{},{},{len},{},{}",
                p.x, p.y, paint.w, paint.h
            )?;
            for j in 0..4 {
                let foot = project(sim.pose.paw(j), m.angle);
                write!(
                    log,
                    ",{:.3},{:.3}",
                    x as f32 + k * (c.x + foot.x),
                    y as f32 + k * (c.y - foot.y)
                )?;
            }
            writeln!(log, ",\"{mark}\"")?;
            for px in &paint.pixels {
                pixels.write_all(&px.to_le_bytes())?;
            }
        }
        assert!(found, "missing action {name}");
        log.flush()?;
        pixels.flush()?;
    }
    Ok(())
}
