//! Eaves cut square to a slope, and the ends of fascias that go round corners.

mod common;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// A roof 8 m by 6 m, rising from some of its sides.
fn roof(p: &mut Project, slopes: [Option<f64>; 4]) -> ElementId {
    let outline = vec![
        at(0.0, 0.0),
        at(8000.0, 0.0),
        at(8000.0, 6000.0),
        at(0.0, 6000.0),
    ];
    let slopes = slopes.map(|s| s.map(f64::to_radians)).to_vec();
    let (l2, kind) = (p.l2, p.doc.types_in(Category::Roofs)[0]);
    let boundary = Boundary {
        loops: vec![outline],
        slopes: vec![slopes],
        ..Boundary::default()
    };
    p.doc
        .transact("Roof", |t| t.create_slab(kind, l2, 0.0, boundary))
        .unwrap()
}

fn square(p: &mut Project, roof: ElementId) {
    let to = Value::Choice(RafterCut::Square.name().into());
    p.doc
        .transact("Cut", |t| t.set_parameter(roof, BuiltIn::RafterCut, to))
        .unwrap();
}

fn extent(loops: &[Loop]) -> [f64; 4] {
    let all = || loops.iter().flatten();
    let xs = || all().map(|p| p.x);
    let ys = || all().map(|p| p.y);
    [
        xs().fold(f64::MAX, f64::min),
        xs().fold(f64::MIN, f64::max),
        ys().fold(f64::MAX, f64::min),
        ys().fold(f64::MIN, f64::max),
    ]
}

fn near(a: &[f64], b: &[f64]) {
    let same = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    assert!(same && a.len() == b.len(), "{a:?} is not {b:?}");
}

/// Every corner of the top has to be as high in each face that has it.
fn fits(slab: &SlabShape) {
    let mut tops: Vec<(Point2, f64)> = vec![];
    for face in &slab.faces {
        for (p, z) in face.corners_up(slab.thickness) {
            for (q, other) in &tops {
                if (p.x - q.x).hypot(p.y - q.y) < 0.1 {
                    assert!((z - other).abs() < 0.1, "{p:?}: {z} and {other}");
                }
            }
            tops.push((p, z));
        }
    }
}

#[test]
fn square_eaves_go_out_at_the_top_and_gables_stay() {
    let mut p = project();
    let id = roof(&mut p, [Some(45.0), None, Some(45.0), None]);
    let before = p.doc.slab_shape(id).unwrap();
    near(&extent(&before.top_loops()), &[0.0, 8000.0, 0.0, 6000.0]);
    square(&mut p, id);
    let slab = p.doc.slab_shape(id).unwrap();
    // At 45 degrees, half of how thick it is measured upright.
    let far = slab.thickness / 2.0;
    near(
        &extent(&slab.top_loops()),
        &[0.0, 8000.0, -far, 6000.0 + far],
    );
    assert_eq!(slab.loops, before.loops, "its underside is as drawn");
    fits(&slab);
    // A triangle more along each of the two eaves.
    let more = 2.0 * 8000.0 * far * slab.thickness / 2.0;
    assert!(((slab.volume() - before.volume()) / more - 1.0).abs() < 1e-6);
    // Its end is at right angles to its slope.
    let face = &slab.faces[0];
    let (foot, top) = (&face.corners, face.corners_up(slab.thickness));
    let i = foot.iter().position(|(p, _)| p.y.abs() < 0.1).unwrap();
    let rise = top[i].1 + slab.thickness - foot[i].1;
    let out = (top[i].0.x - foot[i].0.x).hypot(top[i].0.y - foot[i].0.y);
    assert!((rise - out).abs() < 0.01, "{rise} {out}");
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.slab_shape(id).unwrap().faces, slab.faces);
}

