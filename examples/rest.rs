//! I01–I06. Replay the production simulation and renderer with a synthetic pointer.
use lyutsik::{
    animation::Act,
    behavior::rest::Episode,
    input::{Button, Pointer},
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
    scale: 1.5,
};
const FPS: i32 = 60;
const START: i32 = 6 * FPS;
const INTERRUPT: i32 = START + 41;
const WAKE: i32 = 47 * FPS;

// Phase cues also select the frames for the contact sheets. The displayed
// action, eye aperture, heel positions and heights come from Runtime.
fn cue(case: &str, frame: i32, act: Act) -> &'static str {
    if case == "sleep" {
        return match frame - 35 * FPS {
            ..=-1 => "Перед сном",
            0..=14 => "Начало сна",
            15..=44 => "Закрывание глаз",
            _ => "Без ввода",
        };
    }
    if case == "wake" {
        return match frame - WAKE {
            ..=-1 => "Более 10 с сна",
            0..=3 => "Одно нажатие ЛКМ",
            4..=8 => "ЛКМ · от 67 мс",
            9..=25 => "ЛКМ · от 150 мс",
            _ => "После нажатия",
        };
    }
    if case == "interrupt" && frame >= INTERRUPT {
        return match frame - INTERRUPT {
            0..=4 => "Сдвиг указателя на 1 пкс",
            5..=8 => "После движения",
            9..=20 => "После сдвига · от 150 мс",
            21..=29 => "После сдвига · от 350 мс",
            _ => "Без нового ввода",
        };
    }
    match (act, frame - START) {
        (Act::Hunt, ..=20) => "Подготовка",
        (Act::Hunt, 21..=32) => "Приседание",
        (Act::Hunt, 33..=36) => "Толчок",
        (Act::Hunt, 37..=44) => "Взлёт",
        (Act::Hunt, 45..=56) => "Прыжок",
        (Act::Hunt, 57..=69) => "Приземление",
        (Act::Hunt, 70..=79) => "Замах",
        (Act::Hunt, 80..=98) => "Удар по цели",
        (Act::Hunt, 99..=119) => "Шаг назад",
        (Act::Hunt, 120..=137) => "Возврат",
        (Act::Hunt, _) => "Посадка",
        (Act::Groom, ..=25) => "Посадка",
        (Act::Groom, 26..=44) => "Сидя",
        (Act::Groom, 45..=59) => "Подъём задней лапы",
        (Act::Groom, 60..=89) => "Наклон",
        (Act::Groom, 90..=104) => "Перед умыванием",
        (Act::Groom, 105..=119) => "Язык · 1",
        (Act::Groom, 120..=134) => "Пауза",
        (Act::Groom, 135..=149) => "Язык · 2",
        (Act::Groom, 150..=164) => "Пауза",
        (Act::Groom, 165..=179) => "Язык · 3",
        (Act::Groom, 180..=200) => "Возврат",
        (Act::Groom, _) => "Опускание лапы",
        (Act::Stretch, ..=29) => "Начало",
        (Act::Stretch, 30..=65) => "Передние лапы вперёд",
        (Act::Stretch, 66..=110) => "Грудь внизу",
        (Act::Stretch, 111..=134) => "Подъём",
        (Act::Stretch, _) => "Посадка",
        (Act::Look, ..=29) => "Посадка",
        (Act::Look, 30..=74) => "Взгляд на зрителя",
        (Act::Look, 75..=113) => "Дыхание",
        (Act::Look, 114..=122) => "Перед морганием",
        (Act::Look, 123..=131) => "Моргание",
        (Act::Look, 132..=218) => "После моргания",
        (Act::Look, _) => "Возврат",
        (Act::Sit, _) => "После эпизода",
        _ => "Указатель неподвижен",
    }
}

