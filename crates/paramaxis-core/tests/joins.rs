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
            t.set_structure(thick, WallStructure::single(400.0)?)?;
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

/// Follows a long run of varied edits, comparing with working it out afresh.
#[test]
fn a_wall_model_keeps_up_with_every_kind_of_change() {
    let mut p = project();
    let mut lines = vec![];
    for i in 0..5 {
        let v = f64::from(i) * 4000.0;
        for j in 0..4 {
            let w = f64::from(j) * 4000.0;
            lines.push((w, v, w + 4000.0, v));
            lines.push((v, w, v, w + 4000.0));
        }
    }
    let w = walls(&mut p, &lines);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let l1 = p.l1;
    let basic = p.doc.default_wall_type();
    type Edit<'a> = &'a dyn Fn(&mut Transaction<'_>) -> Result<()>;
    let one = |i: usize| std::collections::BTreeSet::from([w[i]]);
    let edits: [(&str, usize, Edit<'_>); 8] = [
        ("move", 30, &|t| t.move_joined(&one(12), 300.0, 400.0)),
        ("copy", 30, &|t| {
            t.copy(&one(3), &Transform::translation(1000.0, 2000.0))
                .map(|_| ())
        }),
        ("delete", 30, &|t| t.delete(w[7]).map(|_| ())),
        ("door", 1, &|t| {
            let family = t.load_family("Door", Category::Doors)?;
            let type_id = t.create_type(family, "A")?;
            t.place_opening(&OpeningPlacement {
                type_id,
                host: w[20],
                level: l1,
                along: 2000.0,
                sill: 0.0,
                opens_out: false,
                hinge_far: false,
            })
            .map(|_| ())
        }),
        ("split", 30, &|t| {
            t.split_wall(w[20], Point2::new(1000.0, 8000.0))
                .map(|_| ())
                .or_else(|_| t.flip_wall(w[20]))
        }),
        ("level", 99, &|t| t.move_level(l1, -50.0)),
        ("type", 99, &|t| {
            t.set_parameter(basic, BuiltIn::Width, Value::Length(150.0))
        }),
        ("host", 30, &|t| t.delete(w[20]).map(|_| ())),
    ];
    let check = |model: &mut BuildingModel, doc: &mut Document, name: &str, most: usize| {
        let changes = doc.take_changes();
        let touched = model.update(doc, Some(&changes));
        assert_eq!(*model.walls(), doc.wall_shapes(), "{name}");
        assert!(touched.len() <= most, "{name} touched {}", touched.len());
    };
    for (name, most, edit) in edits {
        p.doc.transact(name, edit).unwrap();
        check(&mut model, &mut p.doc, name, most);
    }
    for _ in 0..edits.len() {
        p.doc.undo(1);
        check(&mut model, &mut p.doc, "undo", 99);
    }
    p.doc.redo(3);
    check(&mut model, &mut p.doc, "redo", 99);
}

/// Sets how one end of a wall joins.
fn set(p: &mut Project, wall: ElementId, end: usize, join: WallJoin) {
    let done = p.doc.transact("Join", |t| t.set_wall_join(wall, end, join));
    done.unwrap();
}

#[test]
fn one_wall_can_make_a_corner_by_itself() {
    let mut p = project();
    let lines = [(0.0, 0.0, 5000.0, 0.0), (5000.0, 0.0, 5000.0, 3000.0)];
    let w = walls(&mut p, &lines);
    let mitred = total_area(&p);
    for join in [WallJoin::Butt, WallJoin::Square] {
        set(&mut p, w[0], 1, join);
        let long = [
            (0.0, 100.0),
            (5100.0, 100.0),
            (5100.0, -100.0),
            (0.0, -100.0),
        ];
        assert_eq!(outline(&p, w[0]), long);
        let short = [
            (4900.0, 100.0),
            (4900.0, 3000.0),
            (5100.0, 3000.0),
            (5100.0, 100.0),
        ];
        assert_eq!(outline(&p, w[1]), short);
        assert!((total_area(&p) - mitred).abs() < 1.0);
    }
    // The other one may do it instead.
    set(&mut p, w[0], 1, WallJoin::Miter);
    set(&mut p, w[1], 0, WallJoin::Butt);
    assert_eq!(outline(&p, w[0])[1], (4900.0, 100.0));
    assert_eq!(outline(&p, w[0])[2], (4900.0, -100.0));
    assert_eq!(outline(&p, w[1])[0], (4900.0, -100.0));
    p.doc.undo(4);
    assert_eq!(outline(&p, w[0])[1], (4900.0, 100.0));
}

#[test]
fn slanting_corners_are_butted_along_the_other_wall_or_squared() {
    let mut p = project();
    let lines = [(0.0, 0.0, 5000.0, 0.0), (5000.0, 0.0, 7000.0, 2000.0)];
    let w = walls(&mut p, &lines);
    let mitred = total_area(&p);
    set(&mut p, w[0], 1, WallJoin::Butt);
    // No gap and no overlap, so they cover as much as when mitred.
    assert!((total_area(&p) - mitred).abs() < 1.0);
    let end = outline(&p, w[0]);
    assert!((end[1].0 - end[2].0).abs() > 199.0, "along the other wall");
    set(&mut p, w[0], 1, WallJoin::Square);
    let end = outline(&p, w[0]);
    assert_eq!(end[1].0, end[2].0);
    assert!(total_area(&p) > mitred);
}

#[test]
fn three_walls_take_turns_at_a_corner() {
    let mut p = project();
    let lines = [
        (0.0, 0.0, 5000.0, 0.0),
        (5000.0, 0.0, 10000.0, 0.0),
        (5000.0, 0.0, 5000.0, 3000.0),
    ];
    let w = walls(&mut p, &lines);
    let shared = total_area(&p);
    // The upright one runs through, and the two others stop at its sides.
    set(&mut p, w[2], 0, WallJoin::Butt);
    assert_eq!(outline(&p, w[0])[1].0, 4900.0);
    assert_eq!(outline(&p, w[1])[0].0, 5100.0);
    assert_eq!(outline(&p, w[2])[0], (4900.0, -100.0));
    assert!((total_area(&p) - shared).abs() < 1.0);
    // One of two in a line meets the other squarely, and the third stops short.
    set(&mut p, w[2], 0, WallJoin::Miter);
    set(&mut p, w[0], 1, WallJoin::Butt);
    assert_eq!(outline(&p, w[0])[1].0, 5000.0);
    assert_eq!(outline(&p, w[1])[0].0, 5000.0);
    assert_eq!(outline(&p, w[2])[0], (4900.0, 100.0));
    assert!((total_area(&p) - shared).abs() < 1.0);
}

#[test]
fn an_end_can_be_kept_from_joining() {
    let mut p = project();
    let lines = [
        (0.0, 0.0, 5000.0, 0.0),
        (5000.0, 0.0, 5000.0, 3000.0),
        (2000.0, 3000.0, 2000.0, 0.0),
    ];
    let w = walls(&mut p, &lines);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    for (wall, end) in [(w[0], 1), (w[2], 1)] {
        let free = p
            .doc
            .transact("Free", |t| t.set_wall_join(wall, end, WallJoin::Free));
        free.unwrap();
        let changes = p.doc.take_changes();
        model.update(&p.doc, Some(&changes));
    }
    assert_eq!(model.walls(), &p.doc.wall_shapes(), "it keeps up");
    let square = [
        (0.0, 100.0),
        (5000.0, 100.0),
        (5000.0, -100.0),
        (0.0, -100.0),
    ];
    assert_eq!(outline(&p, w[0]), square);
    // Nor does the other one take any notice of it.
    assert_eq!(p.doc.wall_shape(w[1]).unwrap().joined(), [false, false]);
    // It runs on to its own end rather than stop at the face.
    assert_eq!(outline(&p, w[2])[1].1, 0.0);

    // Splitting keeps what the old ends do, and the new ones join.
    let rest = p
        .doc
        .transact("Split", |t| t.split_wall(w[0], Point2::new(3000.0, 0.0)));
    let rest = rest.unwrap();
    use WallJoin::{Free, Miter};
    assert_eq!(p.doc.wall_joins(w[0]).unwrap(), [Miter, Miter]);
    assert_eq!(p.doc.wall_joins(rest).unwrap(), [Miter, Free]);
    let mut alone = p.placement(WallExtent::Up(3000.0));
    alone.line = line(0.0, 0.0, 0.0, 4000.0);
    alone.joins = false;
    let alone = p.wall(&alone);
    assert_eq!(p.doc.wall_joins(alone).unwrap(), [Free, Free]);
    assert_eq!(outline(&p, w[0])[0].0, 0.0);
}

fn assert_close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{a} is not {b}");
}

/// Lengths that a wall is solid in, a metre up.
fn lengths(p: &Project, id: ElementId) -> Vec<f64> {
    let shape = p.doc.wall_shape(id).unwrap();
    let outlines = shape.outlines_at(1000.0);
    let length = |outline: &Vec<Point2>| {
        let xs = || outline.iter().map(|q| q.x + q.y);
        let (low, high) = (xs().fold(f64::MAX, f64::min), xs().fold(f64::MIN, f64::max));
        (high - low - 200.0).round()
    };
    outlines.iter().map(length).collect()
}

#[test]
fn crossing_walls_fill_the_middle_once() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[(0.0, 0.0, 6000.0, 0.0), (2000.0, -3000.0, 2000.0, 2000.0)],
    );
    // The older runs through, and the other is in two lengths.
    assert_close(total_area(&p), 200.0 * (6000.0 + 5000.0 - 200.0));
    assert_eq!(lengths(&p, w[0]).len(), 1);
    assert_eq!(lengths(&p, w[1]), [2900.0, 1900.0]);
    // Seen whole, it is still one wall.
    assert_eq!(outline(&p, w[1]).len(), 4);

    // Aslant, the cuts follow the faces of the other.
    let mut p = project();
    walls(
        &mut p,
        &[(0.0, 0.0, 6000.0, 0.0), (1000.0, -1000.0, 3000.0, 1000.0)],
    );
    let shared = 200.0 * 200.0 * 2f64.sqrt();
    let expected = 200.0 * (6000.0 + 2000.0 * 2f64.sqrt()) - shared;
    assert_close(total_area(&p), expected);
}

