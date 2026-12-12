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
