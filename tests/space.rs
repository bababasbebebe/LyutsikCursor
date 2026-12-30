use lyutsik::{
    animation::Act,
    behavior::space::Change,
    context::{Activity, History, Rect, GRID},
    input::{Input, Pointer},
    model::Model,
    motion::Screen,
    profile::Profile,
    runtime::Runtime,
};

const S: Screen = Screen {
    left: -1900,
    top: -600,
    right: 20,
    bottom: 480,
    scale: 1.0625,
};
const P: Pointer = Pointer { x: -940, y: -60 };
fn cat() -> Runtime {
    Runtime::new(Model::new(Profile::builtin().shape))
}
fn root(r: &Runtime) -> Pointer {
    Pointer {
        x: r.motion.x.round() as i32,
        y: r.motion.y.round() as i32,
    }
}
fn input(typing: bool) -> Input {
    Input {
        typing,
        ..Default::default()
    }
}
fn line(p: Pointer) -> Rect {
    Rect::new(p.x, p.y - 40, p.x + 9, p.y - 19)
}
fn flood(r: &mut Runtime, t: f64) {
    let area = r.space.area(&r.motion, S);
    let mut map = Activity::empty(area);
    map.mark(area);
    r.space.observe(t, Some(map));
}

#[test]
fn no_pixels_and_caret_alone() {
    for profile in [
        Profile::builtin(),
        Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
    ] {
        for hz in [30, 60, 120] {
            for k in [0.5, 1.0625, 1.5, 3.] {
                let s = Screen { scale: k, ..S };
                let mut r = Runtime::new(Model::new(profile.shape));
                r.step(0., P, s, None);
                let initial = root(&r);
                let length = r.motion.length * k;
                for i in 1..=hz * 3 {
                    let t = i as f64 / hz as f64;
                    r.space.observe(t, None);
                    r.tick(t, P, s, input(i % hz == 0));
                    assert_eq!(root(&r), initial);
                    assert_eq!(r.space.target(), None);
                }
                let caret = line(initial);
                let mut clear = None;
                let mut arrival = None;
                for i in 0..=hz * 2 {
                    let t = i as f64 / hz as f64;
                    let stamp = t + 3.1;
                    r.space.observe(stamp, None);
                    r.tick(
                        stamp,
                        P,
                        s,
                        Input {
                            caret: Some(caret),
                            ..input(i % hz == 0)
                        },
                    );
                    if i == 0 {
                        assert_eq!(r.space.change, Some(Change::Away));
                    }
                    if r.space.change == Some(Change::Arrived) {
                        arrival = Some(t);
                    }
                    let m = &r.motion;
                    let mut top = f32::INFINITY;
                    let mut bottom = f32::NEG_INFINITY;
                    for bone in &r.pose.bones {
                        for v in [bone.a, bone.b] {
                            let y = m.y - lyutsik::render::project(v, m.angle).y * k;
                            top = top.min(y - v.w * k);
                            bottom = bottom.max(y + v.w * k);
                        }
                    }
                    if bottom < caret.top as f32 || top > caret.bottom as f32 {
                        clear.get_or_insert(t);
                    } else {
                        clear = None;
                    }
                }
                let p = root(&r);
                let d = ((p.x - initial.x) as f32).hypot((p.y - initial.y) as f32) / length;
                println!(
                    "S01 Hz={hz} L={length:.2} distance={d:.3} clear={clear:?} arrival={arrival:?}"
                );
                assert!(d <= 2. && clear.unwrap() <= 2. && arrival.is_some());
            }
        }
    }
}

#[test]
fn repeated_changes_and_nearest_neighbour() {
    let mut r = cat();
    r.step(0., P, S, None);
    let here = root(&r);
    let area = r.space.area(&r.motion, S);
    let mut h = History::default();
    let mut values = [0; GRID * GRID];
    for i in 0..=300 {
        values[GRID * 24 + 24] = if i % 10 < 5 { 0xffffff } else { 0 };
        let now = i as f64 / 10.;
        let map = h.observe(now, area, &values);
        r.space.observe(now, map);
        r.step(now, P, S, None);
        assert!(r.space.target().is_none());
    }
    for i in 301..=304 {
        if i % 2 == 1 {
            for row in 18..25 {
                for col in 20..22 {
                    values[row * GRID + col] ^= 0xff0000;
                }
            }
        }
        let now = i as f64 / 10.;
        let map = h.observe(now, area, &values);
        r.space.observe(now, map);
        r.step(now, P, S, None);
        if i < 303 {
            assert!(r.space.target().is_none());
        }
    }
    let dest = r.space.target().unwrap();
    assert!(dest.x > here.x && dest.y == here.y);
    for i in 1..=7 * 60 {
        let t = 30.4 + i as f64 / 60.;
        let tick = r.step(t, P, S, None);
        assert!(matches!(
            tick.action.act,
            Act::Sit | Act::Nap | Act::Walk | Act::Run
        ));
        if t >= 35. {
            assert_eq!(tick.action.act, Act::Nap);
        }
    }
    println!("S02 nearest right dx={}", dest.x - here.x);
}

