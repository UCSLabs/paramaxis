//! The ends of grids.

mod common;
use common::*;
use paramaxis_core::*;

#[test]
fn ends_that_are_level_move_together() {
    let mut doc = project().doc;
    let add = |doc: &mut Document, l| doc.transact("Grid", |t| t.create_grid(None, l)).unwrap();
    let a = add(&mut doc, line(0.0, 0.0, 0.0, 9000.0));
    // Drawn downwards, so that its start is at the top.
    let b = add(&mut doc, line(3000.0, 9000.0, 3000.0, 0.0));
    let c = add(&mut doc, line(6000.0, 0.0, 6000.0, 7000.0));
    let across = add(&mut doc, line(-500.0, 9000.0, 8000.0, 9000.0));
    let at = |doc: &Document, id| doc.grids().into_iter().find(|(g, _)| *g == id).unwrap().1;
    let was = at(&doc, across);
    // Only how far along it is matters.
    let to = Point2::new(700.0, 10_000.0);
    doc.transact("Stretch", |t| t.stretch(a, 1, to)).unwrap();
    assert_eq!(at(&doc, a), line(0.0, 0.0, 0.0, 10_000.0));
    assert_eq!(at(&doc, b), line(3000.0, 10_000.0, 3000.0, 0.0));
    assert_eq!(at(&doc, c), line(6000.0, 0.0, 6000.0, 7000.0));
    assert_eq!(at(&doc, across), was);
    // The other end of all three is level, but one is pinned.
    doc.transact("Pin", |t| t.set_pinned(&[c].into(), true))
        .unwrap();
    let to = Point2::new(0.0, -800.0);
    doc.transact("Stretch", |t| t.stretch(b, 1, to)).unwrap();
    assert_eq!(at(&doc, a).start.y, -800.0);
    assert_eq!(at(&doc, b).end.y, -800.0);
    assert_eq!(at(&doc, c).start.y, 0.0);
    let pinned = doc.transact("Stretch", |t| t.stretch(c, 0, to));
    assert!(pinned.is_err());
    let nothing = doc.transact("Stretch", |t| t.stretch(a, 0, Point2::new(0.0, 2e4)));
    assert!(nothing.is_err());
}

#[test]
fn names_go_at_either_end() {
    let mut p = project();
    let grid = p
        .doc
        .transact("Grid", |t| t.create_grid(None, line(0.0, 0.0, 0.0, 9e3)))
        .unwrap();
    assert_eq!(p.doc.grid_bubbles(grid), Ok([false, true]));
    p.doc
        .transact("Bubble", |t| t.set_grid_bubble(grid, 0, true))
        .unwrap();
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.grid_bubbles(grid), Ok([true, true]));
    let wall = p.l1;
    assert!(
        p.doc
            .transact("Bubble", |t| t.set_grid_bubble(wall, 0, true))
            .is_err()
    );
    assert!(
        p.doc
            .transact("Bubble", |t| t.set_grid_bubble(grid, 2, true))
            .is_err()
    );
}

#[test]
fn names_of_grids_go_to_the_side() {
    let mut p = project();
    let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(0.0, 9000.0));
    let grid = p
        .doc
        .transact("Grid", |t| t.create_grid(None, line))
        .unwrap();
    let mut set = |end, aside| {
        p.doc
            .transact("Elbow", |t| t.set_grid_elbow(grid, end, aside))
    };
    set(1, 12.0).unwrap();
    assert!(set(2, 5.0).is_err() && set(0, f64::NAN).is_err() && set(0, 1e4).is_err());
    assert_eq!(p.doc.grid_elbows(grid), Ok([0.0, 12.0]));
    // In a mirror, the other side.
    let axis = Line2::new(Point2::new(5000.0, 0.0), Point2::new(5000.0, 1000.0));
    let by = Transform::mirror(axis).unwrap();
    let copies = p
        .doc
        .transact("Mirror", |t| t.copy(&[grid].into(), &by))
        .unwrap();
    assert_eq!(p.doc.grid_elbows(copies[0]), Ok([0.0, -12.0]));
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.grid_elbows(grid), Ok([0.0, 12.0]));
    let name = GridName::new(12.0);
    assert_eq!(name.centre[1], 12.0);
    assert_eq!(name.elbow.unwrap()[3][0] + GridName::RADIUS, name.centre[0]);
}
