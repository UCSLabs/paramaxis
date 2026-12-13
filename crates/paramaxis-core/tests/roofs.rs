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

/// An opening in the south side of a roof, or where it is said to be.
fn opening(p: &mut Project, host: ElementId, y: f64, is_square: bool) -> Result<ElementId> {
    let corners = [(1e3, y), (2e3, y), (2e3, y + 1e3), (1e3, y + 1e3)];
    let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
    let through = Through { host, is_square };
    p.doc.transact("Opening", |t| {
        t.create_opening_through(through, vec![outline])
    })
}

#[test]
fn openings_go_through_one_roof_and_square_to_it() {
    let mut p = project();
    let (roof, other) = (gabled(&mut p), gabled(&mut p));
    let whole = p.doc.slab_shape(other).unwrap();
    let straight = opening(&mut p, roof, 1000.0, false).unwrap();
    let under = |p: &Project, y| {
        p.doc
            .slab_shape(roof)
            .unwrap()
            .covers(Point2::new(1500.0, y))
    };
    assert!(!under(&p, 1100.0) && under(&p, 2100.0));
    assert_eq!(p.doc.slab_shape(other).unwrap(), whole, "only the one");
    let missing = whole.volume() - p.doc.slab_shape(roof).unwrap().volume();
    let upright = 250.0 * 2f64.sqrt();
    assert!((missing - 1e6 * upright).abs() < 1e3, "{missing}");

    // Square to 45 degrees, it is further up the slope underneath, by half of
    // the thickness straight up.
    p.doc
        .transact("Square", |t| {
            t.set_parameter(straight, BuiltIn::SquareToSlope, Value::YesNo(true))
        })
        .unwrap();
    assert!(under(&p, 1100.0) && !under(&p, 2100.0) && under(&p, 2200.0));
    let shape = p.doc.slab_shape(roof).unwrap();
    assert!((whole.volume() - shape.volume() - 1e6 * upright).abs() < 1e3);
    let tops = shape
        .faces
        .iter()
        .flat_map(|f| f.corners_up(shape.thickness));
    let tops: Vec<_> = tops.filter(|(q, _)| (q.x - 1000.0).abs() < 0.1).collect();
    for y in [1000.0, 2000.0] {
        let there = tops.iter().find(|(q, _)| (q.y - y).abs() < 0.1);
        assert!((there.unwrap().1 - y).abs() < 0.1, "{tops:?}");
    }

    // Not where it would come out past the ridge or the eaves, or nowhere.
    for y in [2500.0, 2900.0, 9000.0, 1900.0] {
        assert!(opening(&mut p, roof, y, true).is_err(), "{y}");
    }
    assert!(opening(&mut p, roof, 2500.0, false).is_ok());
    assert!(opening(&mut p, roof, 9000.0, false).is_err());

    // The model keeps up with the roof, which takes its openings along.
    let mut model = BuildingModel::new(&p.doc);
    p.doc
        .transact("Move", |t| {
            t.transform(&BTreeSet::from([roof]), &Transform::translation(20e3, 0.0))?;
            t.set_slab_offset(roof, 500.0)
        })
        .unwrap();
    // Told only of the roof, as the app does.
    model.update(&p.doc, Some(&BTreeSet::from([roof])));
    let fresh = BuildingModel::new(&p.doc);
    assert_eq!(model.slabs(), fresh.slabs());
    assert_eq!(model.shafts(), fresh.shafts());
    let moved = &model.slabs()[&roof];
    assert!(!moved.covers(Point2::new(21_500.0, 1500.0)));
    assert!((model.shafts()[&straight].bottom - 3500.0).abs() < 1e-6);

    // A copy has its own, and they go when it does.
    let count = |p: &Project| BuildingModel::new(&p.doc).shafts().len();
    let copies = p
        .doc
        .transact("Copy", |t| {
            let away = Transform::translation(0.0, 20e3);
            t.copy(&BTreeSet::from([roof]), &away)
        })
        .unwrap();
    assert_eq!((copies.len(), count(&p)), (3, 4));
    let copy = copies.iter().find(|c| p.doc.slab_shape(**c).is_ok());
    let shape = p.doc.slab_shape(*copy.unwrap()).unwrap();
    assert!(!shape.covers(Point2::new(21_500.0, 21_500.0)));
    p.doc.transact("Delete", |t| t.delete(roof)).unwrap();
    assert_eq!(count(&p), 2);
    assert!(Document::from_file(&p.doc.to_file()).is_ok());
}

