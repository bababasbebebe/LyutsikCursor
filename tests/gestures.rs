use lyutsik::{
    input::{Button, Gesture, Input, Phase::*, Pointer, Selection::*},
    model::Model,
    motion::Screen,
    profile::Profile,
    runtime::Runtime,
};
const P: Pointer = Pointer { x: -200, y: 100 };
const Q: Pointer = Pointer { x: -201, ..P };
const S: Screen = Screen {
    left: -1600,
    right: 0,
    top: 0,
    bottom: 900,
    scale: 0.85,
};

#[test]
fn d08_clock() {
    for confirmed in [true, false] {
        let mut g = Gesture::default();
        let mut trace = vec![];
        for ms in [0, 20, 180, 270, 330, 400] {
            let prev = g.phase();
            match ms {
                0 => assert!(g.press(P)),
                20 => g.motion(Q),
                180 if confirmed => g.observe(g.ticket(), Changed),
                270 if confirmed => g.observe(g.ticket(), Empty),
                330 => g.end(false),
                400 => g.observe(g.ticket(), Changed),
                _ => (),
            }
            if g.phase() != prev {
                trace.push((ms, g.phase()));
            }
        }
        println!("D08 {trace:?} +400ms {:?}", g.phase());
        assert_eq!(
            trace,
            if confirmed {
                vec![
                    (0, Pressed),
                    (20, Grab),
                    (180, Lick),
                    (270, Grab),
                    (330, Free),
                ]
            } else {
                vec![(0, Pressed), (20, Grab), (330, Free)]
            }
        );
    }
}
#[test]
fn d04_d05_d06_sources_and_invalidations() {
    for cancel in [false, true] {
        let mut g = Gesture::default();
        assert!(g.press(P));
        g.observe(g.ticket(), Unchanged);
        g.motion(Q);
        g.motion(P);
        assert_eq!(g.phase(), Grab);
        g.observe(g.ticket(), Changed);
        for observation in [Unknown, Unchanged] {
            g.observe(g.ticket(), observation);
            assert_eq!(g.phase(), Lick);
        }
        for loss in [Lost, Password] {
            let old = g.ticket();
            g.observe(old, loss);
            g.observe(old, Changed);
            assert_eq!(g.phase(), Grab);
            g.observe(g.ticket(), Changed);
            assert_eq!(g.phase(), Lick);
        }
        let old = g.ticket();
        g.end(cancel);
        g.motion(Q);
        g.observe(old, Changed);
        assert_eq!(g.phase(), if cancel { Cancel } else { Free });
        if cancel {
            assert!(!g.press(P));
            g.end(false);
        }
        assert!(g.press(Q));
        g.observe(old, Changed);
        g.motion(P);
        assert_eq!(g.phase(), Grab);
        g.end(false);
        assert!(g.press(P));
        g.observe(g.ticket(), Changed);
        assert_eq!(g.phase(), Pressed);
        g.motion(Q);
        assert_eq!(g.phase(), Lick);
    }
}
#[test]
fn d01_d02_d03_hold_pause_resume() {
    let mut r = Runtime::new(Model::new(Profile::builtin().shape));
    let mut g = Gesture::default();
    assert!(g.press(P));
    for n in 0..=2400 {
        assert!(!g.press(P));
        g.motion(P);
        let t = r.tick(
            n as f64 / 60.,
            P,
            S,
            Input {
                phase: g.phase(),
                button: (n == 0).then_some(Button::Left),
                ..Input::default()
            },
        );
        assert_eq!(t.phase, Pressed);
        assert_eq!(t.action.striking(), n < 26);
        assert!(!t.action.sleeping());
    }
    let mut p = P;
    for n in 1..=240 {
        let stopped = (61..=180).contains(&n);
        if !stopped {
            p.x -= if n == 1 { 1 } else { 5 };
        }
        g.motion(p);
        let t = r.tick(
            40. + n as f64 / 60.,
            p,
            S,
            Input {
                phase: g.phase(),
                button: Some(Button::Middle),
                typing: true,
                interrupted: false,
                ..Input::default()
            },
        );
        assert_eq!(t.phase, Grab);
        assert_eq!(t.front_pair, Some(p));
        assert!(!t.action.striking() && !t.trail && t.action.idle == 0.);
        if stopped || n == 60 || n == 235 {
            assert_eq!(t.rear_steps, !stopped);
        }
    }
    g.observe(g.ticket(), Changed);
    assert!(
        r.tick(
            44.1,
            p,
            S,
            Input {
                phase: g.phase(),
                ..Input::default()
            }
        )
        .trail
    );
    assert!(!r.step(44.2, p, S, None).trail);
}
