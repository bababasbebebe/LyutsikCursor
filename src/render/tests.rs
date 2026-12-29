use super::*;
use crate::{
    motion::Motion,
    profile::{Marking, Pattern},
};
use std::f32::consts::{FRAC_PI_4 as Q, PI};

fn friend() -> Profile {
    Profile::parse(include_bytes!("../../profiles/friend.example.json")).unwrap()
}
fn picture(p: &Profile, angle: f32) -> (Frame, Painter) {
    let frame = Model::new(p.shape).sample(Act::Idle, 0., angle.cos() < 0.);
    let mut paint = Painter::new(p, Canvas::LITE);
    paint.draw(&frame, angle, 1., 1.);
    (frame, paint)
}

#[test]
fn friend_uses_geometry_and_its_own_palette() {
    let p = friend();
    let builtin = Profile::builtin();
    let m = Model::new(p.shape);
    let b = Model::new(builtin.shape);
    let base = b.sample(Act::Idle, 0., false);
    let f = m.sample(Act::Idle, 0., false);
    let span = |a: &Frame| a.bones[0].b.x - a.bones[0].a.x;
    let ratio = span(&f) / span(&base);
    assert!((ratio - 0.84).abs() < 0.0001);
    assert!((f.bones[0].a.w / base.bones[0].a.w - 0.78).abs() < 0.0001);
    for foot in [35, 41, 47, 53] {
        assert!((f.bones[foot].a.w / base.bones[foot].a.w - 0.78).abs() < 0.0001);
    }
    assert!(Motion::new(&m).length < Motion::new(&b).length);
    println!(
        "B05 torso {:.4}, girth {:.4}, paws {:.4}, L {:.2} vs {:.2}",
        ratio,
        f.bones[0].a.w / base.bones[0].a.w,
        f.bones[35].a.w / base.bones[35].a.w,
        Motion::new(&m).length,
        Motion::new(&b).length
    );
    let mut changed = p.clone();
    changed.name = builtin.name;
    changed.coat.secondary = [0, 255, 255];
    assert_eq!(p.coat.pattern, Pattern::Solid);
    for angle in [0., -Q, -PI / 2., -3. * Q, PI] {
        let (_, img) = picture(&p, angle);
        let (_, other) = picture(&changed, angle);
        assert_eq!(
            img.pixels, other.pixels,
            "name and spare stripe colour must not affect solid"
        );
        let mut tabby = p.clone();
        tabby.coat.pattern = Pattern::Tabby;
        let mut alternate = tabby.clone();
        alternate.coat.secondary = changed.coat.secondary;
        let (_, stripes) = picture(&tabby, angle);
        let (_, recoloured) = picture(&alternate, angle);
        assert_ne!(
            stripes.pixels, recoloured.pixels,
            "the stripe sensitivity test needs a positive control"
        );
    }
    assert_eq!(p.coat.eyes, [133, 172, 98]);
    let mut other = p.clone();
    other.coat.eyes = [255, 0, 255];
    let (frame, a) = picture(&p, -PI / 2.);
    let (_, b) = picture(&other, -PI / 2.);
    let mut iris = 0;
    for (i, (px, q)) in a.pixels.iter().zip(&b.pixels).enumerate() {
        if px != q {
            let z =
                a.raster.blocks[(i / a.w) * a.raster.stride + (i % a.w) / 4].sample(i % a.w % 4);
            assert!(matches!(frame.bones[z.bone].id, 2 | 12));
            let [blue, green, red, _] = px.to_le_bytes();
            if green > red && green > blue {
                iris += 1
            }
        }
    }
    assert!(iris > 0);
    println!("B05 solid unchanged at five angles; green iris pixels {iris}");
}