#[test]
fn layers_of_a_roof_follow_an_opening_that_leans() {
    let mut p = project();
    let roof = gabled(&mut p);
    let kind = p.doc.types_in(Category::Roofs)[0];
    p.doc
        .transact("Layers", |t| {
            let half = || Layer::new(LayerFunction::Structure, 125.0);
            let core = vec![half(), half()];
            t.set_structure(kind, WallStructure::new(vec![], core, vec![])?)
        })
        .unwrap();
    opening(&mut p, roof, 1000.0, true).unwrap();
    let shape = p.doc.slab_shape(roof).unwrap();
    let layers = shape.each_layer();
    assert_eq!(layers.len(), 2);
    // The lower one starts where the whole does, and the upper half way out.
    let first = |s: &SlabShape| {
        let inner = s.loops.iter().flatten().filter(|q| q.x > 1.0 && q.x < 9e3);
        inner.map(|q| q.y).fold(f64::INFINITY, f64::min)
    };
    let lean = 250.0 * 2f64.sqrt() / 2.0;
    assert!((first(&layers[1].0) - 1000.0 - lean).abs() < 0.1);
    assert!((first(&layers[0].0) - 1000.0 - lean / 2.0).abs() < 0.1);
}

/// A wall across the roof that comes out through it, 7 m high.
fn dormer_wall(p: &mut Project) -> ElementId {
    let mut placement = p.placement(WallExtent::UpToLevel(p.l2));
    placement.line = line(5000.0, 0.0, 5000.0, 6000.0);
    let wall = p.wall(&placement);
    p.doc
        .transact("Height", |t| {
            t.set_wall_top(wall, TopConstraint::Unconnected { height: 7000.0 })
        })
        .unwrap();
    wall
}

#[test]
fn a_wall_stands_on_a_roof() {
    let mut p = project();
    let roof = gabled(&mut p);
    let wall = dormer_wall(&mut p);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let stand = |p: &mut Project, to| {
        p.doc
            .transact("Stand", |t| t.attach_base(wall, to))
            .unwrap();
    };
    stand(&mut p, Some(roof));
    let upright = 250.0 * 2f64.sqrt();
    // All but what is under the top of the roof.
    let left = 42e6 - (3000.0 + upright) * 6000.0 - 9e6;
    let shape = p.doc.wall_shape(wall).unwrap();
    assert!((shape.area() - left).abs() < 1.0, "{}", shape.area());
    assert!((shape.foot_at(1000.0) - 4000.0 - upright).abs() < 1e-6);
    assert_eq!(p.doc.slabs_in_line(wall), [roof]);

    // Below the roof there is none of it, and part way up only its two ends.
    assert!(shape.outlines_at(1000.0).is_empty());
    let cut = shape.outlines_at(5000.0);
    let length = |o: &Vec<Point2>| {
        let ys = || o.iter().map(|p| p.y);
        ys().fold(f64::MIN, f64::max) - ys().fold(f64::MAX, f64::min)
    };
    let lengths: Vec<_> = cut.iter().map(length).collect();
    assert_eq!(cut.len(), 2);
    let expected = 2000.0 - upright;
    assert!(
        lengths.iter().all(|l| (l - expected).abs() < 1e-6),
        "{lengths:?}"
    );

    // Moving the roof moves it, also when only what changed is looked at.
    let update = |p: &mut Project, model: &mut BuildingModel| {
        let changed = p.doc.take_changes();
        model.update(&p.doc, Some(&changed));
        assert_eq!(model.walls()[&wall], p.doc.wall_shape(wall).unwrap());
        model.walls()[&wall].area()
    };
    assert!((update(&mut p, &mut model) - left).abs() < 1.0);
    p.doc
        .transact("Up", |t| t.set_slab_offset(roof, 100.0))
        .unwrap();
    assert!((update(&mut p, &mut model) - left + 0.6e6).abs() < 1.0);
    p.doc.transact("Delete", |t| t.delete(roof)).unwrap();
    assert_eq!(p.doc.stands_on(wall).unwrap(), None);
    assert_eq!(update(&mut p, &mut model), 42e6);
}

#[test]
fn a_wall_that_the_roof_passes_stops_where_they_meet() {
    let mut p = project();
    let roof = gabled(&mut p);
    let wall = dormer_wall(&mut p);
    let height = 5000.0 + 250.0 * 2f64.sqrt();
    p.doc
        .transact("Lower", |t| {
            t.set_wall_top(wall, TopConstraint::Unconnected { height })?;
            t.attach_base(wall, Some(roof))
        })
        .unwrap();
    // A triangle 2 m each way at either end, and nothing under the ridge.
    let area = p.doc.wall_shape(wall).unwrap().area();
    assert!((area - 4e6).abs() < 1.0, "{area}");
}

