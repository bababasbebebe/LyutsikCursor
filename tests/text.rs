use lyutsik::{
    animation::Act,
    input::{Button, Input, Phase, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    render::{project, Canvas, Painter, GROUND_Y},
    runtime::Runtime,
};
const P: Pointer = Pointer { x: -810, y: -230 };
const S: Screen = Screen {
    left: -1900,
    top: -900,
    right: 300,
    bottom: 750,
    scale: 1.0625,
};
fn profiles() -> [Profile; 2] {
    [
        Profile::builtin(),
        Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    ]
}
fn cat() -> Runtime {
    Runtime::new(Model::new(Profile::builtin().shape))
}
fn key() -> Input {
    Input {
        typing: true,
        ..Default::default()
    }
}

#[test]
fn timer_table_and_resets() {
    for (events, expected) in [
        (vec![0, 1000, 2000, 3000, 4000, 4999], None),
        (vec![0, 1000, 2000, 3000, 4000, 4999, 5000], Some(5000)),
        (vec![0, 1000, 2000, 3000, 4000, 5000], Some(5000)),
        (
            vec![0, 1000, 2001, 3001, 4001, 5001, 6001, 7001],
            Some(7001),
        ),
        (vec![], None),
    ] {
        let mut r = cat();
        let mut started = None;
        for ms in events.iter().copied().chain([9000]) {
            let k = if ms == 9000 { Input::default() } else { key() };
            let tick = r.tick(ms as f64 / 1000., P, S, k);
            if tick.dance_ready {
                assert!(started.replace(ms).is_none());
                assert_eq!(tick.action.act, Act::Dance);
            }
            if started.is_none() {
                assert_ne!(tick.action.act, Act::Dance);
            }
        }
        println!("T03 {events:?} -> {started:?}");
        assert_eq!(started, expected);
    }
    for field in [true, false] {
        let mut r = cat();
        for ms in (0..=8500).step_by(250) {
            let mut k = Input {
                typing: ms % 500 == 0,
                ..Default::default()
            };
            if ms == 2750 {
                k.travelled = !field;
                k.field_changed = field;
            }
            let tick = r.tick(ms as f64 / 1000., P, S, k);
            assert_eq!(tick.dance_ready, ms == 8000);
            assert_eq!(tick.action.act == Act::Dance, ms >= 8000);
        }
        println!("T03 field_change={field} at 2750 -> only 8000");
    }
}
#[test]
fn cycle_contacts_exit_and_priority() {
    for profile in profiles() {
        let model = Model::new(profile.shape);
        for hz in [30, 60, 120] {
            let mut r = Runtime::new(model);
            let mut previous = None;
            let mut seam = 0f32;
            for n in 0..=17 * hz {
                let t = n as f64 / hz as f64;
                let tick = r.tick(
                    t,
                    P,
                    S,
                    Input {
                        typing: n % (hz / 2) == 0,
                        ..Default::default()
                    },
                );
                assert_eq!(tick.dance_ready, n == 5 * hz);
                if t < 5. {
                    continue;
                }
                assert_eq!(tick.action.act, Act::Dance);
                let body = r.pose.bones[0];
                let mid = (body.a + body.b) * 0.5;
                if t >= 5.25 {
                    let expected = (t - 5.25) % 5.4;
                    let delta = (tick.action.time as f64 - expected).abs();
                    assert!(delta.min((5.4 - delta).abs()) < 0.00001);
                    if expected < 0.04 || expected > 5.36 {
                        if let Some(old) = previous {
                            let q: lyutsik::maths::V = mid - old;
                            seam = seam.max(q.dot(q).sqrt() / r.motion.length);
                        }
                    }
                }
                previous = Some(mid);
            }
            println!("T04/05 {hz}Hz seam {seam:.6}L");
            if hz == 60 {
                assert!(seam <= 0.05);
            }
            assert_eq!(r.step(18., P, S, None).action.act, Act::Dance);
            assert_eq!(r.step(18.000001, P, S, None).action.act, Act::Recover);
            assert_eq!(r.step(18.34, P, S, None).action.act, Act::Recover);
            assert!((0..4).all(|j| r.pose.paw(j).z <= 5.01));
        }
        for phase in [0., 0.75, 1.98, 2.25, 2.5, 2.75, 4.25, 5.1] {
            let mut r = Runtime::new(model);
            let end = 5.25 + phase;
            for i in 0..=(end * 60.) as i32 {
                r.tick(
                    i as f64 / 60.,
                    P,
                    S,
                    Input {
                        typing: i % 30 == 0,
                        ..Default::default()
                    },
                );
            }
            let p = Pointer { x: P.x + 1, ..P };
            let before = r.pose;
            let mut support = None;
            for frame in 0..=21 {
                let tick = r.step(end + (frame + 1) as f64 / 60., p, S, None);
                if frame == 0 {
                    assert_eq!(tick.action.act, Act::Recover);
                    assert_eq!(r.pose, before);
                }
                assert_ne!(tick.action.act, Act::Dance);
                if (0..4).all(|i| r.pose.paw(i).z <= 5.01) {
                    support.get_or_insert(frame);
                } else {
                    support = None;
                }
                if frame >= 19 {
                    assert!((0..4).all(|i| r.pose.paw(i).z <= 5.01));
                }
            }
            println!(
                "T04 phase={phase} four_paws_ms={:.2}",
                support.unwrap() as f64 / 0.06
            );
        }
        let mut r = Runtime::new(model);
        for n in 0..=5 {
            r.tick(n as f64, P, S, key());
        }
        assert_eq!(
            r.step(5.3, P, S, Some(Button::Left)).action.act,
            Act::LeftPaw
        );
        assert_ne!(r.step(5.8, P, S, None).action.act, Act::Dance);
    }
}
#[test]
fn trail_is_cleared_on_interruption() {
    for field_changed in [false, true] {
        let mut r = cat();
        for i in 0..30 {
            r.tick(
                i as f64 / 60.,
                Pointer { x: P.x + i, ..P },
                S,
                Input {
                    phase: Phase::Lick,
                    ..Default::default()
                },
            );
        }
        assert!(!r.trail.is_empty());
        r.tick(
            0.5,
            P,
            S,
            Input {
                phase: if field_changed {
                    Phase::Free
                } else {
                    Phase::Cancel
                },
                field_changed,
                ..Default::default()
            },
        );
        assert!(r.trail.is_empty());
        assert!(r.pose.tongue.is_none());
    }
}

#[test]
fn contact_near_screen_edges() {
    let mut support_drift = 0f32;
    let screen = Screen {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
        scale: 1.0625,
    };
    for profile in profiles() {
        let model = Model::new(profile.shape);
        let mut image = Painter::new(&profile, Canvas::for_model(&model));
        for (x, y, dx, dy) in [
            (300, 25, 1, 0),
            (300, 40, 1, 0),
            (300, 55, 1, 0),
            (300, 75, 1, 0),
            (300, 95, 1, 0),
            (300, 115, 1, 0),
            (1200, 40, -1, 0),
            (300, 1065, 1, 0),
            (3, 250, 0, 1),
            (1917, 250, 0, 1),
            (23, 100, 1, 1),
        ] {
            let mut r = Runtime::new(model);
            let mut error = 0f32;
            let mut max_length = 0f32;
            let mut visible = 0;
            let mut min_y = i32::MAX;
            let mut supports = [None; 4];
            let mut drift = 0f32;
            for i in 0..210 {
                let d = (i - 60).max(0) * 3;
                let p = Pointer {
                    x: x + dx * d,
                    y: y + dy * d,
                };
                let phase = match i {
                    ..=29 => Phase::Free,
                    30..=39 => Phase::Grab,
                    _ => Phase::Lick,
                };
                r.tick(
                    i as f64 / 60.,
                    p,
                    screen,
                    Input {
                        phase,
                        ..Default::default()
                    },
                );
                if phase == Phase::Lick {
                    // Measure through the last frame at ground height. The
                    // swing clock can start before the heel leaves the floor.
                    let m = &r.motion;
                    let k = screen.scale;
                    for (j, anchor) in supports.iter_mut().enumerate() {
                        let heel = r.pose.paw(j);
                        if heel.z > 5.0001 {
                            *anchor = None;
                            continue;
                        }
                        let foot = project(heel, m.angle);
                        let x = m.x + k * foot.x;
                        let y = (m.y - k * foot.y) / GROUND_Y;
                        let (ax, ay) = *anchor.get_or_insert((x, y));
                        drift = drift.max((x - ax).hypot(y - ay) / (k * m.length));
                    }
                }
                if i < 60 {
                    continue;
                }
                let m = &r.motion;
                let tongue = r.pose.tongue.unwrap();
                let axis = tongue.b - tongue.a;
                let length = axis.dot(axis).sqrt() + tongue.a.w + tongue.b.w;
                max_length = max_length.max(length / m.length);
                let tip = project(tongue.b, m.angle);
                let offset = (m.x + tip.x * screen.scale - p.x as f32)
                    .hypot(m.y - tip.y * screen.scale - p.y as f32);
                error = error.max(offset / (m.length * screen.scale));
                let mut dot = [0];
                r.trail.paint(p, 1, &mut dot);
                assert_ne!(dot[0], 0, "missing edge contact at {p:?}, frame {i}");
                if i > 60 {
                    assert_eq!(dot[0] >> 24, 112, "not a fresh contact at {p:?}");
                }
                if y <= 55 && i % 10 == 0 {
                    // A geometrically correct tip can be entirely hidden
                    // behind the head. Compare the actual on-screen pixels.
                    let k = screen.scale;
                    let top = (m.y - k * image.canvas.y).round() as i32;
                    image.draw(&r.pose, m.angle, r.eye, k);
                    let first = image.pixels.iter().position(|v| v >> 24 >= 160).unwrap();
                    min_y = min_y.min(top + (first / image.w) as i32);
                    let with = image.pixels.clone();
                    let mut without = r.pose;
                    without.tongue = None;
                    image.draw(&without, m.angle, r.eye, k);
                    let skip = (-top).max(0) as usize * image.w;
                    visible += usize::from(with[skip..] != image.pixels[skip..]);
                }
            }
            println!("T01 edge ({x},{y}) direction ({dx},{dy}) frames=150 error={error:.6}L length={max_length:.6}L support={drift:.6}L");
            support_drift = support_drift.max(drift);
            if y <= 55 {
                println!("T01 top visible tongue {visible}/15 first_y={min_y}");
                assert_eq!(visible, 15);
                assert!(min_y >= 0);
            }
            assert!(error <= 0.05 && max_length <= 0.20);
        }
    }
    assert!(support_drift <= 0.04, "support moved {support_drift:.6}L");
}

#[test]
fn mouth_contacts_path_and_fade() {
    for p in profiles() {
        let model = Model::new(p.shape);
        let mut image = Painter::new(&p, Canvas::for_model(&model));
        for corner in [false, true] {
            for scale in [0.5, 1.0625, 1.5] {
                let mut r = Runtime::new(model);
                let s = Screen { scale, ..S };
                let l = r.motion.length * scale;
                let mut last = P;
                let mut worst = 0f32;
                let mut limit = 0f32;
                let mut seen = 0;
                for i in 0..=180 {
                    let t = i as f64 / 60.;
                    let u = ((i as f32 - 30.) / 150.).max(0.);
                    let (x, y) = if corner {
                        (4. * u.min(0.5), 4. * (u - 0.5).max(0.))
                    } else {
                        (8f32.sqrt() * u, 8f32.sqrt() * u)
                    };
                    last = Pointer {
                        x: P.x + (x * l).round() as i32,
                        y: P.y + (y * l).round() as i32,
                    };
                    let tick = r.tick(
                        t,
                        last,
                        s,
                        Input {
                            phase: if i < 8 { Phase::Grab } else { Phase::Lick },
                            ..Default::default()
                        },
                    );
                    if i < 8 {
                        continue;
                    }
                    assert_eq!(tick.action.act, Act::Lick);
                    let b = r.pose.tongue.unwrap();
                    let d = b.b - b.a;
                    limit = limit.max((d.dot(d).sqrt() + b.a.w + b.b.w) / r.motion.length);
                    let m = &r.motion;
                    let tip = project(b.b, m.angle);
                    let err = (m.x + tip.x * scale - last.x as f32)
                        .hypot(m.y - tip.y * scale - last.y as f32)
                        / l;
                    if i >= 30 {
                        worst = worst.max(err);
                        assert!(!r.trail.is_empty());
                        let mut dot = [0];
                        r.trail.paint(last, 1, &mut dot);
                        assert!(dot[0] != 0, "missing contact {corner} {i} {err}");
                    }
                    if i >= 30 && i % 10 == 0 {
                        image.draw(&r.pose, m.angle, 1., 1.);
                        seen += usize::from(image.pixels.iter().any(|v| {
                            let [blue, g, red, _] = v.to_le_bytes();
                            red >= 239
                                && (113..=168).contains(&g)
                                && blue > g
                                && (136..=173).contains(&blue)
                        }));
                    }
                }
                println!("T01/02 k={scale} corner={corner} max_tip_error={worst:.6}L max_length={limit:.6}L pink_frames={seen}/16");
                assert!(limit <= 0.2 && worst <= 0.05 && seen >= 12);
                let far = Pointer {
                    x: P.x - 600,
                    y: P.y,
                };
                r.tick(
                    3.016,
                    far,
                    s,
                    Input {
                        phase: Phase::Lick,
                        ..Default::default()
                    },
                );
                let mut dot = [0];
                r.trail.paint(far, 1, &mut dot);
                assert_eq!(dot[0], 0);
                let tongue = r.pose.tongue.unwrap();
                let axis = tongue.b - tongue.a;
                assert!(axis.dot(r.pose.f) > 0. && axis.dot(r.pose.u) < 0.);
                assert!(axis.dot(axis).sqrt() < 0.06 * r.motion.length);
                assert!(!r.step(3.033, far, s, None).trail);
                assert!(r.pose.tongue.is_none());
                r.step(3.61, last, s, None);
                assert!(r.trail.is_empty());
            }
        }
    }
}