#[test]
fn markings_follow_the_anatomical_part_across_views() {
    use Marking::*;
    let p = friend();
    assert_eq!(p.markings, [Chest, FrontLeft, FrontRight, TailTip]);
    let mut plain = p.clone();
    plain.markings.clear();
    for marking in [
        Chest, Blaze, FrontLeft, FrontRight, HindLeft, HindRight, TailTip,
    ] {
        let mut marked = plain.clone();
        marked.markings.push(marking);
        let mut total = 0;
        for angle in [0., -Q, -2. * Q, -3. * Q, -PI, PI / 2.] {
            let (f, baseline) = picture(&plain, angle);
            let (_, test) = picture(&marked, angle);
            for (i, (&u, &v)) in baseline.pixels.iter().zip(&test.pixels).enumerate() {
                if u == v {
                    continue;
                }
                let x = i % test.w;
                let y = i / test.w;
                let z = test.raster.blocks[y * test.raster.stride + x / 4].sample(x % 4);
                let bone = f.bones[z.bone];
                let region = match marking {
                    Chest => matches!(bone.id, 0 | 1),
                    Blaze => matches!(bone.id, 2 | 12),
                    FrontLeft => bone.paw == 0,
                    FrontRight => bone.paw == 1,
                    HindLeft => bone.paw == 2,
                    HindRight => bone.paw == 3,
                    TailTip => bone.id == 9 && bone.t1 >= 0.78,
                };
                assert!(region, "{marking:?} on {bone:?} at {angle}");
                assert_eq!(u >> 24, v >> 24);
                total += 1;
            }
        }
        println!("B05 {marking:?} changed pixels over six views {total}");
        assert!(total > 0, "{marking:?} never visible");
    }
}

#[test]
fn extreme_shapes_have_clear_borders_and_premultiplied_colour() {
    use Act::*;
    for json in [
        r#"{"version":1,"shape":{"length":0.7,"girth":0.65,"head":0.8,"ears":0.7,"tail":0.65,"fluff":0.4,"paws":0.65,"eyes":0.8}}"#,
        r#"{"version":1,"shape":{"length":1.15,"girth":1.15,"head":1.25,"ears":1.35,"tail":1.25,"fluff":1.2,"paws":1.2,"eyes":1.2}}"#,
    ] {
        let p = Profile::parse(json.as_bytes()).unwrap();
        let m = Model::new(p.shape);
        let mut img = Painter::new(&p, Canvas::for_model(&m));
        for (act, t) in [
            (Idle, 0.),
            (Run, 0.12),
            (Sit, 2.),
            (Nap, 1.65),
            (Hunt, 0.75),
            (Groom, 1.75),
            (Stretch, 1.15),
            (Look, 2.),
            (BothPaws, 0.065),
            (Grab, 0.2),
            (
                Dig {
                    right: true,
                    up: false,
                },
                0.55,
            ),
            (Fall, 0.42),
            (Watch, 3.),
            (Rise, 0.41),
            (Pet, 1.),
            (LeftPaw, 0.165),
            (RightPaw, 0.165),
        ] {
            for angle in [0., PI, -2. * Q, 2. * Q, -Q, -3. * Q] {
                let frame = m.sample(act, t, angle.cos() < 0.);
                for scale in [0.5, 1.6] {
                    img.draw(&frame, angle, 1., scale);
                    let mut visible = false;
                    let mut translucent = false;
                    for (i, &colour) in img.pixels.iter().enumerate() {
                        let x = i % img.w;
                        let y = i / img.w;
                        if x == 0 || x == img.w - 1 || y == 0 || y == img.h - 1 {
                            assert_eq!(
                                colour, 0,
                                "clipped {act:?} x{x} y{y} angle {angle} scale {scale}"
                            );
                        }
                        if colour == 0 {
                            continue;
                        }
                        let [b, g, r, a] = colour.to_le_bytes();
                        assert!(b <= a && g <= a && r <= a);
                        assert_eq!(img.hit(x, y), a >= 160);
                        visible |= a == 255;
                        translucent |= a < 60;
                    }
                    assert!(visible && translucent && !img.hit(img.w, img.h));
                }
            }
        }
    }
}