#[test]
fn a_wall_goes_down_to_what_it_stands_on() {
    let mut p = project();
    let wall = gable_wall(&mut p, 5000.0);
    let (floors, level) = (p.doc.types_in(Category::Floors)[0], p.l1);
    let corners = [(0.0, 0.0), (10e3, 0.0), (10e3, 6e3), (0.0, 6e3)];
    let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
    let floor = p
        .doc
        .transact("Floor", |t| {
            let floor = t.create_slab(floors, level, -500.0, vec![outline])?;
            t.attach_base(wall, Some(floor))?;
            Ok(floor)
        })
        .unwrap();
    let top = p.doc.slab_shape(floor).unwrap().top;
    let shape = p.doc.wall_shape(wall).unwrap();
    assert_eq!(shape.geometry.base_elevation, top);
    assert!((shape.area() - (3000.0 - top) * 6000.0).abs() < 1.0);
}

/// A gabled roof from the eaves side of the main one, with its ridge running
/// back into that, and a front and two sides under it. They are 3 m apart at
/// their middles and the front is 1 m back from the eaves.
fn dormer_parts(p: &mut Project, back: f64) -> (ElementId, [ElementId; 3]) {
    let placement = p.placement(WallExtent::Up(5000.0));
    let (roofs, level) = (p.doc.types_in(Category::Roofs)[0], p.l2);
    let corners = [
        (3300.0, 800.0),
        (6700.0, 800.0),
        (6700.0, back),
        (3300.0, back),
    ];
    let slope = Some(0.5);
    let boundary = Boundary {
        profile: None,
        bulges: vec![],
        loops: vec![corners.map(|(x, y)| Point2::new(x, y)).to_vec()],
        slopes: vec![vec![None, slope, None, slope]],
    };
    p.doc
        .transact("Parts", |t| {
            let roof = t.create_slab(roofs, level, 1800.0, boundary)?;
            let mut wall = |x: f64, y: f64, to: f64, up: f64| {
                let line = line(x, y, to, up);
                t.create_wall(&WallPlacement { line, ..placement })
            };
            let walls = [
                wall(3500.0, 1000.0, 3500.0, 2800.0)?,
                wall(3500.0, 1000.0, 6500.0, 1000.0)?,
                wall(6500.0, 1000.0, 6500.0, 2800.0)?,
            ];
            Ok((roof, walls))
        })
        .unwrap()
}

#[test]
fn a_roof_stops_at_another() {
    // The ridge of the small one is under that of the main one, so that it only
    // comes out in front, however far back it was drawn.
    let mut areas = vec![];
    for back in [4000.0, 4800.0] {
        let mut p = project();
        let main = gabled(&mut p);
        let (small, _) = dormer_parts(&mut p, back);
        let mut model = BuildingModel::new(&p.doc);
        p.doc.take_changes();
        let whole = p.doc.slab_shape(small).unwrap();
        p.doc
            .transact("Join", |t| t.join_roof(small, Some(main)))
            .unwrap();
        let shape = p.doc.slab_shape(small).unwrap();
        assert!(shape.area() < whole.area());
        assert_eq!((shape.regions().len(), shape.loops[0].len()), (1, 5));
        // Along the ridge, up to where the tops are level with each other.
        let thick = |id| {
            let s = p.doc.slab_shape(id).unwrap();
            s.thickness
        };
        let ridge = 4800.0 + 1700.0 * 0.5f64.tan() + thick(small);
        let meets = ridge - 3000.0 - thick(main);
        let covers = |y: f64| shape.covers(Point2::new(5000.0, y));
        assert!(covers(meets - 5.0) && !covers(meets + 5.0), "{meets}");
        areas.push(shape.area());

        let changed = p.doc.take_changes();
        model.update(&p.doc, Some(&changed));
        assert_eq!(model.slabs()[&small], shape);
        // It goes back and forth as the main one goes down and up.
        p.doc
            .transact("Up", |t| t.set_slab_offset(main, 200.0))
            .unwrap();
        let changed = p.doc.take_changes();
        model.update(&p.doc, Some(&changed));
        assert!(model.slabs()[&small].area() < shape.area());

        let refused = p.doc.transact("Both", |t| t.join_roof(main, Some(small)));
        assert!(refused.is_err());
        p.doc.transact("Delete", |t| t.delete(main)).unwrap();
        assert_eq!(p.doc.slab_shape(small).unwrap(), whole);
    }
    assert!((areas[0] - areas[1]).abs() < 10.0, "{areas:?}");
}

