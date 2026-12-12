mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

fn wall(p: &mut Project, l: Line2) -> ElementId {
    let mut placement = p.placement(WallExtent::Up(3000.0));
    placement.line = l;
    p.wall(&placement)
}

/// So that a wall leans by 300 mm in its 3 m.
fn tenth() -> Value {
    Value::Angle(0.1_f64.atan())
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

/// Least and most x and y.
fn bounds(points: &[Point2]) -> [f64; 4] {
    let none = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    points.iter().fold(none, |b, p| {
        [b[0].min(p.x), b[1].max(p.x), b[2].min(p.y), b[3].max(p.y)]
    })
}

#[test]
fn a_wall_leans_towards_its_exterior() {
    let mut p = project();
    let id = wall(&mut p, line(0.0, 0.0, 5000.0, 0.0));
    p.set(id, BuiltIn::Slant, tenth()).unwrap();
    let model = BuildingModel::new(&p.doc);
    let parts = &model.components()[&id].prisms;
    assert_eq!(parts.len(), 1);
    // Its exterior faces north.
    let foot = bounds(&parts[0].outline);
    let top = bounds(parts[0].top_outline());
    assert_eq!(foot.map(f64::round), [0.0, 5000.0, -100.0, 100.0]);
    assert_eq!(top.map(f64::round), [0.0, 5000.0, 200.0, 400.0]);
    // A plan cut half way up shows it half way over.
    let cut = model.walls()[&id].outlines_at(1500.0);
    assert_eq!(bounds(&cut[0]).map(f64::round), [0.0, 5000.0, 50.0, 250.0]);
    // It takes as much to build, but its faces are a little longer.
    assert_eq!(
        p.value(id, BuiltIn::Volume),
        Value::Volume(5000.0 * 200.0 * 3000.0)
    );
    match p.value(id, BuiltIn::Area) {
        Value::Area(a) => near(a / 15e6, 1.01_f64.sqrt()),
        other => panic!("{other:?}"),
    }
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(BuildingModel::new(&again).components(), model.components());
    assert!(p.set(id, BuiltIn::Slant, Value::Angle(1.2)).is_err());
}

#[test]
fn corners_meet_all_the_way_up() {
    let mut p = project();
    // Two sides of a room with their exteriors outwards, one of them upright.
    let south = wall(&mut p, line(5000.0, 0.0, 0.0, 0.0));
    let west = wall(&mut p, line(0.0, 0.0, 0.0, 4000.0));
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.set(south, BuiltIn::Slant, tenth()).unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert_eq!(model.components(), BuildingModel::new(&p.doc).components());
    // The south wall slides along the face of the upright one, which grows
    // longer as it goes up to meet it.
    let upright = &model.components()[&west].prisms[0];
    near(bounds(&upright.outline)[2], -100.0);
    near(bounds(upright.top_outline())[2], -400.0);
    let parts = &model.components()[&south].prisms[0];
    near(bounds(&parts.outline)[0], bounds(parts.top_outline())[0]);
    near(bounds(parts.top_outline())[2], -400.0);

    p.set(west, BuiltIn::Slant, tenth()).unwrap();
    let model = BuildingModel::new(&p.doc);
    for id in [south, west] {
        for prism in &model.components()[&id].prisms {
            for up in [0.0, 1000.0, 3000.0] {
                // The outer corner is on both of the outer faces.
                let [x, _, y, _] = bounds(&prism.outline_at(up));
                near(x, -100.0 - up / 10.0);
                near(y, -100.0 - up / 10.0);
            }
        }
    }
}

#[test]
fn openings_lean_with_their_wall() {
    let mut p = project();
    let id = wall(&mut p, line(0.0, 0.0, 5000.0, 0.0));
    let l1 = p.l1;
    p.doc
        .transact("Door", |t| {
            starter::load_families(t, Category::Doors)?;
            t.place_opening(&OpeningPlacement {
                type_id: t.types_in(Category::Doors)[0],
                host: id,
                level: l1,
                along: 2500.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            })?;
            t.set_parameter(id, BuiltIn::Slant, tenth())
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    // Either side and over the door, with the leaf by itself.
    let parts = &model.components()[&id].prisms;
    assert_eq!(parts.len(), 3, "{parts:?}");
    let doors = model.components().values();
    let doors: Vec<_> = doors.filter(|c| c.category == Category::Doors).collect();
    assert_eq!(doors.len(), 1);
    let leaf = &doors[0].prisms[0];
    near(
        bounds(leaf.top_outline())[2],
        bounds(&leaf.outline)[2] + (leaf.high - leaf.low) / 10.0,
    );
    let over = parts.iter().find(|q| q.low > 2000.0).unwrap();
    near(bounds(&over.outline)[2], -100.0 + over.low / 10.0);
}

#[test]
fn what_cannot_slant_says_so() {
    let mut p = project();
    let curved = wall(
        &mut p,
        Line2::arc(Point2::new(0.0, 0.0), Point2::new(4000.0, 0.0), 0.4),
    );
    let why = p.set(curved, BuiltIn::Slant, tenth()).unwrap_err();
    assert!(why.to_string().contains("cannot slant"), "{why}");
}

#[test]
fn leaning_walls_clash_where_they_are() {
    let mut p = project();
    let id = wall(&mut p, line(0.0, 0.0, 5000.0, 0.0));
    let (l1, kind) = (p.l1, p.doc.types_in(Category::Ducts)[0]);
    let system = p.doc.systems()[0];
    // High up and beside it, which only a leaning wall would reach.
    let ends = [2600.0, 2600.0].into_iter().zip([1000.0, 4000.0]);
    let ends: Vec<_> = ends.map(|(z, x)| (Point2::new(x, 350.0), z)).collect();
    p.doc
        .transact("Duct", |t| {
            t.create_run(kind, l1, system, [ends[0], ends[1]], [100.0; 2])
        })
        .unwrap();
    let sides = [Category::Walls, Category::Ducts].map(|c| BTreeSet::from([c]));
    let count = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        model.clashes(&p.doc, &sides[0], &sides[1]).len()
    };
    assert_eq!(count(&p), 0);
    p.set(id, BuiltIn::Slant, tenth()).unwrap();
    assert_eq!(count(&p), 1);
}

#[test]
fn masses_taper_and_so_do_their_buildings() {
    let mut p = project();
    let l1 = p.l1;
    let square = [(0.0, 0.0), (8000.0, 0.0), (8000.0, 8000.0), (0.0, 8000.0)];
    let square = square.map(|(x, y)| Point2::new(x, y)).to_vec();
    let mass = p
        .doc
        .transact("Mass", |t| t.create_mass(l1, square, 6000.0))
        .unwrap();
    p.set(mass, BuiltIn::TopSize, Value::Number(50.0)).unwrap();
    match p.value(mass, BuiltIn::Volume) {
        // A frustum: a third of the height by the areas and their mean.
        Value::Volume(v) => near(v / 1e9, 6.0 / 3.0 * (64.0 + 32.0 + 16.0)),
        other => panic!("{other:?}"),
    }
    // The floor half way up is three quarters as wide.
    match p.value(mass, BuiltIn::GrossFloorArea) {
        Value::Area(a) => near(a / 1e6, 64.0 + 36.0),
        other => panic!("{other:?}"),
    }
    let kind = p.doc.default_wall_type();
    let walls = p
        .doc
        .transact("Walls", |t| t.walls_from_mass(mass, kind))
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let mut all = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    for id in &walls {
        let prisms = &model.components()[id].prisms;
        let b = bounds(prisms[0].top_outline());
        all = [
            all[0].min(b[0]),
            all[1].max(b[1]),
            all[2].min(b[2]),
            all[3].max(b[3]),
        ];
    }
    for (found, wanted) in all.into_iter().zip([2000.0, 6000.0, 2000.0, 6000.0]) {
        near(found, wanted);
    }
}