#[test]
fn hips_stay_closed_even_between_different_slopes() {
    for slopes in [[30.0; 4], [30.0, 45.0, 30.0, 20.0]] {
        let mut p = project();
        let id = roof(&mut p, slopes.map(Some));
        square(&mut p, id);
        let slab = p.doc.slab_shape(id).unwrap();
        fits(&slab);
        let [left, right, front, back] = extent(&slab.top_loops());
        assert!(left < -10.0 && right > 8010.0 && front < -10.0 && back > 6010.0);
    }
    // A flat one has no slope to be square to.
    let mut p = project();
    let (l2, kind) = (p.l2, p.doc.types_in(Category::Roofs)[0]);
    let outline = vec![at(0.0, 0.0), at(900.0, 0.0), at(900.0, 900.0)];
    let flat = p
        .doc
        .transact("Flat", |t| t.create_slab(kind, l2, 0.0, vec![outline]));
    assert!(p.doc.parameter(flat.unwrap(), BuiltIn::RafterCut).is_err());
}

#[test]
fn fascias_lie_against_square_eaves_and_gutters_hang_beyond() {
    let mut p = project();
    let id = roof(&mut p, [Some(45.0), None, Some(45.0), None]);
    square(&mut p, id);
    let [board, gutter] = [Category::Fascias, Category::Gutters].map(|c| p.doc.types_in(c)[0]);
    let made = p.doc.transact("Run", |t| {
        let board = t.create_edging(board, id, &[0].into())?;
        Ok([board, t.create_edging(gutter, id, &[2].into())?])
    });
    let [board, gutter] = made.unwrap();
    let model = BuildingModel::new(&p.doc);
    let slab = &model.slabs()[&id];
    let far = slab.thickness / 2.0;
    let built = &model.components()[&board].prisms[0];
    let top = built.top.as_ref().expect("it leans");
    // Its back is on the cut: at the top as far out, and at the foot further in.
    let back = |l: &Loop| extent(std::slice::from_ref(l))[3];
    assert!((back(top) + far).abs() < 0.01, "{}", back(top));
    let tall = built.high - built.low;
    assert!((back(&built.outline) - (tall - far)).abs() < 0.01);
    assert!((built.high - (slab.bottom + far)).abs() < 0.01);
    // A gutter stays level, with its back where the top ends.
    let hung = &model.components()[&gutter].prisms;
    let outlines: Vec<Loop> = hung.iter().map(|p| p.outline.clone()).collect();
    assert!(hung.iter().all(|p| p.top.is_none()));
    assert!((extent(&outlines)[2] - (6000.0 + far)).abs() < 0.01);
}

#[test]
fn returns_go_round_the_corner_at_free_ends() {
    let mut p = project();
    let id = roof(&mut p, [Some(30.0), None, Some(30.0), None]);
    let kind = p.doc.types_in(Category::Fascias)[0];
    let board = p
        .doc
        .transact("Run", |t| t.create_edging(kind, id, &[0].into()))
        .unwrap();
    let shape = |p: &Project| BuildingModel::new(&p.doc).components()[&board].clone();
    assert_eq!(shape(&p).prisms.len(), 1);
    let set = |p: &mut Project, to: f64| {
        let to = Value::Length(to);
        p.doc.transact("Return", |t| {
            t.set_parameter(board, BuiltIn::ReturnLength, to)
        })
    };
    set(&mut p, 400.0).unwrap();
    let built = shape(&p);
    assert_eq!(built.prisms.len(), 3);
    let outlines: Vec<Loop> = built.prisms.iter().map(|p| p.outline.clone()).collect();
    near(&extent(&outlines), &[-25.0, 8025.0, -25.0, 400.0]);
    // Level, and as high as what it carries on from.
    assert!(built.prisms.iter().all(|p| p.tilt == (0.0, 0.0)));
    let heights: Vec<_> = built.prisms.iter().map(|p| p.high).collect();
    near(&heights, &[heights[0]; 3]);
    assert!(set(&mut p, -5.0).is_err());
    // Where it meets a board up the gable there is nothing to return.
    let edges = [0, 1, 2, 3].into();
    p.doc
        .transact("All", |t| t.set_edges_followed(board, &edges))
        .unwrap();
    assert_eq!(shape(&p).prisms.len(), 6);
}
