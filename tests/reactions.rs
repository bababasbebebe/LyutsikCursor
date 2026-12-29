use lyutsik::{
    animation::Act,
    input::{Button, Input, Phase, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter},
    runtime::Runtime,
};
use std::f32::consts::TAU;
const DESK: Screen = Screen {
    left: 0,
    top: 0,
    right: 6400,
    bottom: 4000,
    scale: 1.,
};
const P: Pointer = Pointer { x: 3200, y: 2000 };
fn models() -> [Model; 2] {
    [
        Profile::builtin(),
        Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    ]
    .map(|p| Model::new(p.shape))
}
fn shift(x: f32, y: f32) -> Pointer {
    Pointer {
        x: P.x + x.round() as i32,
        y: P.y + y.round() as i32,
    }
}
fn input(phase: Phase) -> Input {
    Input {
        phase,
        ..Input::default()
    }
}

#[test]
fn grab_eight_directions() {
    let mut worst = 0f32;
    let mut minimum = 1f32;
    let mut runs = 0;
    for model in models() {
        let canvas = Canvas::for_model(&model);
        for k in [0.5, 0.85, 1.0625, 1.5, 3., 4.5] {
            let screen = Screen { scale: k, ..DESK };
            for hz in [30, 60, 120] {
                for dir in 0..8 {
                    let (dy, dx) = (TAU * dir as f32 / 8.).sin_cos();
                    let mut r = Runtime::new(model);
                    let len = r.motion.length * k;
                    r.step(0., P, screen, None);
                    let (mut n, mut ok) = (0, 0);
                    let mut lifted = [false; 2];
                    for i in 1..=2 * hz {
                        let t = i as f32 / hz as f32;
                        let p = shift(dx * len * t, dy * len * t);
                        let a = r.tick(t as f64, p, screen, input(Phase::Grab));
                        assert_eq!(a.action.act, Act::Grab);
                        if t < 0.25 {
                            continue;
                        }
                        let m = &r.motion;
                        let paw = project((r.pose.paw(0) + r.pose.paw(1)) * 0.5, m.angle);
                        let x = (m.x - k * canvas.x).round() + k * (canvas.x + paw.x);
                        let y = (m.y - k * canvas.y).round() + k * (canvas.y - paw.y);
                        let error = (x - p.x as f32).hypot(y - p.y as f32) / len;
                        worst = worst.max(error);
                        n += 1;
                        ok += (error <= 0.12) as u32;
                        assert!(r.pose.bones[0].a.z > r.pose.bones[0].b.z);
                        for (j, up) in lifted.iter_mut().enumerate() {
                            *up |= r.pose.paw(j + 2).z > 6.;
                        }
                    }
                    let ratio = ok as f32 / n as f32;
                    minimum = minimum.min(ratio);
                    assert!(
                        ratio >= 0.9 && lifted == [true, true],
                        "{k} {hz} {dir} {ratio} {lifted:?}"
                    );
                    for i in 1..=8 {
                        r.tick(
                            2. + i as f64 / hz as f64,
                            shift(-2600., 0.),
                            screen,
                            input(Phase::Grab),
                        );
                        for j in 0..2 {
                            let d = r.pose.paw(j) - r.pose.shoulder(j);
                            assert!(d.dot(d).sqrt() < 44.);
                            let mut bones = r.pose.bones.iter().filter(|b| b.paw == j as i32);
                            let thigh = bones.next().unwrap();
                            let lower = bones.next().unwrap();
                            assert_eq!(thigh.b.with_w(0.), lower.a.with_w(0.));
                            assert_eq!(lower.b.with_w(0.), r.pose.paw(j).with_w(0.));
                        }
                    }
                    assert_ne!(
                        r.step(2. + 9. / hz as f64, P, screen, None).action.act,
                        Act::Grab
                    );
                    runs += 1;
                }
            }
        }
    }
    println!("A01 {runs} runs, min ratio {minimum:.4}, max error {worst:.5}L");
}
fn wheel(delta: i16) -> Input {
    let mut i = Input::default();
    i.wheel.push(delta);
    i
}