#[test]
fn a_taller_wall_runs_through_and_a_low_one_is_passed_over() {
    let mut p = project();
    let w = walls_with_heights(
        &mut p,
        &[
            (0.0, 0.0, 6000.0, 0.0, 2000.0),
            (2000.0, -3000.0, 2000.0, 2000.0, 3000.0),
        ],
    );
    let volume = |id| p.doc.wall_shape(id).unwrap().volume();
    assert_close(volume(w[0]), 200.0 * 5800.0 * 2000.0);
    assert_close(volume(w[1]), 200.0 * 5000.0 * 3000.0);
}

#[test]
fn walls_that_only_reach_into_each_other_are_not_divided() {
    let mut p = project();
    // One stops inside the other, and one just past its far face.
    let w = walls(
        &mut p,
        &[
            (0.0, 0.0, 6000.0, 0.0),
            (2000.0, -3000.0, 2000.0, 0.0),
            (4000.0, -3000.0, 4000.0, 100.5),
        ],
    );
    for id in w {
        assert!(!p.doc.wall_shape(id).unwrap().is_crossed());
    }
}

#[test]
fn crossings_come_and_go_as_walls_move() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[
            (0.0, 0.0, 30000.0, 0.0),
            (20000.0, 9000.0, 20000.0, 12000.0),
        ],
    );
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    for (by, crossed) in [(-10500.0, true), (1000.0, true), (9000.0, false)] {
        let ids = [w[1]].into();
        p.doc
            .transact("Move", |t| t.move_joined(&ids, 0.0, by))
            .unwrap();
        let changes = p.doc.take_changes();
        model.update(&p.doc, Some(&changes));
        assert_eq!(model.walls(), &p.doc.wall_shapes());
        assert_eq!(model.walls()[&w[1]].is_crossed(), crossed, "{by}");
        assert_eq!(model.walls()[&w[1]], p.doc.wall_shape(w[1]).unwrap());
    }
}

