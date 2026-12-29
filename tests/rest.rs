use lyutsik::{
    animation::Act,
    behavior::rest::Episode,
    input::{Button, Input, Phase, Pointer, Wheel},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter},
    runtime::Runtime,
};
use std::f32::consts::PI;

const S: Screen = Screen {
    left: -1920,
    top: -600,
    right: 0,
    bottom: 480,
    scale: 1.0625,
};
const P: Pointer = Pointer { x: -960, y: -60 };
const CASES: [(Episode, Act, f64); 4] = [
    (Episode::Groom, Act::Groom, 3.8),
    (Episode::Hunt, Act::Hunt, 2.8),
    (Episode::Stretch, Act::Stretch, 3.),
    (Episode::Look, Act::Look, 4.),
];
fn profiles() -> [Profile; 2] {
    [
        Profile::builtin(),
        Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    ]
}
fn cat(e: Episode) -> Runtime {
    let mut r = Runtime::new(Model::new(Profile::builtin().shape));
    r.force_episode(e);
    r.step(0., P, S, None);
    r
}

#[test]
fn one_episode_per_interval_then_seat_then_static_sleep() {
    let mut r = Runtime::new(Model::new(Profile::builtin().shape));
    r.step(0., P, S, None);
    for k in 0..8 {
        let start = 50. * k as f64;
        let (_, act, d) = CASES[k % 4];
        if k != 0 {
            let click = r.step(start, P, S, Some(Button::Left));
            assert_eq!(click.action.act, Act::LeftPaw);
            assert!(click.redraw);
            assert_eq!(r.step(start + 0.4251, P, S, None).action.act, Act::Idle);
        }
        for (t, a) in [
            (5.99999999, Act::Idle),
            (6., act),
            (6. + d - 0.001, act),
            (6. + d, Act::Sit),
            (34.99999999, Act::Sit),
            (35., Act::Nap),
            (36., Act::Nap),
        ] {
            let tick = r.step(start + t, P, S, None);
            assert_eq!(tick.action.act, a, "{t} cycle {k}");
        }
        assert_eq!(r.eye, 0.);
        for n in 1..=125 {
            let tick = r.step(start + 36. + n as f64 / 12.5, P, S, None);
            assert!(!tick.redraw && !r.space.sampling);
            assert!(tick.period <= 0.025);
        }
    }
    let mut back = cat(Episode::Look);
    back.motion.angle = PI * 0.5;
    assert_ne!(back.step(6., P, S, None).action.act, Act::Look);
    println!("I01 8 intervals, 4 distinct in sequence twice, sleep 35 s, 1000 stationary ticks");
}

#[test]
fn typing_prevents_hunting() {
    let mut r = cat(Episode::Hunt);
    for i in 0..=540 {
        let t = i as f64 / 60.;
        let typed = i % 30 == 0;
        let tick = r.tick(
            t,
            P,
            S,
            Input {
                typing: typed,
                caret: typed.then_some(lyutsik::context::Rect::new(
                    P.x,
                    P.y - 40,
                    P.x + 8,
                    P.y - 20,
                )),
                ..Default::default()
            },
        );
        assert_ne!(tick.action.act, Act::Hunt);
    }
    assert!(r.space.target().is_some());
    assert_ne!(r.step(15., P, S, None).action.act, Act::Hunt);
}

