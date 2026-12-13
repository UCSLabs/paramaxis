//! Sloping roofs in a document, and walls that rise to meet them.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

const D45: Option<f64> = Some(std::f64::consts::FRAC_PI_4);

/// A roof over 10 × 6 m with its eaves at L2 (3000), sloping at 45° from the
/// long sides, with gables at x = 0 and x = 10 m.
fn gabled(p: &mut Project) -> ElementId {
    let corners = [(0.0, 0.0), (10e3, 0.0), (10e3, 6e3), (0.0, 6e3)];
    let boundary = Boundary {
        profile: None,
        bulges: vec![],
        loops: vec![corners.map(|(x, y)| Point2::new(x, y)).to_vec()],
        slopes: vec![vec![D45, None, D45, None]],
    };
    let (roofs, level) = (p.doc.types_in(Category::Roofs)[0], p.l2);
    p.doc
        .transact("Roof", |t| t.create_slab(roofs, level, 0.0, boundary))
        .unwrap()
}

/// A wall across the width of the roof, `x` along it.
fn gable_wall(p: &mut Project, x: f64) -> ElementId {
    let mut placement = p.placement(WallExtent::UpToLevel(p.l2));
    placement.line = line(x, 0.0, x, 6000.0);
    p.wall(&placement)
}

fn attach(p: &mut Project, wall: ElementId, to: Option<ElementId>) {
    p.doc
        .transact("Attach", |t| t.attach_top(wall, to))
        .unwrap();
}

#[test]
fn a_roof_knows_its_heights_and_quantities() {
    let mut p = project();
    let roof = gabled(&mut p);
    let shape = p.doc.slab_shape(roof).unwrap();
    let at = |x, y| shape.underside(Point2::new(x, y));
    let near = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 1e-6, "{a:?}");
    near(at(5000.0, 1000.0), 4000.0);
    near(at(5000.0, 5000.0), 4000.0);
    near(at(100.0, 3000.0), 6000.0);
    assert_eq!(at(-100.0, 3000.0), None);
    // 250 mm thick square to the slope, so more straight up.
    let upright = 250.0 * 2f64.sqrt();
    assert!((shape.top - 6000.0 - upright).abs() < 1e-6);
    assert!((shape.area() - 60e6 * 2f64.sqrt()).abs() < 1.0);
    assert!((shape.volume() - 60e6 * 2f64.sqrt() * 250.0).abs() < 1e3);
}

#[test]
fn an_attached_wall_rises_into_the_gable() {
    let mut p = project();
    let roof = gabled(&mut p);
    let wall = gable_wall(&mut p, 5000.0);
    let face = |p: &Project| p.doc.wall_shape(wall).unwrap().area();
    assert_eq!(face(&p), 18e6);
    attach(&mut p, wall, Some(roof));
    // A 3 m high triangle on a 6 m base is added to the top.
    assert!((face(&p) - 27e6).abs() < 1.0);
    let shape = p.doc.wall_shape(wall).unwrap();
    assert!((shape.highest() - 6000.0).abs() < 1e-6);
    let tops: Vec<_> = shape
        .pieces()
        .iter()
        .map(|s| s.top.map(f64::round))
        .collect();
    assert_eq!(tops, [[3000.0, 6000.0], [6000.0, 3000.0]]);

    attach(&mut p, wall, None);
    assert_eq!(face(&p), 18e6);
}

#[test]
fn walls_beyond_the_roof_keep_their_own_height_there() {
    let mut p = project();
    let roof = gabled(&mut p);
    let mut placement = p.placement(WallExtent::Up(2500.0));
    placement.line = line(5000.0, 0.0, 5000.0, 9000.0);
    let wall = p.wall(&placement);
    attach(&mut p, wall, Some(roof));
    let shape = p.doc.wall_shape(wall).unwrap();
    let last = shape.pieces().last().unwrap().clone();
    assert_eq!(last.top, [2500.0, 2500.0]);
    assert!((shape.area() - (27e6 + 3000.0 * 2500.0)).abs() < 1.0);
}

#[test]
fn openings_and_slopes_share_a_wall() {
    let mut p = project();
    let roof = gabled(&mut p);
    let wall = gable_wall(&mut p, 0.0);
    attach(&mut p, wall, Some(roof));
    let level = p.l1;
    p.doc
        .transact("Window", |t| {
            let family = t.load_family("Window", Category::Windows)?;
            let type_id = t.create_type(family, "A")?;
            t.place_opening(&OpeningPlacement {
                type_id,
                host: wall,
                level,
                along: 3000.0,
                sill: 3200.0,
                opens_out: false,
                hinge_far: false,
            })
        })
        .map(|_| ())
        .unwrap_err(); // above the wall's own height
    p.set(wall, BuiltIn::TopOffset, Value::Length(2000.0))
        .unwrap();
    let window = p.doc.transact("Window", |t| {
        let family = t.load_family("Window", Category::Windows)?;
        let type_id = t.create_type(family, "A")?;
        t.place_opening(&OpeningPlacement {
            type_id,
            host: wall,
            level,
            along: 3000.0,
            sill: 3200.0,
            opens_out: false,
            hinge_far: false,
        })
    });
    assert!(window.is_ok());
    let area = p.doc.wall_shape(wall).unwrap().area();
    assert!((area - (27e6 - 1.44e6)).abs() < 1.0, "{area}");
}