fn main() -> io::Result<()> {
    // A named scene lets the low-disk runner encode one recording at a time.
    let scene = std::env::args().nth(1);
    let output = std::env::args_os().nth(2);
    let dir = output
        .as_deref()
        .map_or_else(|| Path::new("target/rest"), Path::new);
    fs::create_dir_all(dir)?;
    let profile = Profile::builtin();
    let model = Model::new(profile.shape);
    let canvas = Canvas::for_model(&model);
    let k = SCREEN.scale;
    let mut paint = Painter::new(&profile, canvas);
    for (name, episode, angle, first, end, expected) in [
        (
            "hunt",
            Episode::Hunt,
            -0.36,
            START - 18,
            START + 198,
            Act::Hunt,
        ),
        (
            "groom",
            Episode::Groom,
            -0.22,
            START - 18,
            START + 258,
            Act::Groom,
        ),
        (
            "stretch",
            Episode::Stretch,
            -0.28,
            START - 18,
            START + 210,
            Act::Stretch,
        ),
        (
            "look",
            Episode::Look,
            -0.62,
            START - 18,
            START + 270,
            Act::Look,
        ),
        (
            "interrupt",
            Episode::Hunt,
            -0.36,
            START - 9,
            INTERRUPT + 60,
            Act::Land,
        ),
        (
            "sleep",
            Episode::Look,
            -0.48,
            35 * FPS - 24,
            37 * FPS,
            Act::Nap,
        ),
        (
            "wake",
            Episode::Look,
            -0.48,
            WAKE - 24,
            WAKE + 54,
            Act::LeftPaw,
        ),
    ] {
        if scene.as_deref().is_some_and(|s| s != name) {
            continue;
        }
        let mut sim = Runtime::new(model);
        sim.motion.angle = angle;
        sim.force_episode(episode);
        let mut pointer = Pointer { x: 960, y: 540 };
        let mut log = BufWriter::new(File::create(dir.join(format!("{name}.csv")))?);
        let mut pixels =
            BufWriter::with_capacity(1 << 20, File::create(dir.join(format!("{name}.bgra")))?);
        writeln!(log, "t,act,x,y,px,py,L,w,h,f0x,f0y,f0z,f1x,f1y,f1z,f2x,f2y,f2z,f3x,f3y,f3z,angle,eye,elapsed,redraw,mark")?;
        let mut found = false;
        let mut last = None;
        for i in 0..end {
            let t = f64::from(i) / f64::from(FPS);
            if name == "interrupt" && i == INTERRUPT {
                pointer.x += 1;
            }
            let button = (name == "wake" && i == WAKE).then_some(Button::Left);
            let tick = sim.step(t, pointer, SCREEN, button);
            if i < first {
                continue;
            }
            let act = tick.action.act;
            if last != Some(act) {
                println!("{name} {t:.3} {act:?}");
                last = Some(act);
            }
            found |= act == expected;
            let m = &sim.motion;
            // Repeat the last displayed image while the overlay is asleep.
            if tick.redraw || i == first {
                paint.draw(&sim.pose, m.angle, sim.eye, k);
            }
            let (x, y) = ((m.x - k * canvas.x).round(), (m.y - k * canvas.y).round());
            write!(
                log,
                "{t:.6},{act:?},{x},{y},{},{},{},{},{}",
                pointer.x,
                pointer.y,
                k * m.length,
                paint.w,
                paint.h
            )?;
            let mut contacts = 0;
            for j in 0..4 {
                let heel = sim.pose.paw(j);
                let foot = project(heel, m.angle);
                // In the standing rig the centre of the heel is at Z = 5.
                contacts += usize::from(heel.z <= 5.5);
                write!(
                    log,
                    ",{:.3},{:.3},{:.3}",
                    x + k * (canvas.x + foot.x),
                    y + k * (canvas.y - foot.y),
                    heel.z
                )?;
            }
            let mark = cue(name, i, act);
            writeln!(
                log,
                ",{},{},{},{},\"{mark} · Опор {contacts}/4\"",
                m.angle,
                sim.eye,
                tick.action.time,
                u8::from(tick.redraw)
            )?;
            for px in &paint.pixels {
                pixels.write_all(&px.to_le_bytes())?;
            }
        }
        log.flush()?;
        pixels.flush()?;
        assert!(found, "{name}: missing {expected:?}");
    }
    Ok(())
}
