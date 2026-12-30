//! One 5.4 s dance. The rig starts upright, facing the viewer. During
//! the windmill its spine traces a cone and the body rolls around it.
use crate::{
    animation::Pose,
    maths::{ease, V},
    model::{Frame, Model},
};
use std::f32::consts::{FRAC_PI_2, TAU};

fn pulse(t: f32, start: f32, peak: f32, end: f32) -> f32 {
    ease((t - start) / (peak - start)) * ease((end - t) / (end - peak))
}

pub(crate) fn pose(model: &Model, t: f32, angle: f32) -> Frame {
    let t = t.rem_euclid(5.4);
    let beat = t * TAU / 0.45;
    let kick = ease((t - 0.44) / 0.24) * ease((1.17 - t) / 0.29);
    let steps = [pulse(t, 1.4, 1.56, 1.73), pulse(t, 1.15, 1.3, 1.46)];
    let lean = pulse(t, 1.73, 1.98, 2.18);
    let open = ease((t - 1.89) / 0.24) * ease((5.19 - t) / 0.23);
    let low = ease((t - 1.99) / 0.23) * ease((5.16 - t) / 0.24);
    let (side, back) = (TAU * (t - 2.25)).sin_cos();
    let spring = (1. - low) * (1. - kick * 0.6) * beat.sin();
    let shift = -12. * kick + 6. * (steps[1] - steps[0]) + 6. * lean;

    let mut p = Pose::rest();
    p.hip = V::xyz(0., shift, 37. + 3. * spring);
    p.chest = p.hip + V::xyz(0., -5. * kick, 36. + 2. * spring - 5. * low * back);
    // Tuck the chin on the back of the roll and extend the neck as the
    // chest opens, clearing the line of sight over the belly.
    p.head = p.chest
        + V::xyz(
            7. + (10. - 6. * back) * low,
            -3. * kick,
            24. + (3. - 8. * back) * low,
        );
    p.pitch = 0.41 - (0.97 - 0.22 * back) * low + 0.08 * spring;
    p.yaw = 0.22 * kick - 0.35 * side * low;
    p.roll = -0.09 * spring + 0.18 * kick + 0.4 * low * side;
    p.ear_back = 0.4 * low + 0.12 * (1. - (beat - 0.5).cos());
    p.tail_base = V::xyz(-14., 0., -5.);
    p.tail_up = -0.47 + low * 0.45;
    p.tail_side = -1.35 + 0.25 * (beat * 0.5 - 0.8).sin() + 1.6 * low;
    p.tail_side_curl = 0.25 - 0.36 * low;
    p.tail_curl = 0.085;
    // Keep the delayed tip wave periodic over the loop as well.
    let mut f = model.rig(p, beat * 0.25 / 3.2);
    let chest = f.bones[0].b.with_w(0.);
    let hip = f.bones[0].a.with_w(0.);
    let paws = model.shape.paws;
    for (i, sign) in [1., -1.].into_iter().enumerate() {
        let folded = V::xyz(26. * model.shape.girth, -8. * sign, -3. + 6. * sign);
        // The arm nearest the floor bends to catch the next roll.
        let brace = (sign * side).max(0.) * low;
        let spread = V::xyz(
            12. + 8. * back,
            sign * (47. - 14. * brace),
            6. - 16. * brace,
        );
        let wrist = chest + folded.mix(spread, open);
        f.place_paw(i, wrist, sign * (2. * open - 1.42), paws);
        let elbow = chest
            + V::xyz(14., sign * 20., -10. + sign * 4.)
                .mix(spread * 0.6 - V::xyz(6., 0., 5.), open);
        for b in f.bones.iter_mut().filter(|b| b.paw == i as i32) {
            match b.id {
                3 => b.b = elbow.with_w(b.b.w),
                4 => b.a = elbow.with_w(b.a.w),
                _ => {}
            }
        }

        let lift = if i == 0 { kick + lean * 0.75 } else { 0. };
        let planted = V::xyz(
            3. + steps[i] * 14.,
            sign * (15. + 35. * lift),
            7. + 28. * lift + 14. * steps[i],
        );
        let extend = (-sign * side).max(0.);
        let sweep = hip
            + V::xyz(
                6. + sign * 11.,
                sign * (26. + 8. * extend),
                -24. - 21. * extend + 8. * brace,
            );
        f.place_paw(
            2 + i,
            planted.mix(sweep, low),
            sign * (lift + 0.62 * low),
            paws,
        );
    }

    // Local X faces the audience. Conjugate the tilt by the spin phase:
    // the spine sweeps around Z while the shoulders turn from back to front.
    // At zero tilt the phase cancels exactly, including during recovery.
    let (sn, cs) = (low * (1.52 + 0.31 * back)).sin_cos();
    let (sl, cl) = (0.44 * lean).sin_cos();
    let (s, c) = (-FRAC_PI_2 - angle).sin_cos();
    let rotate = |v: V| {
        let y = v.y * cl - v.z * sl;
        let z = v.y * sl + v.z * cl;
        let radial = back * v.x + side * y;
        let delta = (cs - 1.) * radial + sn * z;
        let x = v.x + back * delta;
        let y = y + side * delta;
        V::new(c * x - s * y, s * x + c * y, cs * z - sn * radial, v.w)
    };
    let pivot = hip.mix(chest, low * 0.5);
    let origin = rotate(pivot);
    let point = |v: V| rotate(v) - origin;
    let mut floor = f32::INFINITY;
    for b in &mut f.bones {
        b.a = point(b.a);
        b.b = point(b.b);
        b.up = rotate(b.up);
        if b.id != 9 {
            floor = floor.min(b.a.z - b.a.w).min(b.b.z - b.b.w);
        }
    }
    // Transfer support through the shoulder and hip, letting the loose tail
    // trail along the ground without levering the entire animal upwards.
    let offset = V::xyz(-s * shift, c * shift, -floor);
    for b in &mut f.bones {
        b.a += offset;
        b.b += offset;
        if b.id == 9 {
            b.a.z = b.a.z.max(5.);
            b.b.z = b.b.z.max(5.);
        }
    }
    f.head = point(f.head) + offset;
    f.nose = point(f.nose) + offset;
    f.tail_base = point(f.tail_base) + offset;
    f.tail_base.z = f.tail_base.z.max(5.);
    f.f = rotate(f.f);
    f.u = rotate(f.u);
    f.l = rotate(f.l);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{profile::Profile, render::project};

    #[test]
    fn dance_closes_and_faces_viewer_on_every_turn() {
        for profile in [
            Profile::builtin(),
            Profile::parse(include_bytes!("../profiles/friend.example.json")).unwrap(),
        ] {
            let m = Model::new(profile.shape);
            for angle in [0., FRAC_PI_2, -2.35] {
                let at = |t| pose(&m, t, angle);
                let view = |v| project(v, angle);
                assert_eq!(at(0.), at(5.4));
                assert!(view(at(0.).paw(0)).x < view(at(0.).paw(1)).x);
                assert!(view(at(0.8).paw(2)).x > view(at(0.).paw(2)).x + 25.);
                for start in [2., 3., 4.] {
                    let back = at(start + 0.25);
                    assert!(view(back.f).z < -0.5);
                    assert!(view(back.bones.last().unwrap().b).y > view(back.tail_base).y + 22.);
                    let side = at(start + 0.5);
                    assert!(view(side.paw(3)).x < view(side.bones[0].a).x - 40.);
                    let front = at(start + 0.75);
                    assert!(view(front.f).z > 0.95);
                    assert!(view(front.paw(0)).x - view(front.paw(1)).x > 80.);
                }
            }
        }
    }
}
