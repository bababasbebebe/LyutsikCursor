use super::{cats, output, scale, Path, DPI, PAWS, SIZES};
use lyutsik::{
    animation::Act,
    render::{project, Painter, Scaler},
    runtime::Runtime,
};
use std::{
    fs,
    io::{self, Write},
};

fn bgra(writer: &mut impl Write, pixels: &[u32]) -> io::Result<()> {
    for v in pixels {
        writer.write_all(&v.to_le_bytes())?;
    }
    Ok(())
}

pub fn film() -> io::Result<()> {
    fs::create_dir_all("target/gait/film")?;
    let mut pixels = output("film/frames.bgra")?;
    let mut trace = output("film/frames.csv")?;
    write!(trace,"profile,case,frame,t,k,length,left,top,width,height,cx,cy,angle,speed,act,target_x,target_y")?;
    for p in PAWS {
        write!(trace, ",{p}_x,{p}_y,{p}_z,{p}_down")?;
    }
    writeln!(trace)?;
    let k = scale(85, 120);
    for cat in cats() {
        let c = cat.canvas;
        let mut paint = Painter::new(&cat.profile, c);
        // Keep the run-in in the simulation. The recording starts at speed.
        for (name, path, first, end) in [
            ("walk", Path::Walk, 240, 480),
            ("run", Path::Run, 120, 240),
            ("up", Path::Straight(2, false), 150, 660),
            ("jump", Path::Jump, 0, 240),
            ("circle", Path::Circle(1), 360, 720),
            ("eight", Path::Eight, 360, 720),
        ] {
            let mut sim = Runtime::new(cat.model);
            for i in 0..end {
                let t = f64::from(i) / 60.;
                let (p, s) = path.sample(t, cat.length, k);
                let tick = sim.step(t, p, s, None);
                if i < first {
                    continue;
                }
                let m = &sim.motion;
                paint.draw(&sim.pose, m.angle, sim.eye, k);
                let left = (m.x - c.x * k).round();
                let top = (m.y - c.y * k).round();
                let frame = i - first;
                write!(
                    trace,
                    "{},{name},{frame},{:.7},{k},{},{left},{top},{},{},{},{},{},{},{:?},{},{}",
                    cat.name,
                    f64::from(frame) / 60.,
                    cat.length * k,
                    paint.w,
                    paint.h,
                    m.x,
                    m.y,
                    m.angle,
                    m.speed(),
                    tick.action.act,
                    p.x,
                    p.y
                )?;
                for j in 0..4 {
                    let heel = sim.pose.paw(j);
                    let q = project(heel, m.angle);
                    let x = left + (c.x + q.x) * k;
                    let y = top + (c.y - q.y) * k;
                    write!(
                        trace,
                        ",{x},{y},{},{}",
                        (heel.z - cat.base[j]) * k,
                        u8::from(m.gait.feet[j].planted)
                    )?;
                }
                writeln!(trace)?;
                bgra(&mut pixels, &paint.pixels)?;
            }
            println!(
                "{} {name}: {} frames ({} x {})",
                cat.name,
                end - first,
                paint.w,
                paint.h
            );
        }
    }
    pixels.flush()?;
    trace.flush()
}

// Clearance in the actual resized BGRA surface. Include partially transparent
// pixels, the outline and even the shadow.
fn margins(image: &[u32], w: usize, h: usize) -> [usize; 4] {
    let mut borders = [w, h, w, h];
    let opaque = |v: &u32| v >> 24 != 0;
    for (y, row) in image.chunks_exact(w).enumerate() {
        if let Some(x) = row.iter().position(opaque) {
            borders[0] = borders[0].min(x);
            borders[1] = borders[1].min(y);
            borders[2] = borders[2].min(row.iter().rev().position(opaque).unwrap());
            borders[3] = h - 1 - y;
        }
    }
    assert!(
        borders[0] < w && !borders.contains(&0),
        "clipped or empty: {borders:?}"
    );
    borders
}

pub fn bounds() -> io::Result<()> {
    let mut trace = output("checks/bounds.csv")?;
    let mut frames = output("borders.bgra")?;
    writeln!(
        trace,
        "profile,size,dpi,pose,frame,w,h,angle,phase,left,top,right,bottom"
    )?;
    for cat in cats() {
        let mut paint = Painter::new(&cat.profile, cat.canvas);
        let mut scaler = Scaler::default();
        for size in SIZES {
            for dpi in DPI {
                let k = scale(size, dpi);
                let (w, h) = cat.canvas.dimensions(k);
                let mut dst = vec![0; w * h];
                let mut sim = Runtime::new(cat.model);
                let mut nearest = usize::MAX;
                let mut worst = vec![0; w * h];
                let mut cycles = 0;
                let mut previous = 0.;
                for i in 0..=240 {
                    let t = f64::from(i) / 60.;
                    let (p, s) = Path::Run.sample(t, cat.length, k);
                    let tick = sim.step(t, p, s, None);
                    if (1..120).contains(&i) {
                        continue;
                    }
                    let (pose, angle, phase) = if i == 0 {
                        (cat.model.sample(Act::Idle, 0., false), 0., 0.)
                    } else {
                        assert_eq!(tick.action.act, Act::Run);
                        let phase = sim.motion.gait.phase;
                        cycles += usize::from(phase < previous);
                        previous = phase;
                        (sim.pose, sim.motion.angle, phase)
                    };
                    paint.draw(&pose, angle, 1., k);
                    scaler.copy(&paint.pixels, paint.w, paint.h, &mut dst, w, h);
                    let [l, t, r, b] = margins(&dst, w, h);
                    let action = if i == 0 { "neutral" } else { "run" };
                    writeln!(
                        trace,
                        "{},{size},{dpi},{action},{i},{w},{h},{angle},{phase},{l},{t},{r},{b}",
                        cat.name
                    )?;
                    let gap = l.min(t).min(r).min(b);
                    if i == 0 {
                        bgra(&mut frames, &dst)?;
                    } else if gap < nearest {
                        worst.copy_from_slice(&dst);
                        nearest = gap;
                    }
                }
                assert!(cycles >= 4);
                bgra(&mut frames, &worst)?;
                println!(
                    "{} {size}% {dpi} dpi {w}x{h}: run wraps {cycles}, min {nearest}px",
                    cat.name
                );
            }
        }
    }
    frames.flush()?;
    trace.flush()
}
