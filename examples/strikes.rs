//! B04. Feed one button event into the desktop simulation, with no Win32 input.
use lyutsik::{
    animation::Act,
    input::{Button, Clicks, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter},
    runtime::Runtime,
};
use std::{
    env,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::PathBuf,
};

const SCREEN: Screen = Screen {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
    scale: 1.5,
};
const GOAL: Pointer = Pointer { x: 960, y: 540 };

fn main() -> io::Result<()> {
    let dir = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/strikes"));
    fs::create_dir_all(&dir)?;
    let profile = Profile::builtin();
    let model = Model::new(profile.shape);
    let canvas = Canvas::for_model(&model);
    let mut paint = Painter::new(&profile, canvas);
    let mut pixels = BufWriter::with_capacity(1 << 20, File::create(dir.join("frames.bgra"))?);
    let mut trace = BufWriter::new(File::create(dir.join("strikes.csv"))?);
    write!(
        trace,
        "button,frame,ms,act,width,height,left,top,target_x,target_y"
    )?;
    for limb in ["fl", "fr", "hl", "hr"] {
        write!(
            trace,
            ",{limb}_x,{limb}_y,{limb}_z,{limb}_screen_x,{limb}_screen_y"
        )?;
    }
    writeln!(trace)?;
    for (button, expected) in [
        (Button::Left, Act::LeftPaw),
        (Button::Right, Act::RightPaw),
        (Button::Middle, Act::BothPaws),
    ] {
        let mut sim = Runtime::new(model);
        let mut clicks = Clicks::default();
        for frame in -18..54 {
            if frame == 0 {
                clicks.down(button);
            }
            let t = f64::from(frame) / 60.;
            let tick = sim.step(1. + t, GOAL, SCREEN, clicks.take());
            let act = tick.action.act;
            if frame == 0 || tick.action.striking() {
                assert_eq!(act, expected);
            }
            let m = &sim.motion;
            let k = SCREEN.scale;
            paint.draw(&sim.pose, m.angle, sim.eye, k);
            // Same integer origin as the layered window in overlay.rs.
            let left = (m.x - canvas.x * k).round();
            let top = (m.y - canvas.y * k).round();
            write!(
                trace,
                "{button:?},{frame},{:.6},{act:?},{},{},{left},{top},{},{}",
                t * 1000.,
                paint.w,
                paint.h,
                GOAL.x,
                GOAL.y
            )?;
            for limb in 0..4 {
                // Rig::leg emits the main paw bone before the three toes.
                let foot = sim
                    .pose
                    .bones
                    .iter()
                    .find(|b| b.paw == limb && b.id == 7)
                    .expect("missing paw")
                    .a;
                let q = project(foot, m.angle);
                let x = left + (canvas.x + q.x) * k;
                let y = top + (canvas.y - q.y) * k;
                write!(
                    trace,
                    ",{:.5},{:.5},{:.5},{x:.5},{y:.5}",
                    foot.x, foot.y, foot.z
                )?;
            }
            writeln!(trace)?;
            for pixel in &paint.pixels {
                pixels.write_all(&pixel.to_le_bytes())?;
            }
        }
    }
    pixels.flush()?;
    trace.flush()
}
