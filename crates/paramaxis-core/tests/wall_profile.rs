//! Walls cut to outlines of their own.

mod common;

use common::*;
use paramaxis_core::*;

fn at(points: &[(f64, f64)]) -> Boundary {
    let points = points.iter().map(|(x, y)| Point2::new(*x, *y));
    vec![points.collect::<Vec<_>>()].into()
}

/// Up to 4500 in the middle of a wall 5 m long and 3 m high.
fn gable() -> Boundary {
    at(&[
        (0.0, 0.0),
        (5000.0, 0.0),
        (5000.0, 3000.0),
        (2500.0, 4500.0),
        (0.0, 3000.0),
    ])
}

fn shaped(outline: Boundary) -> (Project, ElementId) {
    let mut p = project();
    let wall = p.wall_to_l2();
    p.doc
        .transact("Edit Profile", |t| t.set_wall_profile(wall, Some(outline)))
        .unwrap();
    (p, wall)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.5, "{a} is not {b}");
}

/// Both ways of working a wall out, which have to agree.
fn shape(p: &Project, wall: ElementId) -> WallShape {
    let shape = p.doc.wall_shape(wall).unwrap();
    assert_eq!(shape, p.doc.wall_shapes()[&wall]);
    shape
}

#[test]
fn gables_go_up_with_the_top_of_their_wall() {
    let (mut p, wall) = shaped(gable());
    let built = shape(&p, wall);
    near(built.area(), 5000.0 * 3000.0 + 2500.0 * 1500.0);
    near(built.highest(), 4500.0);
    near(built.top_at(1250.0), 3750.0);
    // There is wall at 4 m, but only as far out as the slope.
    let cut = built.outlines_at(4000.0);
    assert_eq!(cut.len(), 1);
    let across = cut[0].iter().map(|q| q.x);
    near(across.clone().fold(f64::MAX, f64::min), 1666.67);
    near(across.fold(f64::MIN, f64::max), 3333.33);
    let l2 = p.l2;
    p.doc
        .transact("Raise", |t| {
            t.set_parameter(l2, BuiltIn::Elevation, Value::Length(3500.0))
        })
        .unwrap();
    near(shape(&p, wall).highest(), 5000.0);
    near(shape(&p, wall).foot_at(2500.0), 0.0);
    // A window can be as high as there is wall.
    let window = |p: &mut Project, along: f64| {
        p.doc.transact("Window", |t| {
            let windows = t.load_family("Window", Category::Windows)?;
            let type_id = t.create_type(windows, "900")?;
            t.set_parameter(type_id, BuiltIn::Width, Value::Length(900.0))?;
            t.set_parameter(type_id, BuiltIn::Height, Value::Length(900.0))?;
            t.place_opening(&OpeningPlacement {
                type_id,
                host: wall,
                level: t.level_of(wall).unwrap(),
                along,
                sill: 4000.0,
                opens_out: false,
                hinge_far: false,
            })
        })
    };
    assert!(window(&mut p, 700.0).is_err());
    window(&mut p, 2500.0).unwrap();
    p.doc
        .transact("Reset", |t| t.set_wall_profile(wall, None))
        .unwrap_err();
    p.doc.undo(1);
    p.doc
        .transact("Reset", |t| t.set_wall_profile(wall, None))
        .unwrap();
    assert!(!p.doc.has_wall_profile(wall));
    near(shape(&p, wall).area(), 5000.0 * 3500.0);
}