#[test]
fn a_dormer_is_made_of_a_small_roof_and_its_walls() {
    let mut p = project();
    let main = gabled(&mut p);
    let (small, walls) = dormer_parts(&mut p, 4000.0);
    let inner = gable_wall(&mut p, 1000.0);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let opening = p
        .doc
        .transact("Dormer", |t| t.create_dormer(main, small))
        .unwrap();
    for wall in walls {
        assert_eq!(p.doc.attached_to(wall), Ok(Some(small)));
        assert_eq!(p.doc.stands_on(wall), Ok(Some(main)));
    }
    assert_eq!(p.doc.stands_on(inner), Ok(None));
    // Inside the walls, and back to where the undersides meet.
    let outline = &p.doc.slab_boundary(opening).unwrap().loops[0];
    let range = |of: fn(&Point2) -> f64| {
        let all = || outline.iter().map(of);
        (
            all().fold(f64::MAX, f64::min),
            all().fold(f64::MIN, f64::max),
        )
    };
    let (x, y) = (range(|p| p.x), range(|p| p.y));
    assert!(
        (x.0 - 3600.0).abs() < 1.0 && (x.1 - 6400.0).abs() < 1.0,
        "{x:?}"
    );
    let back = 1800.0 + 1700.0 * 0.5f64.tan();
    assert!(
        (y.0 - 1100.0).abs() < 1.0 && (y.1 - back).abs() < 1.0,
        "{y:?}"
    );
    assert_eq!(outline.len(), 5);

    // The sides go from one roof to the other and no further.
    let side = p.doc.wall_shape(walls[0]).unwrap();
    let (small, main) = (
        p.doc.slab_shape(small).unwrap(),
        p.doc.slab_shape(main).unwrap(),
    );
    assert!(!main.covers(Point2::new(5000.0, 2000.0)));
    assert!(
        (side.top_at(500.0) - small.underside(Point2::new(3500.0, 1500.0)).unwrap()).abs() < 1.0
    );
    let drop = 1800.0 + 200.0 * 0.5f64.tan() - 1000.0 - main.thickness;
    let expected = drop * drop / 2.0;
    assert!(
        (side.area() - expected).abs() < 100.0,
        "{} {expected}",
        side.area()
    );

    let changed = p.doc.take_changes();
    model.update(&p.doc, Some(&changed));
    assert_eq!(model.walls(), &p.doc.wall_shapes());
    assert_eq!(model.slabs()[&main.id], main);
}

#[test]
fn a_dormer_needs_walls_that_shut_it_in() {
    let mut p = project();
    let main = gabled(&mut p);
    let (small, walls) = dormer_parts(&mut p, 4000.0);
    let before = p.doc.to_file();
    let mut fails = |walls: &[ElementId]| {
        let made = p.doc.transact("Dormer", |t| {
            for wall in walls {
                t.delete(*wall)?;
            }
            t.create_dormer(main, small)
        });
        let why = made.unwrap_err().to_string();
        assert_eq!(p.doc.to_file(), before);
        why
    };
    assert!(fails(&walls[..1]).contains("shut in"));
    assert!(fails(&walls).contains("no walls"));
}

/// How far an opening goes across and back.
fn spread(p: &Project, opening: ElementId) -> [f64; 4] {
    let outline = p.doc.slab_boundary(opening).unwrap().loops.remove(0);
    let start = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    outline.iter().fold(start, |[a, b, c, d], p| {
        [a.min(p.x), b.min(p.y), c.max(p.x), d.max(p.y)]
    })
}

