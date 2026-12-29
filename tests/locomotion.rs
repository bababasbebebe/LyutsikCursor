//! Fast regressions independent of the CSV and movie tools.
use lyutsik::{
    animation::Act,
    input::{Button, Pointer},
    model::Model,
    motion::{angle_difference, Screen},
    profile::Profile,
    render::{project, GROUND_Y},
    runtime::Runtime,
};
use std::f32::consts::{FRAC_PI_2, PI};

const DESK: Screen = Screen {
    left: 0,
    top: 0,
    right: 3840,
    bottom: 2160,
    scale: 1.,
};
fn models() -> [Model; 2] {
    [
        Profile::builtin(),
        Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    ]
    .map(|p| Model::new(p.shape))
}

#[test]
fn faces_away_on_stop_seat_and_single_pixel_wake() {
    for model in models() {
        let mut sim = Runtime::new(model);
        let mut p = Pointer { x: 1000, y: 1140 };
        for i in 0..=210 {
            p.y = 1140 - i.min(140) * 3;
            sim.step(f64::from(i) / 60., p, DESK, None);
        }
        let bearing = sim.motion.angle;
        assert!(angle_difference(bearing, FRAC_PI_2).abs().to_degrees() < 1.);
        assert!(!sim.motion.moving());
        sim.force_episode(lyutsik::behavior::rest::Episode::Groom);
        for (t, act) in [
            (5., Act::Idle),
            (10., Act::Groom),
            (13., Act::Sit),
            (39., Act::Nap),
        ] {
            assert_eq!(sim.step(t, p, DESK, None).action.act, act);
            assert_eq!(sim.motion.angle, bearing);
        }
        p.x += 1;
        let wake = sim.step(39.1, p, DESK, None);
        assert!(wake.redraw && wake.action.idle == 0.);
        for i in 1..60 {
            sim.step(39.1 + f64::from(i) / 60., p, DESK, None);
            assert_eq!(sim.motion.angle, bearing);
        }
    }
}

#[test]
fn turn_uses_short_arc_and_does_not_skip_the_pivot() {
    assert!((angle_difference(-PI + 0.01, PI - 0.01) - 0.02).abs() < 0.00001);
    for model in models() {
        let mut sim = Runtime::new(model);
        let mut p = Pointer { x: 620, y: 800 };
        for i in 0..=240 {
            p.x = 620 + 5 * i.min(150);
            sim.step(f64::from(i) / 60., p, DESK, None);
        }
        let before = sim.motion.angle;
        let mut high = [false; 4];
        let mut footfalls = [0; 4];
        let mut last = [true; 4];
        for i in 1..=240 {
            let prev = (sim.motion.x, sim.motion.y, sim.motion.angle);
            p.x = if i <= 60 { 1970 } else { 1370 };
            sim.step(4. + f64::from(i) / 60., p, DESK, None);
            let m = &sim.motion;
            let turn = angle_difference(m.angle, prev.2).abs();
            let ds = (m.x - prev.0).hypot((m.y - prev.1) / GROUND_Y) / m.length;
            assert!(turn.to_degrees() <= 25. && ds <= 0.15);
            for (j, f) in m.gait.feet.iter().enumerate() {
                if turn > 0.04 && !f.planted && sim.pose.paw(j).z > 6. {
                    high[j] = true;
                }
                if i > 60 && f.planted && !last[j] {
                    footfalls[j] += 1;
                }
                last[j] = f.planted;
            }
        }
        assert!(
            angle_difference(sim.motion.angle, before)
                .abs()
                .to_degrees()
                > 179.
        );
        assert!(high.iter().all(|v| *v) && footfalls.iter().all(|n| *n > 0));
        assert!(!sim.motion.gait.active);
    }
}

