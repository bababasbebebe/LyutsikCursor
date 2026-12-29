//! Reproducible S01–S04 scene using the production rig and locomotion.
use lyutsik::{
    behavior::space::Change,
    context::{Activity, Rect},
    input::{Input, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter},
    runtime::Runtime,
};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
};

const SCREEN: Screen = Screen {
    left: 0,
    top: 0,
    right: 1024,
    bottom: 440,
    scale: 1.,
};
fn main() -> io::Result<()> {
    let dir = std::path::Path::new("target/space");
    fs::create_dir_all(dir)?;
    let profile = Profile::builtin();
    let model = Model::new(profile.shape);
    let c = Canvas::for_model(&model);
    let mut paint = Painter::new(&profile, c);
    for (name, frames) in [("line", 390), ("strip", 160), ("corner", 430)] {
        let mut sim = Runtime::new(model);
        let mut p = Pointer { x: 490, y: 273 };
        sim.step(0., p, SCREEN, None);
        let (cx, cy) = (sim.motion.x.round() as i32, sim.motion.y.round() as i32);
        let mut log = BufWriter::new(File::create(dir.join(format!("{name}.csv")))?);
        let mut raw = BufWriter::new(File::create(dir.join(format!("{name}.bgra")))?);
        writeln!(log,"t,act,x,y,px,py,L,w,h,f0x,f0y,f1x,f1y,f2x,f2y,f3x,f3y,tx,ty,left,top,right,bottom,mode,mark")?;
        let mut mark = "Остановка";
        let mut arrived = false;
        for i in 0..frames {
            let time = i as f64 / 60.;
            let mut input = Input::default();
            let mut mode = 0;
            let mut patch = Rect::default();
            if i >= 24 {
                if name == "line" {
                    let x = cx + ((i - 24) / 18) * 9;
                    let caret = Rect::new(x, cy - 43, x + 9, cy - 20);
                    input.typing = (i - 24) % 18 == 0;
                    input.caret = input.typing.then_some(caret);
                    patch = Rect::new(x - 122, caret.top, x + 131, caret.bottom);
                    mode = 1;
                } else {
                    patch = if name == "strip" {
                        Rect::new(cx - 60, cy - 115, cx - 30, cy + 4)
                    } else {
                        Rect::new(0, 0, 1024, 440)
                    };
                    mode = 2 + ((i - 24) / 15) % 2;
                    if i == 24 {
                        mark = "Изменения фона 4 Гц";
                    }
                    if i >= 54 && i % 6 == 0 && sim.space.sampling {
                        let mut map = Activity::empty(sim.space.area(&sim.motion, SCREEN));
                        map.mark(patch);
                        sim.space.observe(time, Some(map));
                    }
                    if name == "corner" && i >= 294 {
                        p.x += 1;
                    }
                }
            }
            let tick = sim.tick(time, p, SCREEN, input);
            if let Some(event) = sim.space.change {
                mark = match event {
                    Change::Away if name == "line" => "Отход от строки",
                    Change::Away => "К тихому месту",
                    Change::Corner => "В правый нижний угол",
                    Change::Arrived => {
                        arrived = true;
                        "На месте"
                    }
                    Change::Return => "Возврат к указателю",
                };
                println!("{name} {time:.3}s {event:?}");
            }
            if tick.dance_ready {
                mark = "Серия печати · готовность";
                println!("{name} {time:.3}s ready");
            }
            let m = &sim.motion;
            let goal = sim.space.target().unwrap_or(p);
            paint.draw(&sim.pose, m.angle, sim.eye, 1.);
            let (x, y) = ((m.x - c.x).round(), (m.y - c.y).round());
            write!(
                log,
                "{time:.6},{:?},{x},{y},{},{},{},{},{}",
                tick.action.act, p.x, p.y, m.length, paint.w, paint.h
            )?;
            for j in 0..4 {
                let v = project(sim.pose.paw(j), m.angle);
                write!(log, ",{:.3},{:.3}", x + c.x + v.x, y + c.y - v.y)?;
            }
            writeln!(
                log,
                ",{},{},{},{},{},{},{mode},{mark}",
                goal.x, goal.y, patch.left, patch.top, patch.right, patch.bottom
            )?;
            for px in &paint.pixels {
                raw.write_all(&px.to_le_bytes())?;
            }
        }
        assert!(arrived);
    }
    Ok(())
}
