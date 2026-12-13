//! Roofs drawn from the side.

mod common;
use common::*;
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// Across the south side of a 6 by 10 m building, with the roof going north.
fn roof(p: &mut Project, points: &[(f64, f64)], curved: bool) -> Result<ElementId> {
    let (kind, l2) = (p.doc.types_in(Category::Roofs)[0], p.l2);
    let points: Vec<_> = points.iter().map(|(x, z)| at(*x, *z)).collect();
    let across = line(0.0, 0.0, 1000.0, 0.0);
    p.doc.transact("Roof", |t| {
        t.create_extruded_roof(kind, l2, across, &points, 10_000.0, curved)
    })
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

#[test]
fn a_roof_follows_the_shape_drawn() {
    let mut p = project();
    // Up steeply, flat along the top, and gently down, drawn backwards.
    let shape = [
        (6000.0, 0.0),
        (3000.0, 1000.0),
        (1000.0, 1000.0),
        (0.0, 0.0),
    ];
    let id = roof(&mut p, &shape, false).unwrap();
    let model = BuildingModel::new(&p.doc);
    let slab = &model.slabs()[&id];
    let z = p.doc.elevation(p.l2).unwrap();
    assert_eq!(slab.faces.len(), 3);
    for (x, up) in [(500.0, 500.0), (2000.0, 1000.0), (4500.0, 500.0)] {
        near(slab.underside(at(x, 5000.0)).unwrap() - z, up);
    }
    assert_eq!(slab.underside(at(2000.0, 10_001.0)), None);
    // Measured along each slope.
    let area = 10_000.0 * (1000.0 * 2.0_f64.sqrt() + 2000.0 + 3000.0_f64.hypot(1000.0));
    assert!((slab.area() / area - 1.0).abs() < 1e-9);
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(BuildingModel::new(&again).slabs(), model.slabs());
}

#[test]
fn curves_go_through_the_points_drawn() {
    let mut p = project();
    let shape = [(0.0, 0.0), (3000.0, 1500.0), (6000.0, 0.0)];
    let id = roof(&mut p, &shape, true).unwrap();
    let model = BuildingModel::new(&p.doc);
    let slab = &model.slabs()[&id];
    let z = p.doc.elevation(p.l2).unwrap();
    assert!(slab.faces.len() > 8, "{}", slab.faces.len());
    let under = |x: f64| slab.underside(at(x, 5000.0)).unwrap() - z;
    // A circle of 3750 mm, whose middle is 2250 mm under the eaves.
    for x in [500.0, 1500.0, 2900.0, 4000.0, 5900.0] {
        let round = (3750.0_f64.powi(2) - (x - 3000.0_f64).powi(2)).sqrt() - 2250.0;
        assert!(
            (under(x) - round).abs() < 15.0,
            "{} is not {round}",
            under(x)
        );
    }
    // Walls can follow it.
    let mut placement = p.placement(WallExtent::Up(3000.0));
    placement.line = line(0.0, 5000.0, 6000.0, 5000.0);
    let wall = p.wall(&placement);
    p.doc
        .transact("Attach", |t| t.attach_top(wall, Some(id)))
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    assert!((model.walls()[&wall].top_at(3000.0) - z - 1500.0).abs() < 15.0);
}

#[test]
fn it_moves_turns_and_mirrors_whole() {
    let mut p = project();
    let id = roof(&mut p, &[(0.0, 0.0), (6000.0, 2000.0)], false).unwrap();
    let z = p.doc.elevation(p.l2).unwrap();
    let under = |p: &Project, x, y| {
        let model = BuildingModel::new(&p.doc);
        model.slabs()[&id].underside(at(x, y)).unwrap() - z
    };
    near(under(&p, 1500.0, 1000.0), 500.0);
    // Mirrored about a line that runs north, so that it falls to the east.
    let mirror = Transform::mirror(line(0.0, 0.0, 0.0, 1000.0)).unwrap();
    let ids = [id].into_iter().collect();
    p.doc
        .transact("Mirror", |t| t.transform(&ids, &mirror))
        .unwrap();
    near(under(&p, -1500.0, 1000.0), 500.0);
    // A wider footprint carries on at the same slope.
    let mut boundary = p.doc.slab_boundary(id).unwrap();
    boundary.loops = vec![vec![
        at(-9000.0, 0.0),
        at(0.0, 0.0),
        at(0.0, 3000.0),
        at(-3000.0, 3000.0),
        at(-3000.0, 5000.0),
        at(-9000.0, 5000.0),
    ]];
    p.doc
        .transact("Edit", |t| t.set_slab_boundary(id, boundary))
        .unwrap();
    near(under(&p, -7500.0, 4000.0), 2500.0);
}

#[test]
fn shapes_that_cannot_be_built_say_why() {
    let mut p = project();
    let mut why = |points: &[(f64, f64)]| roof(&mut p, points, false).unwrap_err().to_string();
    assert!(why(&[(0.0, 0.0)]).contains("width"));
    // Back on itself, and too steep.
    assert!(
        why(&[
            (0.0, 0.0),
            (4000.0, 1000.0),
            (3000.0, 2000.0),
            (6000.0, 0.0)
        ])
        .contains("80")
    );
    assert!(why(&[(0.0, 0.0), (100.0, 3000.0), (6000.0, 3000.0)]).contains("80"));
}
