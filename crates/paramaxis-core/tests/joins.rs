//! Wall joins.

mod common;
use common::*;
use paramaxis_core::*;

/// Walls 200 mm thick and 3 m high, unless a height is given.
fn walls(p: &mut Project, lines: &[(f64, f64, f64, f64)]) -> Vec<ElementId> {
    let tall = |&(a, b, c, d): &(f64, f64, f64, f64)| (a, b, c, d, 3000.0);
    let lines: Vec<_> = lines.iter().map(tall).collect();
    walls_with_heights(p, &lines)
}

fn walls_with_heights(p: &mut Project, lines: &[(f64, f64, f64, f64, f64)]) -> Vec<ElementId> {
    lines
        .iter()
        .map(|&(a, b, c, d, h)| {
            let mut placement = p.placement(WallExtent::Up(h));
            placement.line = line(a, b, c, d);
            p.wall(&placement)
        })
        .collect()
}

fn outline(p: &Project, id: ElementId) -> Vec<(f64, f64)> {
    let shape = p.doc.wall_shape(id).unwrap();
    // `+ 0.0` turns negative zero into zero.
    let round = |v: f64| (v * 1000.0).round() / 1000.0 + 0.0;
    let points = shape.outline().into_iter();
    points.map(|q| (round(q.x), round(q.y))).collect()
}

/// Plan area covered by all walls together, if none overlap.
fn total_area(p: &Project) -> f64 {
    p.doc
        .wall_shapes()
        .values()
        .map(|s| s.volume() / 3000.0)
        .sum()
}

#[test]
fn a_lone_wall_keeps_square_ends() {
    let mut p = project();
    let wall = walls(&mut p, &[(0.0, 0.0, 5000.0, 0.0)])[0];
    assert_eq!(
        outline(&p, wall),
        [
            (0.0, 100.0),
            (5000.0, 100.0),
            (5000.0, -100.0),
            (0.0, -100.0)
        ]
    );
    assert_eq!(p.doc.wall_shape(wall).unwrap().joined(), [false, false]);
}

#[test]
fn corners_are_mitred() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[(0.0, 0.0, 5000.0, 0.0), (5000.0, 0.0, 5000.0, 3000.0)],
    );
    assert_eq!(
        outline(&p, w[0]),
        [
            (0.0, 100.0),
            (4900.0, 100.0),
            (5100.0, -100.0),
            (0.0, -100.0)
        ]
    );
    assert_eq!(
        outline(&p, w[1]),
        [
            (4900.0, 100.0),
            (4900.0, 3000.0),
            (5100.0, 3000.0),
            (5100.0, -100.0)
        ]
    );
    assert_eq!(p.doc.wall_shape(w[0]).unwrap().joined(), [false, true]);
    // A mitre takes as much from one face as it adds to the other.
    assert_eq!(p.value(w[0], BuiltIn::Area), Value::Area(15_000_000.0));
    assert_eq!(
        p.value(w[0], BuiltIn::Volume),
        Value::Volume(3_000_000_000.0)
    );
}

#[test]
fn a_room_encloses_exactly_its_footprint() {
    // Whichever way each wall was drawn, or flipped, the ring is the same.
    for flip in [false, true] {
        let mut p = project();
        let w = walls(
            &mut p,
            &[
                (0.0, 0.0, 5000.0, 0.0),
                (5000.0, 4000.0, 5000.0, 0.0),
                (5000.0, 4000.0, 0.0, 4000.0),
                (0.0, 0.0, 0.0, 4000.0),
            ],
        );
        if flip {
            p.doc.transact("Flip", |t| t.flip_wall(w[1])).unwrap();
        }
        let ring = 5200.0 * 4200.0 - 4800.0 * 3800.0;
        assert!((total_area(&p) - ring).abs() < 1e-3);
    }
}

#[test]
fn different_thicknesses_and_angles_still_fit() {
    let mut p = project();
    let basic = p.doc.default_wall_type();
    let w = walls(
        &mut p,
        &[(0.0, 0.0, 5000.0, 0.0), (5000.0, 0.0, 8000.0, 4000.0)],
    );
    p.doc
        .transact("Thick", |t| {
            let thick = t.duplicate_type(basic, "Thick")?;
            t.set_wall_structure(thick, WallStructure::single(400.0)?)?;
            t.change_type(w[1], thick)
        })
        .unwrap();
    // The two share both corners of the join.
    let (a, b) = (outline(&p, w[0]), outline(&p, w[1]));
    assert_eq!((a[1], a[2]), (b[0], b[3]));
}