#[test]
fn digging_support_reversal_and_interrupt() {
    for model in models() {
        for delta in [1, 30, 120, -120, 480] {
            let mut r = Runtime::new(model);
            let mut high = [0f32; 2];
            let mut strokes = vec![];
            let mut end = 0.;
            r.step(0., P, DESK, None);
            for frame in 1..=90 {
                let t = frame as f64 / 120.;
                let action = r
                    .tick(t, P, DESK, wheel(if frame == 1 { delta } else { 0 }))
                    .action;
                if let Act::Dig { right, up } = action.act {
                    if strokes.last() != Some(&right) {
                        strokes.push(right);
                    }
                    assert_eq!(up, delta > 0);
                    let j = usize::from(right);
                    high[j] = high[j].max(r.pose.paw(j).z);
                    for k in 2..4 {
                        assert!((r.pose.paw(k).z - 5.).abs() < 0.001);
                    }
                    end = t;
                }
            }
            assert_eq!(strokes, [false, true]);
            assert!(end <= 0.6 && high.iter().all(|z| *z > 12.));
            println!("A02 delta={delta}, peaks={high:?}, last={end:.4}s");
        }
        let mut r = Runtime::new(model);
        let mut i = wheel(30);
        i.wheel.push(-30);
        assert_eq!(
            r.tick(0., P, DESK, i).action.act,
            Act::Dig {
                right: false,
                up: true
            }
        );
        assert_eq!(
            r.step(0.19, P, DESK, None).action.act,
            Act::Dig {
                right: true,
                up: false
            }
        );
        assert_eq!(
            r.tick(0.2, P, DESK, input(Phase::Grab)).action.act,
            Act::Grab
        );
        assert!(!matches!(
            r.step(0.22, P, DESK, None).action.act,
            Act::Dig { .. }
        ));
    }
}
fn circle(t: f64, period: f64, sign: f32, radius: f32) -> Pointer {
    let a = TAU * (t / period) as f32;
    shift(radius * a.cos(), sign * radius * a.sin())
}

#[test]
fn fatigue_both_turns_and_watch() {
    for model in models() {
        for hz in [30, 60, 120] {
            for sign in [1., -1.] {
                let mut r = Runtime::new(model);
                let l = r.motion.length;
                let mut fall = None;
                let mut watch = None;
                for n in 0..=hz * 3 {
                    let t = n as f64 / hz as f64;
                    let p = circle(t, 0.7, sign, 0.65 * l);
                    let a = r.step(t, p, DESK, None).action;
                    if a.act == Act::Fall {
                        fall.get_or_insert(t);
                    }
                    if a.act == Act::Watch {
                        watch = Some(t);
                        break;
                    }
                }
                let (start, down) = (fall.unwrap(), watch.unwrap());
                assert!(start <= 1.4 && (0.7..=1.5).contains(&(down - start)));
                let origin = (r.motion.x, r.motion.y);
                let torso = |r: &Runtime| {
                    let spine = r.pose.bones[0];
                    let v = project((spine.a + spine.b) * 0.5, r.motion.angle);
                    (r.motion.x + v.x * DESK.scale, r.motion.y - v.y * DESK.scale)
                };
                let centre = torso(&r);
                let mut max_drift = 0f32;
                let mut last = P;
                let mut initial = 0.;
                for n in 1..=5 * hz {
                    let t = down + n as f64 / hz as f64;
                    let p = shift(
                        origin.0 - P.x as f32 + if n <= 2 * hz { -1. } else { 1. } * l,
                        origin.1 - P.y as f32 - 50. + (n % 2) as f32,
                    );
                    let action = r.step(t, p, DESK, None).action;
                    assert_eq!(action.act, Act::Watch);
                    let (x, y) = torso(&r);
                    max_drift = max_drift.max((x - centre.0).hypot(y - centre.1) / l);
                    if n == 2 * hz {
                        assert!(r.pose.gaze.x < -0.8);
                        initial = r.pose.f.y;
                    }
                    if n == 2 * hz + 1 {
                        assert!(r.pose.gaze.x > -0.6);
                        assert!((initial - r.pose.f.y).abs() < 0.01);
                    }
                    if n == 3 * hz {
                        assert!((initial - r.pose.f.y).abs() > 0.25);
                    }
                    last = p;
                }
                assert!(max_drift <= 0.1);
                let end = down + 5.;
                assert_eq!(
                    r.step(end + 0.5999, last, DESK, None).action.act,
                    Act::Watch
                );
                assert_eq!(r.step(end + 0.6, last, DESK, None).action.act, Act::Rise);
                assert_eq!(r.step(end + 1.46, last, DESK, None).action.act, Act::Idle);
                r.step(end + 1.5, shift(600., 0.), DESK, None);
                assert!(r.motion.moving());
                println!("A03–04 {hz}Hz sign {sign} onset {start:.3}, watch +{:.3}, drift {max_drift:.4}L",(down-start));
            }
        }
    }
}