#[test]
fn three_walls_through_one_point_leave_no_wall_out() {
    let mut p = project();
    let w = walls(
        &mut p,
        &[
            (-3000.0, 0.0, 3000.0, 0.0),
            (0.0, -3000.0, 0.0, 3000.0),
            (-2000.0, -2000.0, 2000.0, 2000.0),
        ],
    );
    assert_eq!(lengths(&p, w[0]).len(), 1);
    assert_eq!(lengths(&p, w[1]).len(), 2);
    let shape = p.doc.wall_shape(w[2]).unwrap();
    assert_eq!(shape.outlines_at(1000.0).len(), 2);
}

#[test]
fn which_of_two_crossing_walls_runs_through_is_chosen() {
    let mut p = project();
    let w = walls_with_heights(
        &mut p,
        &[
            (0.0, 0.0, 6000.0, 0.0, 2000.0),
            (2000.0, -3000.0, 2000.0, 2000.0, 3000.0),
        ],
    );
    let both = [w[0], w[1]];
    let volume = |p: &Project, id| p.doc.wall_shape(id).unwrap().volume();
    let usual = p.doc.wall_shapes();
    assert_eq!(p.doc.runs_through(both), Some(w[1]));
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc
        .transact("Join", |t| t.set_crossing(both, Some(w[0])))
        .unwrap();
    assert_eq!(p.doc.runs_through(both), Some(w[0]));
    assert!(p.doc.is_crossing_chosen(both));
    // The tall one goes on over the top of it.
    assert_close(volume(&p, w[0]), 200.0 * 6000.0 * 2000.0);
    let over = 200.0 * 200.0 * 2000.0;
    assert_close(volume(&p, w[1]), 200.0 * 5000.0 * 3000.0 - over);
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert_eq!(model.walls(), &p.doc.wall_shapes());

    // Copied together they keep to it, and by itself one does not.
    let by = Transform::translation(0.0, 20_000.0);
    let copies = p
        .doc
        .transact("Copy", |t| t.copy(&both.into(), &by))
        .unwrap();
    let copies: Vec<_> = copies.into_iter().collect();
    let again = [copies[0], copies[1]];
    assert!(p.doc.is_crossing_chosen(again));
    let file = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(file.runs_through(both), Some(w[0]));
    p.doc.transact("Delete", |t| t.delete(copies[1])).unwrap();
    assert!(Document::from_file(&p.doc.to_file()).is_ok());

    p.doc
        .transact("Join", |t| t.set_crossing(both, None))
        .unwrap();
    assert!(!p.doc.is_crossing_chosen(both));
    for id in both {
        assert_eq!(p.doc.wall_shape(id).unwrap(), usual[&id]);
    }
    let other = p.doc.levels()[0];
    let bad = p.doc.transact("No", |t| t.set_crossing(both, Some(other)));
    assert!(bad.is_err());
}

