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

/// A quarter of a circle round the origin, from east to north.
fn quarter(radius: f64) -> Line2 {
    let at = Point2::new;
    Line2::around(at(0.0, 0.0), at(radius, 0.0), at(0.0, radius), true)
}

#[test]
fn grids_can_curve() {
    let mut p = project();
    let grid = p
        .doc
        .transact("Grid", |t| t.create_grid(None, quarter(5000.0)))
        .unwrap();
    // Further round, on the same circle.
    let to = Point2::new(9000.0, -9000.0);
    p.doc.transact("On", |t| t.stretch(grid, 0, to)).unwrap();
    let line = p.doc.grids()[0].1;
    let (centre, radius) = line.circle().unwrap();
    assert!(centre.x.hypot(centre.y) < 1e-6 && (radius - 5000.0).abs() < 1e-6);
    let eighth = std::f64::consts::FRAC_PI_4 * 5000.0;
    assert!((line.length() - 3.0 * eighth).abs() < 1e-3, "{line:?}");
    // Neither away altogether nor all the way round.
    for to in [Point2::new(-1.0, 5000.0), Point2::new(-3000.0, 3.0)] {
        assert!(p.doc.transact("No", |t| t.stretch(grid, 0, to)).is_err());
    }
    // It is nothing flat to draw on.
    assert!(p.doc.plane_of(grid).is_err());
    assert!(!p.doc.work_planes().contains(&WorkPlane::Datum(grid)));
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.grids(), p.doc.grids());
}

#[test]
fn columns_go_wherever_a_curved_grid_is_crossed() {
    let mut p = project();
    let uc = |p: &common::Project| {
        let all = p.doc.types_in(Category::StructuralColumns);
        all.into_iter().next()
    };
    let grids = p.doc.transact("Grids", |t| {
        let half = Line2::around(
            Point2::new(0.0, 0.0),
            Point2::new(5000.0, 0.0),
            Point2::new(-5000.0, 0.0),
            true,
        );
        // Through the half circle twice.
        let across = line(-9000.0, 3000.0, 9000.0, 3000.0);
        Ok([t.create_grid(None, half)?, t.create_grid(None, across)?].into())
    });
    let grids = grids.unwrap();
    let kind = uc(&p).expect("every project has some");
    let (l1, top) = (p.l1, TopConstraint::Unconnected { height: 3000.0 });
    let made = p
        .doc
        .transact("Columns", |t| {
            t.create_posts_at_grids(kind, l1, top, &grids)
        })
        .unwrap();
    assert_eq!(made.len(), 2);
}

#[test]
fn names_of_levels_go_to_the_side() {
    let mut p = project();
    let l2 = p.l2;
    assert_eq!(p.doc.level_bubbles(l2), Ok([false, true]));
    p.doc
        .transact("Names", |t| {
            t.set_level_bubble(l2, 0, true)?;
            t.set_level_elbow(l2, 0, -8.0)?;
            // Hardly to be seen, so in line.
            t.set_level_elbow(l2, 1, 0.3)
        })
        .unwrap();
    // They stay as they are when the level goes elsewhere.
    p.doc
        .transact("Move", |t| t.move_level(l2, 3500.0))
        .unwrap();
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    for doc in [&p.doc, &again] {
        assert_eq!(doc.level_bubbles(l2), Ok([true, true]));
        assert_eq!(doc.level_elbows(l2), Ok([-8.0, 0.0]));
    }
    for above in [201.0, f64::NAN] {
        let far = p.doc.transact("Far", |t| t.set_level_elbow(l2, 1, above));
        assert!(far.is_err());
    }
    let none = p.doc.transact("No", |t| t.set_level_bubble(l2, 2, true));
    assert!(none.is_err());
}

#[test]
fn grids_can_turn() {
    let mut p = project();
    let at = Point2::new;
    let round = Line2::around(at(0.0, 9000.0), at(0.0, 5000.0), at(4000.0, 9000.0), true);
    let parts = [line(-5000.0, 0.0, 0.0, 5000.0), round];
    let grid = p
        .doc
        .transact("Grid", |t| t.create_jointed_grid(Some("A"), &parts))
        .unwrap();
    assert_eq!(p.doc.grid_parts(grid).unwrap(), parts);
    assert_eq!(p.doc.grids().len(), 2);
    assert!(p.doc.straight_grids().is_empty());
    assert!(p.doc.plane_of(grid).is_err() && p.doc.work_planes().len() == 2);
    // Each end goes along its own part, and where they meet stays.
    p.doc
        .transact("Ends", |t| {
            t.stretch(grid, 0, at(-7000.0, -2000.0))?;
            t.stretch(grid, 1, at(3000.0, 10_000.0))
        })
        .unwrap();
    let now = p.doc.grid_parts(grid).unwrap();
    assert!((now[0].start.x + 7000.0).abs() < 1e-6 && (now[0].start.y + 2000.0).abs() < 1e-6);
    assert_eq!((now[0].end, now[1].start), (parts[0].end, parts[1].start));
    assert!(now[1].length() > parts[1].length() + 100.0);
    // Their corner moves, and the arc turns as far as it did.
    p.doc
        .transact("Corner", |t| t.move_corner(grid, 0, at(-1000.0, 5000.0)))
        .unwrap();
    let bent = p.doc.grid_parts(grid).unwrap();
    assert_eq!(
        (bent[0].end, bent[1].start),
        (at(-1000.0, 5000.0), at(-1000.0, 5000.0))
    );
    assert_eq!((bent[0].start, bent[1].end), (now[0].start, now[1].end));
    assert_eq!(bent[1].bulge, now[1].bulge);
    for (corner, to) in [
        (1, at(0.0, 0.0)),
        (0, bent[0].start),
        (0, at(f64::NAN, 0.0)),
    ] {
        let gone = p.doc.transact("No", |t| t.move_corner(grid, corner, to));
        assert!(gone.is_err());
    }
    p.doc
        .transact("Back", |t| t.move_corner(grid, 0, parts[0].end))
        .unwrap();
    // All of it moves and turns over together.
    let mirror = Transform::mirror(line(0.0, 0.0, 0.0, 1.0)).unwrap();
    p.doc
        .transact("Over", |t| t.transform(&[grid].into(), &mirror))
        .unwrap();
    let over = p.doc.grid_parts(grid).unwrap();
    assert!((over[0].start.x - 7000.0).abs() < 1e-6);
    assert!((over[1].bulge + now[1].bulge).abs() < 1e-9);
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.grid_parts(grid), Ok(over));

    let apart = [line(0.0, 0.0, 1000.0, 0.0), line(1500.0, 0.0, 3000.0, 0.0)];
    for parts in [&apart[..], &[]] {
        let made = p.doc.transact("No", |t| t.create_jointed_grid(None, parts));
        assert!(made.is_err());
    }
    // Columns go where others cross any part of it.
    let kind = p.doc.types_in(Category::StructuralColumns)[0];
    let (l1, top) = (p.l1, TopConstraint::Unconnected { height: 3000.0 });
    let made = p.doc.transact("Columns", |t| {
        let first = t.create_grid(None, line(5000.0, -9000.0, 5000.0, 9000.0))?;
        let second = t.create_grid(None, line(-1000.0, -9000.0, -1000.0, 12_000.0))?;
        t.create_posts_at_grids(kind, l1, top, &[grid, first, second].into())
    });
    assert_eq!(made.unwrap().len(), 2);
}
