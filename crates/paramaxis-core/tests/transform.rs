//! Moving, copying, mirroring and splitting.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI};

fn draw(p: &mut Project, lines: &[(f64, f64, f64, f64)]) -> Vec<ElementId> {
    lines
        .iter()
        .map(|&(a, b, c, d)| {
            let mut placement = p.placement(WallExtent::Up(3000.0));
            placement.line = line(a, b, c, d);
            p.wall(&placement)
        })
        .collect()
}

fn ends(p: &Project, id: ElementId) -> [f64; 4] {
    let l = p.doc.wall_geometry(id).unwrap().location_line;
    [l.start.x, l.start.y, l.end.x, l.end.y].map(|v| (v * 1e6).round() / 1e6 + 0.0)
}

fn set(ids: &[ElementId]) -> BTreeSet<ElementId> {
    ids.iter().copied().collect()
}

fn slide(p: &mut Project, ids: &[ElementId], dx: f64, dy: f64) {
    p.doc
        .transact("Move", |t| t.move_joined(&set(ids), dx, dy))
        .unwrap();
}

#[test]
fn rotation_and_mirror_place_points() {
    let centre = Point2::new(1000.0, 0.0);
    let quarter = Transform::rotation(centre, FRAC_PI_2);
    assert_eq!(
        quarter.apply(Point2::new(3000.0, 0.0)),
        Point2::new(1000.0, 2000.0)
    );
    assert_eq!(quarter.apply(centre), centre);
    let half = Transform::rotation(centre, -PI);
    assert_eq!(
        half.apply(Point2::new(3000.0, 5.0)),
        Point2::new(-1000.0, -5.0)
    );
    let diagonal = Transform::mirror(line(0.0, 0.0, 5.0, 5.0)).unwrap();
    assert_eq!(diagonal.apply(Point2::new(3.0, 1.0)), Point2::new(1.0, 3.0));
    assert!(Transform::mirror(line(1.0, 1.0, 1.0, 1.0)).is_err());
}

#[test]
fn mirroring_keeps_the_exterior_outside() {
    let mut p = project();
    // Exterior faces up, away from the axis below it.
    let w = draw(&mut p, &[(0.0, 1000.0, 5000.0, 1000.0)]);
    let axis = Transform::mirror(line(0.0, 0.0, 1.0, 0.0)).unwrap();
    let copy = p
        .doc
        .transact("Mirror", |t| t.copy(&set(&w), &axis))
        .unwrap();
    assert_eq!(ends(&p, copy[0]), [0.0, -1000.0, 5000.0, -1000.0]);
    let g = p.doc.wall_geometry(copy[0]).unwrap();
    assert_eq!(
        (g.exterior_face.start.y, g.interior_face.start.y),
        (-1100.0, -900.0)
    );
}

#[test]
fn copies_keep_values_but_not_the_mark() {
    let mut p = project();
    let w = draw(&mut p, &[(0.0, 0.0, 5000.0, 0.0)]);
    p.set(w[0], BuiltIn::Mark, Value::Text("W1".into()))
        .unwrap();
    p.set(w[0], BuiltIn::Comments, Value::Text("note".into()))
        .unwrap();
    let up = Transform::translation(0.0, 2000.0);
    let copy = p.doc.transact("Copy", |t| t.copy(&set(&w), &up)).unwrap()[0];
    assert_eq!(p.value(copy, BuiltIn::Mark), Value::Text(String::new()));
    assert_eq!(p.value(copy, BuiltIn::Comments), Value::Text("note".into()));
    assert_eq!(p.value(w[0], BuiltIn::Mark), Value::Text("W1".into()));
}

#[test]
fn levels_do_not_move_in_plan() {
    let mut p = project();
    let w = draw(&mut p, &[(0.0, 0.0, 5000.0, 0.0)]);
    let (l1, before) = (p.l1, p.doc.clone());
    let shift = Transform::translation(1.0, 0.0);
    let result = p
        .doc
        .transact("Move", |t| t.transform(&set(&[w[0], l1]), &shift));
    assert!(result.is_err());
    assert!(p.doc.same_contents(&before));
}

/// A 5 × 4 m room: south, east, north, west, drawn round anticlockwise.
fn room(p: &mut Project) -> Vec<ElementId> {
    draw(
        p,
        &[
            (0.0, 0.0, 5000.0, 0.0),
            (5000.0, 0.0, 5000.0, 4000.0),
            (5000.0, 4000.0, 0.0, 4000.0),
            (0.0, 4000.0, 0.0, 0.0),
        ],
    )
}

#[test]
fn moving_a_wall_stretches_its_neighbours() {
    let mut p = project();
    let w = room(&mut p);
    // The sideways part is ignored, as the side walls hold the corners.
    slide(&mut p, &[w[2]], 300.0, 1000.0);
    assert_eq!(ends(&p, w[2]), [5000.0, 5000.0, 0.0, 5000.0]);
    assert_eq!(ends(&p, w[1]), [5000.0, 0.0, 5000.0, 5000.0]);
    assert_eq!(ends(&p, w[3]), [0.0, 5000.0, 0.0, 0.0]);
    assert_eq!(ends(&p, w[0]), [0.0, 0.0, 5000.0, 0.0]);
    p.doc.undo(1);
    assert_eq!(ends(&p, w[1]), [5000.0, 0.0, 5000.0, 4000.0]);
}