#[test]
fn no_corner_on_missing_samples_and_exact_timeout() {
    let mut r = cat();
    r.step(0., P, S, None);
    r.space.layout(Rect::new(-1890, -575, 0, 410));
    for n in 1..=60 {
        let t = n as f64 / 60.;
        flood(&mut r, t);
        r.step(t, P, S, None);
    }
    r.space.observe(1.05, None);
    r.step(1.05, P, S, None);
    for n in 0..=60 {
        let t = 1.1 + n as f64 / 60.;
        flood(&mut r, t);
        r.step(t, P, S, None);
        assert_eq!(r.space.target(), None);
    }
    flood(&mut r, 2.1001);
    r.step(2.1001, P, S, None);
    assert_eq!(r.space.change, Some(Change::Corner));
    r.force_episode(lyutsik::behavior::rest::Episode::Hunt);
    let target = r.space.target().unwrap();
    let mut arrived = None;
    for n in 1..=43 * 60 {
        let t = 2.1001 + n as f64 / 60.;
        flood(&mut r, t);
        let tick = r.step(t, P, S, None);
        assert!(!r.space.sampling);
        if r.space.change == Some(Change::Arrived) {
            arrived = Some(t);
        }
        if let Some(at) = arrived {
            assert_eq!(target, root(&r));
            if t - at < 6. {
                assert_eq!(tick.action.act, Act::Idle);
            }
            if (6.0..7.0).contains(&(t - at)) {
                assert_eq!(tick.action.act, Act::Groom);
            }
            if t - at >= 35. {
                assert_eq!(tick.action.act, Act::Nap);
            }
            if t - at >= 36.1 {
                assert!(!tick.redraw);
            }
        }
    }
    println!("S03 corner={target:?} arrived={arrived:?}");
    assert!(arrived.unwrap() < 8.);
    let p = Pointer { x: P.x + 1, ..P };
    r.step(45.12, p, S, None);
    assert_eq!(r.space.change, Some(Change::Return));
    assert!(r.motion.moving());
    for i in 1..=6 {
        let old = root(&r);
        r.step(45.12 + i as f64 / 60., p, S, None);
        let q = root(&r);
        assert!(
            ((q.x - old.x) as f32).hypot((q.y - old.y) as f32) < r.motion.length * S.scale * 0.15
        );
    }
    assert!(root(&r).x < target.x && root(&r).y < target.y);
}

#[test]
fn typing_survives_trip_but_expires_in_transit() {
    for continuous in [false, true] {
        let mut r = cat();
        r.step(0., P, S, None);
        let mut ready = Vec::new();
        let mut arrived = None;
        for i in 1..=540 {
            let time = i as f64 / 60.;
            let mut state = input(i % 30 == 1 && (continuous || i <= 301));
            if i == 300 {
                state.caret = Some(line(root(&r)));
            }
            let tick = r.tick(time, P, S, state);
            if r.space.change == Some(Change::Arrived) {
                arrived = Some(i);
            }
            if tick.dance_ready {
                ready.push(i);
            }
            assert_eq!(
                tick.action.act == Act::Dance,
                continuous && arrived.is_some()
            );
        }
        let end = arrived.unwrap();
        println!("S04 continuous={continuous} arrival_frame={end} ready={ready:?}");
        assert!(end > 301);
        if continuous {
            assert_eq!(ready, [end]);
        } else {
            assert!(ready.is_empty());
        }
    }
}

#[test]
fn readiness_is_event_driven_and_resettable() {
    for reset in 0..=2 {
        let mut r = cat();
        for ms in [0, 1000, 2000, 3000, 4000, 4999, 5000, 5001] {
            let mut i = input(ms != 5000);
            i.travelled = reset == 1 && ms == 3000;
            i.field_changed = reset == 2 && ms == 3000;
            assert_eq!(
                r.tick(ms as f64 / 1000., P, S, i).dance_ready,
                reset == 0 && ms == 5001
            );
        }
    }
    let mut r = cat();
    for n in 0..=6 {
        assert_eq!(r.tick(n as f64, P, S, input(true)).dance_ready, n == 5);
    }
}

#[test]
fn observation_after_fall_has_priority() {
    let mut r = cat();
    let mut watch = 0;
    for i in 0..=300 {
        let t = i as f64 / 60.;
        let (y, x) = (std::f32::consts::TAU * t as f32 / 0.7).sin_cos();
        let p = Pointer {
            x: P.x + (84. * x) as i32,
            y: P.y + (84. * y) as i32,
        };
        let mut state = input(false);
        if i > 130 {
            state.caret = Some(line(root(&r)));
            flood(&mut r, t);
        }
        if r.tick(t, p, S, state).action.act == Act::Watch {
            watch += 1;
            assert!(!r.space.sampling);
        }
        assert!(r.space.target().is_none());
    }
    assert!(watch > 120);
}