#[test]
fn the_lower_of_two_walls_can_make_the_corner() {
    let mut p = project();
    let w = walls_with_heights(
        &mut p,
        &[
            (0.0, 0.0, 5000.0, 0.0, 1000.0),
            (5000.0, 0.0, 5000.0, 3000.0, 3000.0),
        ],
    );
    // The taller does unless it is said otherwise.
    assert_eq!(outline(&p, w[0])[1], (4900.0, 100.0));
    assert_eq!(outline(&p, w[1])[0], (4900.0, -100.0));
    set(&mut p, w[0], 1, WallJoin::Butt);
    assert_eq!(outline(&p, w[0])[1], (5100.0, 100.0));
    assert_eq!(outline(&p, w[1])[0], (4900.0, 100.0));
    let shapes = p.doc.wall_shapes();
    assert_eq!(shapes[&w[0]], p.doc.wall_shape(w[0]).unwrap());
    // Asking for it of the taller is as it was.
    set(&mut p, w[0], 1, WallJoin::Miter);
    set(&mut p, w[1], 0, WallJoin::Butt);
    assert_eq!(outline(&p, w[0])[1], (4900.0, 100.0));
    assert_eq!(outline(&p, w[1])[0], (4900.0, -100.0));
}

fn slide(p: &mut Project, wall: ElementId, dx: f64, dy: f64) -> Result<()> {
    p.doc
        .transact("Move", |t| t.move_joined(&[wall].into(), dx, dy))
}

fn line_of(p: &Project, wall: ElementId) -> Line2 {
    p.doc.wall_geometry(wall).unwrap().location_line
}

#[test]
fn an_end_on_the_side_of_a_wall_stays_there() {
    let mut p = project();
    let lines = [(0.0, 0.0, 8000.0, 0.0), (4000.0, 0.0, 4000.0, 3000.0)];
    let w = walls(&mut p, &lines);
    let level = p.l1;
    let hole = p.doc.transact("Hole", |t| {
        t.create_wall_opening(w[1], level, 1500.0, 0.0, [900.0, 2000.0])
    });
    let hole = hole.unwrap();
    // It gets longer, with its opening going along as far as it was moved.
    slide(&mut p, w[1], 0.0, 700.0).unwrap();
    assert_eq!(line_of(&p, w[1]), line(4000.0, 0.0, 4000.0, 3700.0));
    let at = |p: &Project| {
        let shape = p.doc.wall_shape(w[1]).unwrap();
        let openings = shape.openings();
        openings.iter().find(|o| o.id == hole).unwrap().from
    };
    assert!((at(&p) - 1750.0).abs() < 1e-6, "{}", at(&p));
    assert_eq!(line_of(&p, w[0]), line(0.0, 0.0, 8000.0, 0.0));
    // Sideways it goes as it always has.
    slide(&mut p, w[1], 500.0, 0.0).unwrap();
    assert_eq!(line_of(&p, w[1]), line(4500.0, 0.0, 4500.0, 3700.0));
}

#[test]
fn curved_walls_go_along_with_a_wall_at_their_end() {
    let mut p = project();
    let straight = walls(&mut p, &[(0.0, 0.0, 5000.0, 0.0)])[0];
    let mut placement = p.placement(WallExtent::Up(3000.0));
    placement.line = Line2::arc(Point2::new(5000.0, 0.0), Point2::new(9000.0, 4000.0), 0.4);
    let curved = p.wall(&placement);
    slide(&mut p, straight, 600.0, 0.0).unwrap();
    let line = line_of(&p, curved);
    assert_eq!(line.start, Point2::new(5600.0, 0.0));
    assert_eq!(line.end, Point2::new(9000.0, 4000.0));
    assert_eq!(line.bulge, 0.4);
    // Not so far that it would turn back on itself.
    let before = p.doc.to_file();
    assert!(slide(&mut p, straight, 20000.0, 0.0).is_err());
    assert_eq!(p.doc.to_file(), before);
}