#[test]
fn walls_moved_together_keep_their_corner() {
    let mut p = project();
    let w = room(&mut p);
    slide(&mut p, &[w[1], w[2]], 1000.0, 500.0);
    assert_eq!(ends(&p, w[1]), [6000.0, 0.0, 6000.0, 4500.0]);
    assert_eq!(ends(&p, w[2]), [6000.0, 4500.0, 0.0, 4500.0]);
    assert_eq!(ends(&p, w[0]), [0.0, 0.0, 6000.0, 0.0]);
    // Moving everything is a plain move.
    slide(&mut p, &w, 10.0, 20.0);
    assert_eq!(ends(&p, w[0]), [10.0, 20.0, 6010.0, 20.0]);
}

#[test]
fn partitions_follow_the_walls_they_run_into() {
    let mut p = project();
    let mut w = room(&mut p);
    w.extend(draw(&mut p, &[(2000.0, 0.0, 2000.0, 4000.0)]));
    slide(&mut p, &[w[2]], 0.0, 1000.0);
    assert_eq!(ends(&p, w[4]), [2000.0, 0.0, 2000.0, 5000.0]);
    // Moving the partition itself slides it along the walls at each end.
    slide(&mut p, &[w[4]], 500.0, 70.0);
    assert_eq!(ends(&p, w[4]), [2500.0, 0.0, 2500.0, 5000.0]);
}

#[test]
fn both_halves_of_a_split_wall_follow_a_partition() {
    let mut p = project();
    let w = draw(
        &mut p,
        &[
            (0.0, 0.0, 2000.0, 0.0),
            (2000.0, 0.0, 5000.0, 0.0),
            (2000.0, 0.0, 2000.0, 3000.0),
        ],
    );
    slide(&mut p, &[w[2]], 400.0, 0.0);
    assert_eq!(ends(&p, w[0]), [0.0, 0.0, 2400.0, 0.0]);
    assert_eq!(ends(&p, w[1]), [2400.0, 0.0, 5000.0, 0.0]);
    assert_eq!(ends(&p, w[2]), [2400.0, 0.0, 2400.0, 3000.0]);
}

#[test]
fn a_move_that_would_crush_a_neighbour_is_refused() {
    let mut p = project();
    let w = room(&mut p);
    let before = p.doc.clone();
    let onto = p
        .doc
        .transact("Move", |t| t.move_joined(&set(&[w[2]]), 0.0, -4000.0));
    assert!(onto.is_err());
    assert!(p.doc.same_contents(&before));
}

#[test]
fn splitting_gives_two_walls_end_to_end() {
    let mut p = project();
    let w = draw(&mut p, &[(0.0, 0.0, 5000.0, 0.0)]);
    p.set(w[0], BuiltIn::Comments, Value::Text("note".into()))
        .unwrap();
    let rest = p
        .doc
        .transact("Split", |t| t.split_wall(w[0], Point2::new(2000.0, 80.0)))
        .unwrap();
    assert_eq!(ends(&p, w[0]), [0.0, 0.0, 2000.0, 0.0]);
    assert_eq!(ends(&p, rest), [2000.0, 0.0, 5000.0, 0.0]);
    assert_eq!(p.value(rest, BuiltIn::Comments), Value::Text("note".into()));
    for x in [-10.0, 0.0, 2000.0, 9000.0] {
        let at = Point2::new(x, 0.0);
        assert!(p.doc.transact("Split", |t| t.split_wall(w[0], at)).is_err());
    }
}

