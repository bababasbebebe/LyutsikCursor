//! M01–M05. Use the same runtime and final bone coordinates as the desktop.
#[path = "gait/images.rs"]
mod images;
#[path = "gait/paths.rs"]
mod paths;

use lyutsik::{
    animation::Act,
    model::Model,
    profile::Profile,
    render::{project, Canvas, GROUND_Y},
    runtime::Runtime,
};
use paths::Path;
use std::{
    env,
    fs::{self, File},
    io::{self, BufWriter, Write},
};

const PAWS: [&str; 4] = ["fl", "fr", "hl", "hr"];
const SIZES: [u32; 3] = [50, 85, 150];
const DPI: [u32; 2] = [96, 120];

struct Cat {
    name: &'static str,
    profile: Profile,
    model: Model,
    canvas: Canvas,
    length: f32,
    base: [f32; 4],
}

fn cats() -> [Cat; 2] {
    [
        ("lyutsik", Profile::builtin()),
        (
            "friend",
            Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
        ),
    ]
    .map(|(name, profile)| {
        let model = Model::new(profile.shape);
        let canvas = Canvas::for_model(&model);
        let neutral = model.sample(Act::Idle, 0., false);
        let nose = project(neutral.nose, 0.);
        let tail = project(neutral.tail_base, 0.);
        let length = (nose.x - tail.x).hypot(nose.y - tail.y);
        assert!((Runtime::new(model).motion.length - length).abs() < 0.0001);
        let base = std::array::from_fn(|i| neutral.paw(i).z);
        Cat {
            name,
            profile,
            model,
            canvas,
            length,
            base,
        }
    })
}

fn scale(size: u32, dpi: u32) -> f32 {
    size as f32 * 0.01 * (dpi as f32 / 96.)
}

fn output(path: &str) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::with_capacity(
        1 << 18,
        File::create(format!("target/gait/{path}"))?,
    ))
}

fn traces() -> io::Result<()> {
    use Path::*;
    let mut index = output("index.csv")?;
    let mut data = output("trace.csv")?;
    writeln!(index, "profile,size,dpi,length,case,hz,input_hz,count")?;
    write!(
        data,
        "t,px,py,screen,k,x,y,dx,dy,angle,speed,omega,phase,active,act"
    )?;
    for limb in PAWS {
        for field in ["x", "y", "z", "toe_x", "toe_y", "down"] {
            write!(data, ",{limb}_{field}")?;
        }
    }
    writeln!(data)?;
    let mut rows = 0;
    for cat in cats() {
        for size in SIZES {
            for dpi in DPI {
                let k = scale(size, dpi);
                let lines = (0..8).flat_map(|i| [Straight(i, false), Straight(i, true)]);
                let paths = [
                    Walk,
                    Run,
                    Jump,
                    Circle(1),
                    Circle(-1),
                    Eight,
                    Seam(false),
                    Seam(true),
                ];
                for path in lines.chain(paths) {
                    // Same 30 Hz event stream at all three cadences. Also
                    // sample the continuous curve at the display cadence.
                    for (hz, input) in [(60, 60), (30, 30), (60, 30), (120, 30), (120, 120)] {
                        if matches!(path, Straight(..)) && (hz != 60 || input != 60) {
                            continue;
                        }
                        let count = hz * path.duration() + 1;
                        writeln!(
                            index,
                            "{},{size},{dpi},{:.7},{},{hz},{input},{count}",
                            cat.name,
                            cat.length * k,
                            path.name()
                        )?;
                        let mut sim = Runtime::new(cat.model);
                        for i in 0..count {
                            let t = f64::from(i) / f64::from(hz);
                            let time = f64::from(i * input / hz) / f64::from(input);
                            let (p, s) = path.sample(time, cat.length, k);
                            let tick = sim.step(t, p, s, None);
                            let m = &sim.motion;
                            let (sn, cs) = m.angle.sin_cos();
                            let k = s.scale;
                            let x0 = m.x - cat.canvas.x * k;
                            let y0 = m.y - cat.canvas.y * k;
                            let act = match tick.action.act {
                                Act::Idle => 0,
                                Act::Walk => 1,
                                Act::Run => 2,
                                Act::Sit => 3,
                                Act::Hunt | Act::Groom | Act::Stretch | Act::Look => 4,
                                other => panic!("Unexpected action {other:?}"),
                            };
                            // Ground axes and exact translation error of the integer HWND origin.
                            write!(
                                data,
                                "{t:.7},{},{},{},{k},{},{},{},{},{},{},{},{},{},{act}",
                                p.x,
                                p.y,
                                s.left,
                                m.x,
                                -m.y / GROUND_Y,
                                x0.round() - x0,
                                y0.round() - y0,
                                m.angle,
                                m.speed(),
                                m.turn_rate(),
                                m.gait.phase,
                                u8::from(m.gait.active)
                            )?;
                            for j in 0..4 {
                                let heel = sim.pose.paw(j);
                                let toe = sim
                                    .pose
                                    .bones
                                    .iter()
                                    .filter(|b| b.id == 7 && b.paw == j as i32)
                                    .nth(2)
                                    .unwrap()
                                    .b;
                                write!(
                                    data,
                                    ",{},{},{},{},{},{}",
                                    m.x + (heel.x * cs - heel.y * sn) * k,
                                    -m.y / GROUND_Y + (heel.x * sn + heel.y * cs) * k,
                                    (heel.z - cat.base[j]) * k,
                                    m.x + (toe.x * cs - toe.y * sn) * k,
                                    -m.y / GROUND_Y + (toe.x * sn + toe.y * cs) * k,
                                    u8::from(m.gait.feet[j].planted)
                                )?;
                            }
                            writeln!(data)?;
                        }
                        rows += count;
                    }
                }
            }
        }
        println!(
            "{} L(100%,96dpi)={:.6}, paw z={:?}",
            cat.name, cat.length, cat.base
        );
    }
    println!("{rows} ticks, ground axis factor {GROUND_Y}");
    index.flush()?;
    data.flush()
}

fn main() -> io::Result<()> {
    fs::create_dir_all("target/gait/checks")?;
    match env::args().nth(1).as_deref() {
        None | Some("--trace") => traces(),
        Some("--bounds") => images::bounds(),
        Some("--film") => images::film(),
        _ => panic!("Expected --trace, --bounds or --film"),
    }
}