#[test]
fn a_wall_stops_at_the_face_of_the_one_it_runs_into() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[(0.0, 0.0, 6000.0, 0.0), (2000.0, 4000.0, 2000.0, 0.0)],
    );
    let host = p.doc.wall_geometry(w[0]).unwrap();
    assert_eq!(p.doc.wall_shape(w[0]).unwrap().volume(), host.volume());
    assert_eq!(
        outline(&p, w[1]),
        [
            (2100.0, 4000.0),
            (2100.0, 100.0),
            (1900.0, 100.0),
            (1900.0, 4000.0)
        ]
    );
    // Its length is still that of its location line.
    assert_eq!(p.value(w[1], BuiltIn::Length), Value::Length(4000.0));
    assert_eq!(p.value(w[1], BuiltIn::Area), Value::Area(3900.0 * 3000.0));
}

#[test]
fn several_walls_can_meet_at_one_point() {
    let mut p = project();
    let cross = [
        (0.0, 0.0, 3000.0, 0.0),
        (0.0, 0.0, 0.0, 3000.0),
        (0.0, 0.0, -3000.0, 0.0),
        (0.0, 0.0, 0.0, -3000.0),
    ];
    let w = walls(&mut p, &cross[..3]);
    let tee = 6000.0 * 200.0 + 2900.0 * 200.0;
    assert!((total_area(&p) - tee).abs() < 1e-3);
    assert_eq!(p.doc.wall_shape(w[1]).unwrap().outline().len(), 5);
    walls(&mut p, &cross[3..]);
    let all = 6000.0 * 200.0 + 2.0 * 2900.0 * 200.0;
    assert!((total_area(&p) - all).abs() < 1e-3);
}

#[test]
fn a_lower_wall_stops_at_a_taller_one_which_makes_the_corner() {
    let mut p = project();
    let w = walls_with_heights(
        &mut p,
        &[
            (0.0, 0.0, 5000.0, 0.0, 3000.0),
            (5000.0, 0.0, 5000.0, 3000.0, 1000.0),
        ],
    );
    let (tall, low) = (outline(&p, w[0]), outline(&p, w[1]));
    assert_eq!((tall[1], tall[2]), ((5100.0, 100.0), (5100.0, -100.0)));
    assert_eq!((low[0], low[3]), ((4900.0, 100.0), (5100.0, 100.0)));
}

#[test]
fn walls_on_different_floors_do_not_join() {
    let mut p = project();
    let mut placement = p.placement(WallExtent::Up(3000.0));
    let below = p.wall(&placement);
    placement.level = p.l2;
    placement.line = line(5000.0, 0.0, 5000.0, 3000.0);
    p.wall(&placement);
    assert_eq!(p.doc.wall_shape(below).unwrap().joined(), [false, false]);
}

#[test]
fn straight_runs_and_sharp_angles_stay_square() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[
            (0.0, 0.0, 5000.0, 0.0),
            (5000.0, 0.0, 9000.0, 0.0),
            (0.0, 5000.0, 5000.0, 5000.0),
            (5000.0, 5000.0, 0.0, 5300.0),
        ],
    );
    assert_eq!(outline(&p, w[0])[1..3], [(5000.0, 100.0), (5000.0, -100.0)]);
    assert_eq!(p.doc.wall_shape(w[2]).unwrap().joined(), [false, false]);
}

#[test]
fn a_wall_too_short_for_its_joins_is_left_alone() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[
            (0.0, 0.0, 50.0, 0.0),
            (50.0, 0.0, 50.0, 3000.0),
            (0.0, 0.0, 0.0, 3000.0),
        ],
    );
    let shape = p.doc.wall_shape(w[0]).unwrap();
    assert_eq!(shape.joined(), [false, false]);
    assert!(shape.volume() > 0.0);
}

#[test]
fn joining_everything_at_once_matches_one_at_a_time() {
    // A grid of rooms straddling the index's cells, including a long diagonal.
    let mut p = project();
    let mut lines = vec![(-12_000.0, -11_000.0, 23_000.0, 19_000.0)];
    for i in 0..6 {
        let v = f64::from(i) * 3700.0 - 9000.0;
        lines.push((-9000.0, v, 9500.0, v));
        lines.push((v, -9000.0, v, 9500.0));
    }
    walls(&mut p, &lines);
    let all = p.doc.wall_shapes();
    assert_eq!(all.len(), 13);
    for (id, shape) in &all {
        assert_eq!(p.doc.wall_shape(*id).as_ref(), Ok(shape));
    }
    assert!(all.values().any(|s| s.joined() != [false, false]));
}
