//! Fascias, gutters and slab edges.

mod common;

use std::collections::BTreeSet;

use common::{Project, project};
use paramaxis_core::*;

fn kind(p: &Project, category: Category, n: usize) -> ElementId {
    p.doc.types_in(category)[n]
}

fn rectangle(w: f64, d: f64) -> Loop {
    let corners = [(0.0, 0.0), (w, 0.0), (w, d), (0.0, d)];
    corners.map(|(x, y)| Point2::new(x, y)).to_vec()
}

/// With gables at either end, 8 by 6 metres.
fn gabled(angle: f64) -> Boundary {
    let slope = Some(angle.to_radians());
    Boundary {
        slopes: vec![vec![slope, None, slope, None]],
        ..vec![rectangle(8000.0, 6000.0)].into()
    }
}

fn add(p: &mut Project, category: Category, boundary: impl Into<Boundary>) -> ElementId {
    let (kind, level) = (kind(p, category, 0), p.l2);
    let made = p
        .doc
        .transact("Slab", |t| t.create_slab(kind, level, 0.0, boundary));
    made.unwrap()
}

fn run(p: &mut Project, kind: ElementId, host: ElementId, edges: &[usize]) -> Result<ElementId> {
    let edges = edges.iter().copied().collect();
    p.doc
        .transact("Edge", |t| t.create_edging(kind, host, &edges))
}

fn shape(p: &Project, id: ElementId) -> ComponentShape {
    BuildingModel::new(&p.doc).components()[&id].clone()
}

/// Low and high in x, then in y.
fn extent(shape: &ComponentShape) -> [f64; 4] {
    let points = || shape.prisms.iter().flat_map(|p| &p.outline);
    let range = |f: fn(&Point2) -> f64| {
        let all = || points().map(f);
        [
            all().fold(f64::MAX, f64::min),
            all().fold(f64::MIN, f64::max),
        ]
    };
    let ([a, b], [c, d]) = (range(|p| p.x), range(|p| p.y));
    [a, b, c, d]
}

fn near(a: &[f64], b: &[f64]) {
    let same = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    assert!(same && a.len() == b.len(), "{a:?} is not {b:?}");
}

fn volume(p: &Project, id: ElementId) -> f64 {
    match p.doc.parameter(id, BuiltIn::Volume).unwrap().value {
        Some(Value::Volume(v)) => v,
        other => panic!("{other:?}"),
    }
}

#[test]
fn boards_go_round_a_flat_roof_and_meet_at_its_corners() {
    let mut p = project();
    let roof = add(&mut p, Category::Roofs, vec![rectangle(8000.0, 6000.0)]);
    let board = kind(&p, Category::Fascias, 0);
    let made = run(&mut p, board, roof, &[0, 1, 2, 3]).unwrap();
    let built = shape(&p, made);
    assert_eq!(built.prisms.len(), 4);
    near(&extent(&built), &[-25.0, 8025.0, -25.0, 6025.0]);
    // Flush with the top, and no gaps or overlaps at the corners.
    let top = BuildingModel::new(&p.doc).slabs()[&roof].top;
    near(&[built.extent().0, built.extent().1], &[top - 225.0, top]);
    let ring = 8050.0 * 6050.0 - 8000.0 * 6000.0;
    assert!((volume(&p, made) / (ring * 225.0) - 1.0).abs() < 1e-9);

    // Alone, an edge ends square.
    let two = p
        .doc
        .transact("Edges", |t| t.set_edges_followed(made, &[0].into()));
    two.unwrap();
    near(&extent(&shape(&p, made)), &[0.0, 8000.0, -25.0, 0.0]);

    // Drawn the other way round, or round a hole, outside is still outside.
    let mut round = rectangle(8000.0, 6000.0);
    round.reverse();
    let hole = [
        (2000.0, 2000.0),
        (3000.0, 2000.0),
        (3000.0, 3000.0),
        (2000.0, 3000.0),
    ];
    let hole = hole.map(|(x, y)| Point2::new(x, y)).to_vec();
    let other = add(&mut p, Category::Roofs, vec![round, hole]);
    let all = run(&mut p, board, other, &[0, 1, 2, 3]).unwrap();
    near(&extent(&shape(&p, all)), &[-25.0, 8025.0, -25.0, 6025.0]);
    let inner = run(&mut p, board, other, &[4, 5, 6, 7]).unwrap();
    near(
        &extent(&shape(&p, inner)),
        &[2000.0, 3000.0, 2000.0, 3000.0],
    );
}