#[test]
fn the_model_follows_roofs_and_attachment() {
    let mut p = project();
    let roof = gabled(&mut p);
    let wall = gable_wall(&mut p, 5000.0);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let check = |model: &mut BuildingModel, p: &mut Project, why: &str| {
        let changes = p.doc.take_changes();
        let touched = model.update(&p.doc, Some(&changes));
        assert_eq!(*model.walls(), p.doc.wall_shapes(), "{why}");
        assert_eq!(
            model.walls()[&wall],
            p.doc.wall_shape(wall).unwrap(),
            "{why}"
        );
        assert!(touched.contains(&wall), "{why}");
    };
    attach(&mut p, wall, Some(roof));
    check(&mut model, &mut p, "attached");
    let shift = Transform::translation(0.0, 500.0);
    p.doc
        .transact("Move", |t| t.transform(&BTreeSet::from([roof]), &shift))
        .unwrap();
    check(&mut model, &mut p, "roof moved");
    p.doc.transact("Delete", |t| t.delete(roof)).unwrap();
    check(&mut model, &mut p, "roof deleted");
    assert_eq!(p.doc.attached_to(wall), Ok(None));
    p.doc.undo(1);
    check(&mut model, &mut p, "undone");
    assert_eq!(p.doc.attached_to(wall), Ok(Some(roof)));
}

#[test]
fn slopes_must_make_sense() {
    let mut p = project();
    let roof = gabled(&mut p);
    let good = p.doc.slab_boundary(roof).unwrap();
    let with = |slopes: Vec<Vec<Option<f64>>>| Boundary {
        profile: None,
        bulges: vec![],
        loops: good.loops.clone(),
        slopes,
    };
    let floors = p.doc.types_in(Category::Floors)[0];
    let level = p.l1;
    let floor = p
        .doc
        .transact("Floor", |t| t.create_slab(floors, level, 0.0, good.clone()));
    assert!(floor.is_err());
    for slopes in [
        vec![vec![D45; 3]],
        vec![vec![None; 4]],
        vec![vec![Some(0.0); 4]],
        vec![vec![Some(f64::NAN); 4]],
        vec![vec![Some(1.55); 4]],
        vec![vec![D45; 4], vec![]],
    ] {
        let edit = with(slopes);
        assert!(
            p.doc
                .transact("Edit", |t| t.set_slab_boundary(roof, edit))
                .is_err()
        );
    }
    let flat = Boundary::from(good.loops.clone());
    p.doc
        .transact("Flat", |t| t.set_slab_boundary(roof, flat))
        .unwrap();
    assert!(p.doc.slab_shape(roof).unwrap().faces.is_empty());
}

#[test]
fn walls_that_cross_under_a_roof_both_reach_it() {
    let mut p = project();
    let roof = gabled(&mut p);
    let across = gable_wall(&mut p, 5000.0);
    let mut placement = p.placement(WallExtent::UpToLevel(p.l2));
    placement.line = line(1000.0, 3000.0, 9000.0, 3000.0);
    let along = p.wall(&placement);
    for wall in [across, along] {
        attach(&mut p, wall, Some(roof));
    }
    let volume = |id| p.doc.wall_shape(id).unwrap().volume();
    let whole = volume(across);
    assert!((whole - 27e6 * 200.0).abs() < 1.0);
    // Under the ridge, less the thickness of the other.
    assert!((volume(along) - 7800.0 * 6000.0 * 200.0).abs() < 1.0);
    // The other way about, the ridge is inside the one that runs through.
    p.doc.transact("Thin", |t| t.delete(across)).unwrap();
    let across = gable_wall(&mut p, 5000.0);
    attach(&mut p, across, Some(roof));
    let volume = |id| p.doc.wall_shape(id).unwrap().volume();
    assert!((volume(along) - 8000.0 * 6000.0 * 200.0).abs() < 1.0);
    let left = 2900.0 * (3000.0 + 5900.0) / 2.0 * 2.0 * 200.0;
    let found = volume(across);
    assert!((found - left).abs() < 1.0, "{found} is not {left}");
}