#[test]
fn planted_pad_and_toes_hold_on_bends_after_blending() {
    for model in models() {
        let mut sim = Runtime::new(model);
        let mut lock = [None::<[(f32, f32); 2]>; 4];
        let mut n = [0; 4];
        for i in 0..=720 {
            let q = (i as f32) * PI / 180.;
            let p = Pointer {
                x: 1600 + (175. * q.cos()) as i32,
                y: 850 - (128. * q.sin()) as i32,
            };
            sim.step(f64::from(i) / 60., p, DESK, None);
            let m = &sim.motion;
            for (j, f) in m.gait.feet.iter().enumerate() {
                if !f.planted {
                    lock[j] = None;
                    continue;
                }
                let toe = sim
                    .pose
                    .bones
                    .iter()
                    .filter(|b| b.paw == j as i32 && b.id == 7)
                    .nth(2)
                    .unwrap()
                    .b;
                let tips = [sim.pose.paw(j), toe].map(|v| {
                    let u = project(v, m.angle);
                    (m.x + u.x, m.y - u.y)
                });
                if let Some(first) = lock[j] {
                    for ((x, y), (x0, y0)) in tips.into_iter().zip(first) {
                        assert!((x - x0).hypot(y - y0) < 0.04 * m.length);
                    }
                } else {
                    lock[j] = Some(tips);
                    n[j] += 1;
                }
            }
        }
        assert!(n.into_iter().all(|v| v > 12));
    }
}

#[test]
fn one_stream_across_negative_coordinates_and_dpi() {
    for model in models() {
        let mut sims = [30, 60, 120].map(|_| Runtime::new(model));
        for i in 0..=720 {
            let p = Pointer {
                x: ((i / 4) * 9 - 810),
                y: 400,
            };
            let screen = if p.x < 0 {
                Screen {
                    left: -1600,
                    right: 0,
                    top: -600,
                    scale: 0.85,
                    ..DESK
                }
            } else {
                Screen {
                    scale: 1.275,
                    ..DESK
                }
            };
            for (sim, period) in sims.iter_mut().zip([4, 2, 1]) {
                if i % period != 0 {
                    continue;
                }
                let a = sim.step(f64::from(i) / 120., p, screen, None).action;
                assert!(matches!(a.act, Act::Idle | Act::Walk | Act::Run));
                if p.x == 0 {
                    assert!(sim.motion.gait.active && sim.motion.x < 0.);
                }
            }
            if i % 4 == 0 {
                let root = &sims[0].motion;
                for sim in &sims[1..] {
                    let m = &sim.motion;
                    assert!((m.x - root.x).hypot(m.y - root.y) < 0.1 * m.length * screen.scale);
                    assert_eq!(
                        m.gait.feet.map(|f| f.planted),
                        root.gait.feet.map(|f| f.planted)
                    );
                }
            }
        }
    }
}

#[test]
fn stationary_dpi_change_preserves_rest_and_redraws_sleep_once() {
    let p = Pointer { x: 1540, y: 820 };
    for model in models() {
        let mut sim = Runtime::new(model);
        sim.step(0., p, DESK, None);
        let start = (sim.motion.x, sim.motion.y, sim.motion.angle);
        sim.force_episode(lyutsik::behavior::rest::Episode::Groom);
        for (t, k, act) in [
            (7., 1.5, Act::Groom),
            (11., 1.275, Act::Sit),
            (37., 1.5, Act::Nap),
            (39., 0.85, Act::Nap),
        ] {
            let tick = sim.step(t, p, Screen { scale: k, ..DESK }, None);
            assert!(tick.redraw);
            assert_eq!(tick.action.act, act);
            assert_eq!((sim.motion.x, sim.motion.y, sim.motion.angle), start);
            assert!(!sim.motion.moving() && !sim.motion.gait.active);
        }
        let s = Screen {
            scale: 0.85,
            ..DESK
        };
        assert!(!sim.step(39.25, p, s, None).redraw);
        let next = sim.step(39.5, Pointer { x: p.x + 8, ..p }, s, None);
        assert!(next.redraw && next.action.idle == 0.);
    }
}

#[test]
fn large_jump_stays_bounded_after_pause_and_click_has_priority() {
    let mut sim = Runtime::new(models()[0]);
    let start = Pointer { x: 200, y: 500 };
    let p = Pointer { x: 3700, y: 1800 };
    sim.step(0., start, DESK, None);
    sim.step(37., start, DESK, None);
    let at = (sim.motion.x, sim.motion.y);
    assert!(!sim.step(47., start, DESK, None).redraw);
    let wake = sim.step(180., p, DESK, None);
    let m = &sim.motion;
    assert!(wake.redraw && wake.action.act == Act::Walk);
    assert!((m.x - at.0).hypot((m.y - at.1) / GROUND_Y) < m.length * 0.15);
    let hit = sim.step(180.25, p, DESK, Some(Button::Left));
    assert_eq!(hit.action.act, Act::LeftPaw);
    assert_eq!(sim.step(180.5, p, DESK, None).action.act, Act::LeftPaw);
    assert!(!sim.step(180.75, p, DESK, None).action.striking());
}
