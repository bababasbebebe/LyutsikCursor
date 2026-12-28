//! Repeatable off-screen captures. No window manager, registry or cursor access.
use lyutsik::{
    animation::Act::*,
    model::Model,
    motion::Motion,
    profile::Profile,
    render::{Canvas, Painter},
};
use std::{
    f32::consts::FRAC_PI_4 as Q,
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn pictures(folder: &Path, p: &Profile) {
    fs::create_dir_all(folder).unwrap();
    let m = Model::new(p.shape);
    let mut paint = Painter::new(p, Canvas::LITE);
    let length = Motion::new(&m).length;
    println!(
        "{} canvas={:?} L={:.3}",
        p.name,
        Canvas::for_model(&m),
        length
    );
    for (size, dpi) in [
        (50, 120),
        (85, 120),
        (150, 120),
        (85, 96),
        (150, 192),
        (150, 288),
    ] {
        println!(
            "size={size} dpi={dpi} L={:.3} px",
            length * (size * dpi) as f32 / 9600.
        );
    }
    for (name, act, t, angle) in [
        ("side", Idle, 0., 0.),
        ("front", Idle, 0., -2. * Q),
        ("sit", Sit, 3.8 * 5. / 22., -Q),
        ("nap", Nap, 1.65, -Q),
        ("reverse", Idle, 0., -4. * Q),
        ("portrait", Sit, 3.8 * 5. / 22., -3. * Q),
    ] {
        let f = m.sample(act, t, name == "reverse" || name == "portrait");
        paint.draw(&f, angle, if act == Nap { 0. } else { 1. }, 1.);
        let mut file =
            BufWriter::new(fs::File::create(folder.join(format!("{name}.bgra"))).unwrap());
        for pixel in &paint.pixels {
            file.write_all(&pixel.to_le_bytes()).unwrap()
        }
    }
}
fn main() {
    pictures(Path::new("target/builtin"), &Profile::builtin());
    pictures(
        Path::new("target/friend"),
        &Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    );
}