#[test]
fn steps_and_notches_are_cut() {
    // A step in the top, and an arch under it.
    let mut outline = at(&[
        (0.0, 0.0),
        (1000.0, 0.0),
        (3000.0, 0.0),
        (5000.0, -500.0),
        (5000.0, 2000.0),
        (4000.0, 2000.0),
        (4000.0, 3000.0),
        (0.0, 3000.0),
    ]);
    outline.bulges = vec![vec![0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
    let (p, wall) = shaped(outline.clone());
    let built = shape(&p, wall);
    let arch = std::f64::consts::PI * 1000.0 * 1000.0 / 2.0;
    let whole = 5000.0 * 3000.0 - 1000.0 * 1000.0 + 2000.0 * 500.0 / 2.0;
    assert!((built.area() / (whole - arch) - 1.0).abs() < 2e-3);
    near(built.top_at(4500.0), 2000.0);
    near(built.top_at(3500.0), 3000.0);
    near(built.lowest(), -500.0);
    assert!(built.foot_at(2000.0) > 990.0);
    // Two lengths of wall at 500, either side of the arch.
    assert_eq!(built.outlines_at(500.0).len(), 2);
    // It is there to change again as it was drawn, curves and all.
    assert_eq!(p.doc.wall_profile(wall).unwrap(), outline);
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.wall_profile(wall).unwrap(), outline);
}

#[test]
fn profiles_stay_put_as_ends_move() {
    let (mut p, wall) = shaped(gable());
    let mut to = |x1, x2| {
        let line = line(x1, 0.0, x2, 0.0);
        p.doc
            .transact("Move End", |t| t.set_wall_line(wall, line))
            .unwrap();
        (shape(&p, wall), p.doc.wall_profile(wall).unwrap())
    };
    // Shorter at the start, and longer at the end, where it goes on level.
    let (built, outline) = to(1000.0, 7000.0);
    near(built.top_at(1500.0), 4500.0);
    near(built.top_at(0.0), 3600.0);
    near(built.top_at(5000.0), 3000.0);
    let corners = [
        (0.0, 0.0),
        (6000.0, 0.0),
        (6000.0, 3000.0),
        (4000.0, 3000.0),
        (1500.0, 4500.0),
        (0.0, 3600.0),
    ];
    assert_eq!(outline.loops[0].len(), corners.len(), "{outline:?}");
    for (x, y) in corners {
        let mut off = outline.loops[0].iter().map(|q| (q.x - x).hypot(q.y - y));
        assert!(off.any(|o| o < 0.5), "{outline:?}");
    }
    // What was cut off comes back.
    let (built, outline) = to(0.0, 5000.0);
    near(built.area(), 5000.0 * 3000.0 + 2500.0 * 1500.0);
    assert_eq!(outline, gable());

    // Each half keeps its own side of it.
    let rest = p
        .doc
        .transact("Split", |t| t.split_wall(wall, Point2::new(2500.0, 0.0)))
        .unwrap();
    for (id, tops) in [(wall, [3000.0, 4500.0]), (rest, [4500.0, 3000.0])] {
        let built = shape(&p, id);
        near(built.top_at(0.0), tops[0]);
        near(built.top_at(2500.0), tops[1]);
    }
    // Moved and turned round, it is the same shape.
    let ids = [wall].into();
    p.doc
        .transact("Mirror", |t| {
            t.transform(&ids, &Transform::mirror(line(0.0, 900.0, 900.0, 0.0))?)
        })
        .unwrap();
    near(shape(&p, wall).top_at(2500.0), 4500.0);
}

#[test]
fn profiles_that_cannot_be_built_are_refused() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let mut try_it = |outline: Boundary| {
        let made = p
            .doc
            .transact("Edit Profile", |t| t.set_wall_profile(wall, Some(outline)));
        made.unwrap_err().to_string()
    };
    let overhang = at(&[
        (0.0, 0.0),
        (3000.0, 0.0),
        (3000.0, 1500.0),
        (2000.0, 1500.0),
        (2000.0, 2000.0),
        (5000.0, 2000.0),
        (5000.0, 3000.0),
        (0.0, 3000.0),
    ]);
    assert!(try_it(overhang).contains("overhang"));
    let short = at(&[(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)]);
    assert!(try_it(short).contains("one end of the wall to the other"));
    let mut holed = gable();
    holed.loops.push(vec![
        Point2::new(1000.0, 1000.0),
        Point2::new(2000.0, 1000.0),
        Point2::new(2000.0, 2000.0),
    ]);
    assert!(try_it(holed).contains("put an opening in it"));
    // Nor can it lean afterwards.
    let (mut p, wall) = shaped(gable());
    assert!(p.set(wall, BuiltIn::Slant, Value::Angle(0.2)).is_err());
}