#[test]
fn no_false_tumbles() {
    for mode in 0..6 {
        let mut r = Runtime::new(models()[0]);
        let l = r.motion.length;
        for n in 0..=300 {
            let t = n as f64 / 60.;
            let p = match mode {
                0 => circle(t.min(0.7), 0.7, 1., 0.65 * l),
                1 => circle(t, 2.5, -1., 0.65 * l),
                2 => shift((t as f32 * TAU * 5.).sin() * l, 30. * t as f32),
                3 => shift(100. * if n % 2 == 0 { 1. } else { -1. }, 0.),
                4 => circle(t, 0.7, 1., 0.65 * l),
                _ => circle(t.min(1.4), 0.7, -1., 0.15 * l),
            };
            let a = r
                .tick(
                    t,
                    p,
                    DESK,
                    input(if mode == 4 { Phase::Grab } else { Phase::Free }),
                )
                .action;
            assert!(!matches!(a.act, Act::Fall | Act::Watch), "{mode} {t}");
        }
    }
}
#[test]
fn pet_real_mask_and_misses() {
    for profile in [
        Profile::builtin(),
        Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    ] {
        let model = Model::new(profile.shape);
        let canvas = Canvas::for_model(&model);
        let mut draw = Painter::new(&profile, canvas);
        for scenario in [
            "three",
            "one",
            "shadow",
            "transparent",
            "left",
            "short",
            "slow",
            "clicked",
        ] {
            let mut r = Runtime::new(model);
            r.step(0., P, DESK, None);
            let len = r.motion.length;
            draw.draw(&r.pose, r.motion.angle, r.eye, 1.);
            let x = (r.motion.x - canvas.x).round();
            let y = (r.motion.y - canvas.y).round();
            let w = (len * if scenario == "short" { 0.14 } else { 0.25 }).floor() as usize;
            let matches = |px: u32| match scenario {
                "shadow" => px > 0 && px >> 24 < 57 && px & 0xffffff == 0,
                "transparent" => px == 0,
                _ => px >> 24 == 255,
            };
            let (col, row) = match scenario {
                "shadow" | "transparent" => (0..draw.h)
                    .find_map(|j| {
                        (0..draw.w - w)
                            .find(|i| (0..=w).all(|k| matches(draw.pixels[j * draw.w + i + k])))
                            .map(|i| (i, j))
                    })
                    .expect("test span"),
                _ => (canvas.x as usize - w / 2, canvas.y as usize - 33),
            };
            let mut start = None;
            let mut stop = None;
            let mut anchor = None;
            let duration = if scenario == "slow" { 55 } else { 18 };
            for n in 0..=205 {
                let time = (n + 1) as f64 / 60.;
                let pass = |i: i32| ((n - i * duration) as f32 / duration as f32).clamp(0., 1.);
                let t = if scenario == "one" {
                    pass(0)
                } else {
                    pass(0) - pass(1) + pass(2)
                };
                let i = col + (w as f32 * t).round() as usize;
                assert!(matches(draw.pixels[row * draw.w + i]));
                let p = Pointer {
                    x: x as i32 + i as i32,
                    y: y as i32 + row as i32,
                };
                let mut state = input(if scenario == "left" {
                    Phase::Grab
                } else {
                    Phase::Free
                });
                state.fur = draw.hit(i, row);
                if n == 70 && scenario == "clicked" {
                    state.button = Some(Button::Right);
                }
                let act = r.tick(time, p, DESK, state).action.act;
                if n == 70 && scenario == "clicked" {
                    assert_eq!(act, Act::RightPaw);
                }
                if act == Act::Pet {
                    assert!(stop.is_none());
                    let t = time - *start.get_or_insert(time);
                    let root = (r.motion.x, r.motion.y);
                    assert_eq!(*anchor.get_or_insert(root), root);
                    if (0.25..1.7).contains(&t) {
                        assert!(r.eye < 0.24);
                        assert!(r.pose.paw(0).x > r.pose.shoulder(0).x + 14.);
                        assert!(r.pose.paw(1).x > r.pose.shoulder(1).x + 14.);
                    }
                } else if start.is_some() {
                    stop.get_or_insert(time);
                }
            }
            if scenario == "three" || scenario == "clicked" {
                let elapsed = stop.unwrap() - start.unwrap();
                if scenario == "three" {
                    assert!((1.5..=2.5).contains(&elapsed));
                } else {
                    assert!(elapsed < 1.);
                }
                println!("A05 {scenario} path {w}px x 3, start={start:?}, duration={elapsed:.4}");
            } else {
                assert!(start.is_none(), "{scenario}");
            }
        }
    }
}

#[test]
fn higher_priority_breaks_fall_watch_rise() {
    for (t, expected) in [(1.32, Act::Fall), (2.44, Act::Watch), (2.96, Act::Rise)] {
        let mut r = Runtime::new(models()[0]);
        let l = r.motion.length;
        let mut previous = Act::Idle;
        for n in 0..(60. * t) as usize {
            let q = n as f64 / 60.;
            previous = r
                .step(q, circle(q.min(2.2), 0.7, -1., 0.65 * l), DESK, None)
                .action
                .act;
        }
        assert_eq!(previous, expected);
        assert_eq!(
            r.step(t, P, DESK, Some(Button::Left)).action.act,
            Act::LeftPaw
        );
        assert!(!matches!(
            r.step(t + 0.6, P, DESK, None).action.act,
            Act::Rise | Act::Fall | Act::Watch
        ));
    }
}
