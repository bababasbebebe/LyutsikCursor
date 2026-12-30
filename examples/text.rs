//! Replays T01–T05 with a synthetic pointer and the production rig.
use lyutsik::{
    input::{Input, Phase, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter},
    runtime::Runtime,
};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

const SCREEN: Screen = Screen {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
    scale: 1.,
};

fn cue(case: &str, i: i32) -> &'static str {
    if case == "exit" {
        return match i {
            ..=465 => "Вращение",
            466..=470 => "Сдвиг на 1 пкс",
            471..=475 => "Перекат",
            476..=483 => "Опора",
            _ => "Подъём",
        };
    }
    if case != "dance" {
        return match i {
            ..=7 => "Захват",
            8..=29 => "Выделение",
            30..=87 => "Движение",
            88..=104 => "Первая половина",
            105..=119 => {
                if case == "corner" {
                    "Поворот на 90°"
                } else {
                    "Середина"
                }
            }
            120..=179 => "Вторая половина",
            180 => "Конец пути",
            181..=192 => "ЛКМ отпущена",
            193..=216 => "Угасание",
            _ => "После 600 мс",
        };
    }
    if i < 300 {
        return "Печать";
    }
    if i < 315 {
        return "Вход";
    }
    match (i - 315) % 324 {
        0..=11 => "Стойка",
        12..=44 => "Пружина",
        45..=77 => "Выброс лапы",
        78..=92 => "Первый шаг",
        93..=118 => "Второй шаг",
        119..=125 => "Наклон",
        126..=134 => "Раскрытие",
        135..=149 | 195..=209 | 255..=269 => "Спина",
        150..=164 | 210..=224 | 270..=284 => "Мах",
        165..=194 | 225..=254 | 285..=308 => "Грудь",
        309..=322 => "Возврат",
        _ => "Стык",
    }
}

fn over(top: u32, base: u32) -> u32 {
    if base == 0 {
        return top;
    }
    let mut bytes = top.to_le_bytes();
    let inv = 255 - bytes[3] as u32;
    for (out, under) in bytes.iter_mut().zip(base.to_le_bytes()) {
        *out = out.saturating_add(((inv * under as u32 + 127) / 255) as u8);
    }
    u32::from_le_bytes(bytes)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let name = args[1].as_str();
    let dir = Path::new(&args[2]);
    let edge = name == "edge";
    fs::create_dir_all(dir)?;
    let profile = Profile::builtin();
    let model = Model::new(profile.shape);
    let canvas = Canvas::for_model(&model);
    let k = if edge { 1.0625 } else { SCREEN.scale };
    let screen = Screen { scale: k, ..SCREEN };
    let mut paint = Painter::new(&profile, canvas);
    let (first, end) = match name {
        "dance" => (285, 981),
        "exit" => (432, 505),
        "edge" => (0, 210),
        "corner" | "diagonal" => (0, 228),
        _ => panic!("unknown scene"),
    };
    let mut sim = Runtime::new(model);
    let mut overlay = Vec::new();
    let mut pointer = Pointer { x: 960, y: 540 };
    let mut log = BufWriter::new(File::create(dir.join(format!("{name}.csv")))?);
    let mut pixels =
        BufWriter::with_capacity(1 << 20, File::create(dir.join(format!("{name}.bgra")))?);
    let columns = if edge { "gap,alpha," } else { "" };
    writeln!(log, "t,act,x,y,px,py,L,w,h,f0x,f0y,f0z,f1x,f1y,f1z,f2x,f2y,f2z,f3x,f3y,f3z,{columns}angle,eye,elapsed,redraw,mark")?;

    for i in 0..end {
        let t = i as f64 / 60.;
        let mut input = Input::default();
        if edge {
            // Same physical pointer trajectory as contact_near_screen_edges.
            pointer = Pointer {
                x: 300 + 3 * (i - 60).max(0),
                y: 25,
            };
            input.phase = match i {
                ..=29 => Phase::Free,
                30..=39 => Phase::Grab,
                _ => Phase::Lick,
            };
        } else if first == 0 {
            let u = ((i as f32 - 30.) / 150.).clamp(0., 1.);
            let (dx, dy) = if name == "corner" {
                (4. * u.min(0.5), 4. * (u - 0.5).max(0.))
            } else {
                (8f32.sqrt() * u, 8f32.sqrt() * u)
            };
            pointer.x = 960 + (dx * sim.motion.length).round() as i32;
            pointer.y = 540 + (dy * sim.motion.length).round() as i32;
            input.phase = match i {
                ..=7 => Phase::Grab,
                8..=180 => Phase::Lick,
                _ => Phase::Free,
            };
        } else if name == "exit" && i >= 466 {
            pointer.x = 961;
        } else {
            input.typing = i % 30 == 0;
        }
        let tick = sim.tick(t, pointer, screen, input);
        if i < first {
            continue;
        }
        let act = tick.action.act;
        let m = &sim.motion;
        paint.draw(&sim.pose, m.angle, sim.eye, k);
        let (x, y) = ((m.x - k * canvas.x).round(), (m.y - k * canvas.y).round());
        let pad = match name {
            "edge" => 48,
            "corner" | "diagonal" => 120,
            _ => 0,
        };
        let (w, h) = (paint.w + 2 * pad, paint.h + 2 * pad);
        overlay.resize(w * h, 0);
        sim.trail.paint(
            Pointer {
                x: x as i32 - pad as i32,
                y: y as i32 - pad as i32,
            },
            w,
            &mut overlay,
        );
        for (row, line) in paint.pixels.chunks_exact(paint.w).enumerate() {
            let from = (row + pad) * w + pad;
            for (dst, src) in overlay[from..].iter_mut().zip(line) {
                *dst = over(*src, *dst);
            }
        }
        let (left, top) = (x - pad as f32, y - pad as f32);
        write!(
            log,
            "{t:.6},{act:?},{left},{top},{},{},{},{w},{h}",
            pointer.x,
            pointer.y,
            k * m.length
        )?;
        for j in 0..4 {
            let heel = sim.pose.paw(j);
            let foot = project(heel, m.angle);
            write!(
                log,
                ",{:.3},{:.3},{:.3}",
                x + k * (canvas.x + foot.x),
                y + k * (canvas.y - foot.y),
                heel.z
            )?;
        }
        let mark = if edge {
            let mut pixel = [0];
            sim.trail.paint(pointer, 1, &mut pixel);
            let alpha = pixel[0] >> 24;
            let gap = sim.pose.tongue.map_or(-1., |tongue| {
                let tip = project(tongue.b, m.angle);
                (m.x + k * tip.x - pointer.x as f32).hypot(m.y - k * tip.y - pointer.y as f32)
            });
            write!(log, ",{gap:.6},{alpha}")?;
            match i {
                ..=29 => "Покой",
                30..=39 => "Захват",
                40..=59 => "Выделение",
                _ if (0.0..0.01).contains(&gap) && alpha > 0 => "Касание",
                _ => "Пропуск",
            }
        } else {
            cue(name, i)
        };
        writeln!(
            log,
            ",{},{},{},{},\"{mark}\"",
            m.angle,
            sim.eye,
            tick.action.time,
            u8::from(tick.redraw)
        )?;
        for px in &overlay {
            pixels.write_all(&px.to_le_bytes())?;
        }
    }

    log.flush()?;
    pixels.flush()
}