#[test]
fn the_opening_of_a_dormer_follows_its_walls_and_roofs() {
    let mut p = project();
    let main = gabled(&mut p);
    let (small, walls) = dormer_parts(&mut p, 4000.0);
    let opening = p
        .doc
        .transact("Dormer", |t| t.create_dormer(main, small))
        .unwrap();
    let first = spread(&p, opening);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let is = |p: &Project, by: [f64; 4]| {
        let now = spread(p, opening);
        let wanted: Vec<f64> = first.iter().zip(by).map(|(a, b)| a + b).collect();
        let is_near = now.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < 0.5);
        assert!(is_near, "{now:?} is not {wanted:?}");
        assert_eq!(p.doc.dormer_of(opening), Some(small));
    };
    // The front comes forward, with the sides going on to meet it.
    let front = BTreeSet::from([walls[1]]);
    p.doc
        .transact("Front", |t| t.move_joined(&front, 0.0, 200.0))
        .unwrap();
    is(&p, [0.0, 200.0, 0.0, 0.0]);
    let changed = p.doc.take_changes();
    model.update(&p.doc, Some(&changed));
    assert_eq!(model.slabs()[&main], p.doc.slab_shape(main).unwrap());
    p.doc.undo(1);
    is(&p, [0.0; 4]);

    // All of it but the opening moves along the roof.
    let parts: BTreeSet<_> = walls.into_iter().chain([small]).collect();
    let along = Transform::translation(700.0, 0.0);
    p.doc
        .transact("Along", |t| t.transform(&parts, &along))
        .unwrap();
    is(&p, [700.0, 0.0, 700.0, 0.0]);
    p.doc.undo(1);

    // Where the roofs meet is further back when the small one goes up.
    p.doc
        .transact("Up", |t| t.set_slab_offset(small, 1900.0))
        .unwrap();
    is(&p, [0.0, 0.0, 0.0, 100.0]);
    p.doc.undo(1);

    // It stays while nothing shuts it in, and goes on when something does.
    p.doc.transact("Side", |t| t.delete(walls[0])).unwrap();
    is(&p, [0.0; 4]);
    p.doc.undo(1);
    // Made again, there is still only one.
    let again = p
        .doc
        .transact("Again", |t| t.create_dormer(main, small))
        .unwrap();
    assert_eq!(again, opening);
    let file = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(file.dormer_of(opening), Some(small));

    // A copy of everything follows the copy of the small roof.
    let all: BTreeSet<_> = parts.iter().copied().chain([main]).collect();
    let away = Transform::translation(0.0, 20e3);
    let copies = p.doc.transact("Copy", |t| t.copy(&all, &away)).unwrap();
    let copy = copies.iter().find_map(|id| p.doc.dormer_of(*id)).unwrap();
    assert!(copies.contains(&copy) && copy != small);
    p.doc.undo(1);

    // Moved or drawn by hand, or without its roof, it is as any other.
    let own = BTreeSet::from([opening]);
    p.doc
        .transact("By hand", |t| t.transform(&own, &along))
        .unwrap();
    assert_eq!(p.doc.dormer_of(opening), None);
    p.doc.undo(1);
    let mut boundary = p.doc.slab_boundary(opening).unwrap();
    p.doc
        .transact("Same", |t| t.set_shaft_boundary(opening, boundary.clone()))
        .unwrap();
    is(&p, [0.0; 4]);
    boundary.loops[0][0].x += 50.0;
    p.doc
        .transact("Drawn", |t| t.set_shaft_boundary(opening, boundary))
        .unwrap();
    assert_eq!(p.doc.dormer_of(opening), None);
    p.doc.undo(1);
    p.doc.transact("Delete", |t| t.delete(small)).unwrap();
    assert_eq!(p.doc.dormer_of(opening), None);
}

#[test]
fn rounding_does_not_open_a_dormer_up() {
    // The two halves of what is hidden of the small roof meet along its ridge,
    // and were a hair apart with these sizes.
    for away in [0.0, 20e3, 500e3] {
        for pitch in [0.5, 0.55, 0.6] {
            let mut p = project();
            let (roofs, level) = (p.doc.types_in(Category::Roofs)[0], p.l1);
            let at = |x: f64, y: f64| Point2::new(x, y + away);
            let roof = |[x, y, u, v]: [f64; 4], along: bool| Boundary {
                profile: None,
                bulges: vec![],
                loops: vec![vec![at(x, y), at(u, y), at(u, v), at(x, v)]],
                slopes: vec![
                    [along, !along, along, !along]
                        .map(|s| s.then_some(pitch))
                        .to_vec(),
                ],
            };
            let placement = p.placement(WallExtent::Up(5200.0));
            let made = p.doc.transact("Dormer", |t| {
                let main = roof([0.0, 0.0, 10e3, 8e3], true);
                let main = t.create_slab(roofs, level, 3000.0, main)?;
                let small = roof([3e3, 700.0, 7e3, 4e3], false);
                let small = t.create_slab(roofs, level, 3900.0, small)?;
                for (a, b) in [
                    (at(3300.0, 1e3), at(6700.0, 1e3)),
                    (at(3300.0, 1e3), at(3300.0, 3500.0)),
                    (at(6700.0, 1e3), at(6700.0, 3500.0)),
                ] {
                    let line = Line2::new(a, b);
                    t.create_wall(&WallPlacement { line, ..placement })?;
                }
                t.create_dormer(main, small)
            });
            let opening = made.unwrap_or_else(|e| panic!("{away} {pitch}: {e}"));
            let corners = p.doc.slab_boundary(opening).unwrap().loops[0].len();
            assert_eq!(corners, 5, "{away} {pitch}");
        }
    }
}