#[test]
fn boards_climb_gables_and_gutters_do_not() {
    let mut p = project();
    let roof = add(&mut p, Category::Roofs, gabled(45.0));
    let (board, gutter) = (
        kind(&p, Category::Fascias, 0),
        kind(&p, Category::Gutters, 0),
    );
    let made = run(&mut p, board, roof, &[0, 1]).unwrap();
    let built = shape(&p, made);
    // Up to the ridge and down again.
    assert_eq!(built.prisms.len(), 3);
    let slopes: Vec<_> = built.prisms.iter().map(|p| p.tilt.1.round()).collect();
    assert_eq!(slopes, [0.0, 1.0, -1.0]);
    let slab = BuildingModel::new(&p.doc).slabs()[&roof].clone();
    let (low, high) = (slab.bottom + slab.thickness - 225.0, slab.top);
    assert!((built.extent().1 - high).abs() < 0.01);
    assert!((built.prisms[0].low - low).abs() < 0.01);

    assert_eq!(p.doc.level_edges(roof).unwrap(), [0, 2].into());
    assert!(run(&mut p, gutter, roof, &[1]).is_err());
    assert!(run(&mut p, board, roof, &[0]).is_err(), "it has one");
    assert!(run(&mut p, board, roof, &[9]).is_err());
    assert!(run(&mut p, board, roof, &[]).is_err());
    let floor = add(&mut p, Category::Floors, vec![rectangle(900.0, 900.0)]);
    assert!(run(&mut p, board, floor, &[0]).is_err());

    // It goes outside the board, but not where there is none.
    let front = run(&mut p, gutter, roof, &[0]).unwrap();
    near(&extent(&shape(&p, front)), &[0.0, 8000.0, -150.0, -25.0]);
    let back = run(&mut p, gutter, roof, &[2]).unwrap();
    near(&extent(&shape(&p, back)), &[0.0, 8000.0, 6000.0, 6125.0]);
    let model = BuildingModel::new(&p.doc);
    let near_by = p
        .doc
        .edge_near(Category::Gutters, p.l2, Point2::new(4000.0, -30.0), 50.0);
    assert_eq!(near_by, Some((roof, 0)));
    assert!(model.components()[&back].prisms.len() > 10);
}

#[test]
fn floors_are_thicker_under_their_edges() {
    let mut p = project();
    let mut boundary: Boundary = vec![rectangle(8000.0, 6000.0)].into();
    boundary.bulges = vec![vec![0.0, 0.5, 0.0, 0.0]];
    let floor = add(&mut p, Category::Floors, boundary);
    let thick = kind(&p, Category::SlabEdges, 0);
    let made = run(&mut p, thick, floor, &[0, 1, 2, 3]).unwrap();
    let (built, slab) = (
        shape(&p, made),
        BuildingModel::new(&p.doc).slabs()[&floor].clone(),
    );
    near(
        &[built.extent().0, built.extent().1],
        &[slab.bottom - 300.0, slab.bottom],
    );
    let [left, right, ..] = extent(&built);
    let furthest = slab.loops[0].iter().map(|p| p.x).fold(0.0, f64::max);
    near(&[left, right], &[0.0, furthest]);
}

#[test]
fn they_follow_what_they_are_on() {
    let mut p = project();
    let roof = add(&mut p, Category::Roofs, gabled(30.0));
    let (board, gutter) = (
        kind(&p, Category::Fascias, 0),
        kind(&p, Category::Gutters, 1),
    );
    let boards = run(&mut p, board, roof, &[0, 2]).unwrap();
    let gutters = run(&mut p, gutter, roof, &[0]).unwrap();
    let one: BTreeSet<_> = [roof].into();
    let by = Transform::translation(1000.0, 0.0);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc.transact("Move", |t| t.transform(&one, &by)).unwrap();
    // Worked out again without being told of it.
    let changes = p.doc.take_changes();
    let touched = model.update(&p.doc, Some(&changes));
    assert!(touched.contains(&boards) && touched.contains(&gutters));
    let fresh = BuildingModel::new(&p.doc);
    assert_eq!(model.components(), fresh.components());
    near(
        &extent(&model.components()[&boards])[..2],
        &[1000.0, 9000.0],
    );

    // The front moves forward, the back gets a corner in it, and it starts
    // from another corner.
    let points = [
        (9000.0, 6000.0),
        (5000.0, 6000.0),
        (5000.0, 5000.0),
        (1000.0, 5000.0),
        (1000.0, -500.0),
        (9000.0, -500.0),
    ];
    let points = points.map(|(x, y)| Point2::new(x, y)).to_vec();
    p.doc
        .transact("Edit", |t| t.set_slab_boundary(roof, vec![points]))
        .unwrap();
    assert_eq!(p.doc.edges_followed(boards).unwrap(), (roof, &[0].into()));
    assert!(p.doc.edges_followed(gutters).is_err(), "its edge has gone");
    let wider = vec![
        [(0.0, 0.0), (9000.0, 0.0), (9000.0, 7000.0), (0.0, 7000.0)]
            .map(|(x, y)| Point2::new(x, y))
            .to_vec(),
    ];
    let copies = p
        .doc
        .transact("Copy", |t| {
            t.set_slab_boundary(roof, vec![rectangle(9000.0, 6000.0)])?;
            let edges = [2].into();
            match t.edges_followed(boards) {
                Ok(_) => t.set_edges_followed(boards, &edges)?,
                Err(_) => drop(t.create_edging(board, roof, &edges)?),
            }
            t.set_slab_boundary(roof, wider)?;
            t.copy(&one, &Transform::translation(0.0, 20_000.0))
        })
        .unwrap();
    let mut made = copies.into_iter();
    let copy = made
        .find(|id| p.doc.category(*id) == Ok(Category::Roofs))
        .unwrap();
    let on = p.doc.edgings_on(copy, Category::Fascias);
    assert_eq!(p.doc.edges_followed(on[0]).unwrap().1, &[2].into());
    near(
        &extent(&shape(&p, on[0])),
        &[0.0, 9000.0, 27_000.0, 27_025.0],
    );
    p.doc.transact("Delete", |t| t.delete(copy)).unwrap();
    assert!(p.doc.edges_followed(on[0]).is_err());
}