#[test]
fn things_go_up_by_their_offsets() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let floor_type = p.doc.types_in(Category::Floors)[0];
    p.doc
        .transact("Load", |t| starter::load_families(t, Category::Windows))
        .unwrap();
    let window_type = p.doc.types_in(Category::Windows)[0];
    let (l1, square) = (p.l1, [(0.0, 0.0), (5000.0, 0.0), (5000.0, 4000.0)]);
    let outline = square.map(|(x, y)| Point2::new(x, y)).to_vec();
    let (window, floor, grid) = p
        .doc
        .transact("More", |t| {
            Ok((
                t.place_opening(&OpeningPlacement {
                    type_id: window_type,
                    host: wall,
                    level: l1,
                    along: 2500.0,
                    sill: 900.0,
                    opens_out: true,
                    hinge_far: false,
                })?,
                t.create_slab(floor_type, l1, 0.0, vec![outline])?,
                t.create_grid(None, line(0.0, 0.0, 0.0, 5000.0))?,
            ))
        })
        .unwrap();
    let raise =
        |p: &mut Project, ids: &[ElementId], by| p.doc.transact("Move", |t| t.raise(&set(ids), by));
    let sill = |p: &Project| match p.value(window, BuiltIn::SillHeight) {
        Value::Length(v) => v,
        other => panic!("{other:?}"),
    };
    let before = sill(&p);
    raise(&mut p, &[window], 150.0).unwrap();
    assert_eq!(sill(&p), before + 150.0);
    assert_eq!(p.extent(wall), (0.0, 3000.0));

    // A wall takes its window along once, even where both are chosen.
    raise(&mut p, &[wall, window, floor, grid], 200.0).unwrap();
    assert_eq!(p.extent(wall), (200.0, 3200.0));
    assert_eq!(sill(&p), before + 350.0);
    let up = p.value(floor, BuiltIn::HeightOffset);
    assert_eq!(up, Value::Length(200.0));

    // Nothing moves if any of it is pinned, or is a level.
    p.doc
        .transact("Pin", |t| t.set_pinned(&set(&[floor]), true))
        .unwrap();
    assert!(raise(&mut p, &[wall, floor], 100.0).is_err());
    assert!(raise(&mut p, &[wall, l1], 100.0).is_err());
    assert!(raise(&mut p, &[wall], f64::NAN).is_err());
    assert_eq!(p.extent(wall), (200.0, 3200.0));
}

#[test]
fn drawings_on_elevations_move_on_them() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let south = Side::Facing(Facing::South);
    let points = [(0.0, 0.0), (1000.0, 0.0)].map(|(x, y)| Point2::new(x, y));
    let drawn = Draft::Line {
        points: points.to_vec(),
        bulges: vec![],
        dashed: false,
    };
    let id = p
        .doc
        .transact("Line", |t| t.create_draft_on(south, drawn))
        .unwrap();
    let shift = |p: &mut Project, side, id| {
        p.doc
            .transact("Move", |t| t.move_drawn(side, &set(&[id]), 200.0, -50.0))
    };
    shift(&mut p, south, id).unwrap();
    let lines = p.doc.detail_lines_at(south);
    assert_eq!(lines, [(id, line(200.0, -50.0, 1200.0, -50.0))]);
    assert!(shift(&mut p, Side::Facing(Facing::North), id).is_err());
    assert!(shift(&mut p, south, wall).is_err());
}

#[test]
fn corners_go_with_a_wall_that_slides_along_itself() {
    let mut p = project();
    let w = room(&mut p);
    slide(&mut p, &[w[2]], 300.0, 0.0);
    assert_eq!(ends(&p, w[2]), [5300.0, 4000.0, 300.0, 4000.0]);
    assert_eq!(ends(&p, w[1]), [5300.0, 0.0, 5300.0, 4000.0]);
    assert_eq!(ends(&p, w[0]), [300.0, 0.0, 5300.0, 0.0]);
}

#[test]
fn walls_in_line_stretch_to_one_that_slides() {
    let mut p = project();
    let w = draw(
        &mut p,
        &[(0.0, 0.0, 2000.0, 0.0), (2000.0, 0.0, 5000.0, 0.0)],
    );
    slide(&mut p, &[w[1]], 400.0, 0.0);
    assert_eq!(ends(&p, w[0]), [0.0, 0.0, 2400.0, 0.0]);
    assert_eq!(ends(&p, w[1]), [2400.0, 0.0, 5400.0, 0.0]);
    let over = p
        .doc
        .transact("Move", |t| t.move_joined(&set(&[w[1]]), -3000.0, 0.0));
    assert!(over.is_err());
    // One that is held stays, and is left behind.
    p.doc
        .transact("Pin", |t| t.set_pinned(&set(&[w[0]]), true))
        .unwrap();
    slide(&mut p, &[w[1]], 100.0, 0.0);
    assert_eq!(ends(&p, w[0]), [0.0, 0.0, 2400.0, 0.0]);
}

#[test]
fn drawings_on_one_view_turn_by_themselves() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let south = Side::Facing(Facing::South);
    let mut draw = |side| {
        let points = [(0.0, 0.0), (1000.0, 0.0)].map(|(x, y)| Point2::new(x, y));
        let drawn = Draft::Line {
            points: points.to_vec(),
            bulges: vec![],
            dashed: false,
        };
        let made = p.doc.transact("Line", |t| t.create_draft_on(side, drawn));
        made.unwrap()
    };
    let (id, other) = (draw(south), draw(Side::Facing(Facing::North)));
    let quarter = Transform::rotation(Point2::new(0.0, 0.0), std::f64::consts::FRAC_PI_2);
    let mut turn = |ids: &[_]| {
        p.doc
            .transact("Rotate", |t| t.transform(&set(ids), &quarter))
    };
    turn(&[id]).unwrap();
    // Across and up are not the same on another view, or in plan.
    assert!(turn(&[id, other]).is_err());
    assert!(turn(&[id, wall]).is_err());
    let ends = p.doc.drafted_points(id);
    assert!(ends[1].x.abs() < 1e-6 && (ends[1].y - 1000.0).abs() < 1e-6);
}