#[test]
fn contacts_and_posture() {
    for p in profiles() {
        let m = Model::new(p.shape);
        for hz in [30, 60, 120] {
            let h = hz as f64;
            for angle in [-0.22, -PI + 0.22, -PI * 0.5] {
                for (e, act, d) in CASES {
                    let mut r = Runtime::new(m);
                    r.motion.angle = angle;
                    r.force_episode(e);
                    r.step(0., P, S, None);
                    let home = (r.motion.x, r.motion.y);
                    let (mut air, mut swings, mut licks, mut blinks, mut seen) = (0, 0, 0, 0, 0);
                    let (mut licking, mut closed, mut raised) = (false, false, false);
                    let mut min = 1000f32;
                    let mut max = 0f32;
                    let mut hit = 1000f32;
                    let standing = r.pose;
                    let support = m.sample(Act::Sit, 0., angle.cos() < 0.);
                    let near = usize::from(angle.cos() >= 0.);
                    for i in 0..(d * h).round() as i32 {
                        let time = i as f64 / h;
                        let tick = r.step(6. + time, P, S, None);
                        assert_eq!(tick.action.act, act, "{angle} {time}");
                        assert!(!tick.trail && !tick.action.striking());
                        assert!((r.motion.angle - angle).abs() < 0.00001);
                        let f = &r.pose;
                        match e {
                            Episode::Hunt => {
                                if (0.53..0.6).contains(&time) {
                                    assert!(
                                        (0..2).all(|j| f.paw(j).z > 9.)
                                            && (2..4).all(|j| f.paw(j).z == 5.)
                                    );
                                }
                                if time == 0.4 {
                                    assert!(f.shoulder(0).z < standing.shoulder(0).z - 9.);
                                }
                                if (0..4).all(|j| f.paw(j).z > 5.5) {
                                    air += 1;
                                }
                                if time == 0.9 {
                                    assert!((0..4).all(|j| f.paw(j).z < 5.01));
                                }
                                if (1.0..1.64).contains(&time) {
                                    let up = f.paw(near).z > 8.;
                                    swings += i32::from(up && !raised);
                                    raised = up;
                                    if (1.34..1.39).contains(&time) {
                                        let q = project(f.paw(near), angle) * S.scale;
                                        hit = hit.min(
                                            (q.x + r.motion.x - P.x as f32)
                                                .hypot(r.motion.y - q.y - P.y as f32)
                                                / (S.scale * r.motion.length),
                                        );
                                    }
                                }
                            }
                            Episode::Groom => {
                                if time >= 0.45 {
                                    for j in [0, 1, 3 - near] {
                                        let v = f.paw(j) - support.paw(j);
                                        assert!(v.dot(v) < 0.0001);
                                    }
                                }
                                if (1.0..3.2).contains(&time) {
                                    assert!(f.paw(near + 2).z > f.bones[0].a.z + 25.);
                                }
                                if time >= 3.7 {
                                    assert_eq!(f.paw(near + 2).z, 5.);
                                }
                                if let Some(b) = f.tongue {
                                    assert!(f.f.x < 0. && f.f.z < 0. && b.b.x < b.a.x);
                                }
                                licks += i32::from(f.tongue.is_some() && !licking);
                                licking = f.tongue.is_some();
                            }
                            Episode::Stretch => {
                                if (1.1..1.85).contains(&time) {
                                    for j in 0..2 {
                                        assert!(f.paw(j).x > standing.paw(j).x + 15.);
                                    }
                                    assert!(f.shoulder(0).z < standing.shoulder(0).z - 12.);
                                    assert!(f.shoulder(2).z >= standing.shoulder(2).z);
                                }
                            }
                            Episode::Look => {
                                blinks += i32::from(!closed && r.eye < 0.2);
                                closed = r.eye < 0.2;
                                if (0.5..3.65).contains(&time) {
                                    let face = project(f.f, angle);
                                    assert!(face.z > 0.999 && face.x.abs() < 0.001);
                                    min = min.min(f.shoulder(0).z);
                                    max = max.max(f.shoulder(0).z);
                                    seen += 1;
                                }
                            }
                        }
                    }
                    match e {
                        Episode::Hunt => {
                            assert!(air > hz / 4 && hit < 0.12);
                            assert_eq!(swings, 1);
                        }
                        Episode::Groom => assert_eq!(licks, 3),
                        Episode::Look => {
                            assert_eq!(blinks, 1);
                            assert!(seen >= 3 * hz && max - min > 0.8);
                        }
                        _ => {}
                    }
                    assert_eq!((r.motion.x, r.motion.y), home);
                    assert_eq!(r.step(6. + d, P, S, None).action.act, Act::Sit);
                    if e == Episode::Hunt {
                        println!("I02 {hz}Hz {angle:.3} {air} frames airborne, {swings} swing, hit {hit:.6}L");
                    }
                }
            }
        }
    }
    println!("I02..I05 72 episodes, 2 profiles x 3 rates x 3 headings x 4, stationary support, three licks, one blink");
}

#[test]
fn visible_tongue() {
    for p in profiles() {
        let m = Model::new(p.shape);
        let mut paint = Painter::new(&p, Canvas::for_model(&m));
        for angle in [-0.22f32, -PI + 0.22, -PI / 4., -3. * PI / 4.] {
            for t in [1.75, 2.25, 2.75] {
                let f = m.sample(Act::Groom, t, angle.cos() < 0.);
                paint.draw(&f, angle, 1., 1.);
                let pink = paint
                    .pixels
                    .iter()
                    .filter(|v| {
                        let [b, g, r, _] = v.to_le_bytes();
                        r >= 239 && (113..=168).contains(&g) && b > g && (136..=173).contains(&b)
                    })
                    .count();
                assert!(pink >= 8, "{angle} t={t} pink={pink}");
            }
        }
    }
}

#[test]
fn interrupted_actions_and_wake() {
    let mut wheel = Wheel::default();
    wheel.push(120);
    for (e, act, d) in CASES {
        for t in [0.02, d / 2., d - 0.02] {
            for event in [
                Input {
                    travelled: true,
                    ..Default::default()
                },
                Input {
                    typing: true,
                    ..Default::default()
                },
                Input {
                    button: Some(Button::Left),
                    ..Default::default()
                },
                Input {
                    wheel,
                    ..Default::default()
                },
            ] {
                let mut r = cat(e);
                assert_eq!(r.step(6., P, S, None).action.act, act);
                assert_eq!(r.step(6. + t - 0.01, P, S, None).action.act, act);
                let next = r.tick(6. + t, P, S, event);
                assert!(next.redraw && next.action.idle == 0.);
                assert_ne!(next.action.act, act);
                for i in 1..=300 {
                    assert_ne!(r.step(6. + t + i as f64 / 60., P, S, None).action.act, act);
                }
            }
        }
    }
    for event in [
        Input {
            button: Some(Button::Left),
            ..Default::default()
        },
        Input {
            phase: Phase::Grab,
            ..Default::default()
        },
        Input {
            wheel,
            ..Default::default()
        },
        Input {
            travelled: true,
            ..Default::default()
        },
    ] {
        for offset in [0.601, 0.68, 0.75, 0.88] {
            let mut r = cat(Episode::Hunt);
            r.step(6., P, S, None);
            let start = 6. + offset;
            assert_eq!(r.tick(start, P, S, event).action.act, Act::Land);
            let mut down = None;
            let mut strikes = 0;
            let mut last = Act::Land;
            for i in 1..60 {
                let t = i as f64 / 30.;
                let tick = r.step(start + t, P, S, None);
                assert_ne!(tick.action.act, Act::Hunt);
                if tick.action.act != Act::Land && down.is_none() {
                    assert!(r.pose.paw(2).z < 5.1 && r.pose.paw(3).z < 5.1);
                    down = Some(t);
                }
                if tick.action.striking() && last != tick.action.act {
                    strikes += 1;
                }
                last = tick.action.act;
            }
            assert!(down.unwrap() <= 0.35);
            assert_eq!(strikes, i32::from(event.button.is_some()));
        }
    }
    println!("I06 48 interruptions at start/middle/end, 16 in flight at 30Hz, no replay");
}
