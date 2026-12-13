//! Sweeps and reveals along walls.

mod common;

use common::{Project, line, project};
use paramaxis_core::*;

fn kind(p: &Project, category: Category, n: usize) -> ElementId {
    p.doc.types_in(category)[n]
}

/// A type of door or window of some size.
fn opening(p: &mut Project, category: Category, [width, height]: [f64; 2]) -> ElementId {
    let made = p.doc.transact("Family", |t| {
        let family = t.load_family(category.name(), category)?;
        let kind = t.create_type(family, "One")?;
        t.set_parameter(kind, BuiltIn::Width, Value::Length(width))?;
        t.set_parameter(kind, BuiltIn::Height, Value::Length(height))?;
        Ok(kind)
    });
    made.unwrap()
}

fn wall(p: &mut Project, a: (f64, f64), b: (f64, f64)) -> ElementId {
    let (kind, level) = (p.doc.default_wall_type(), p.l1);
    let along = line(a.0, a.1, b.0, b.1);
    let placed = WallPlacement::new(kind, level, along, WallExtent::Up(3000.0));
    p.doc.transact("Wall", |t| t.create_wall(&placed)).unwrap()
}

/// Four walls round a room of 6 by 4 metres, each with its interior inwards.
fn room(p: &mut Project) -> Vec<ElementId> {
    let corners = [(0.0, 0.0), (0.0, 4000.0), (6000.0, 4000.0), (6000.0, 0.0)];
    let sides = (0..4).map(|i| wall(p, corners[i], corners[(i + 1) % 4]));
    let walls: Vec<_> = sides.collect();
    let shape = p.doc.wall_shape(walls[0]).unwrap();
    assert!(shape.exterior_face().start.x < shape.interior_face().start.x);
    walls
}

fn trim(
    p: &mut Project,
    kind: ElementId,
    wall: ElementId,
    interior: bool,
    up: f64,
) -> Result<ElementId> {
    p.doc
        .transact("Trim", |t| t.create_wall_trim(kind, wall, interior, up))
}

fn volume(p: &Project, id: ElementId) -> f64 {
    match p.doc.parameter(id, BuiltIn::Volume).unwrap().value {
        Some(Value::Volume(v)) => v,
        other => panic!("{other:?}"),
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1.0, "{a} is not {b}");
}

/// Worked out a change at a time, it is as it would be afresh.
fn follows(p: &mut Project, change: impl FnOnce(&mut Transaction<'_>) -> Result<()>) {
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc.transact("Change", change).unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    let fresh = BuildingModel::new(&p.doc);
    assert_eq!(model.walls(), fresh.walls());
    assert_eq!(model.components(), fresh.components());
}

#[test]
fn skirtings_go_round_a_room_and_stop_at_doors() {
    let mut p = project();
    let walls = room(&mut p);
    let skirting = kind(&p, Category::WallSweeps, 0);
    let width = p.doc.wall_shape(walls[0]).unwrap().geometry.width;
    let inside = (6000.0 - width, 4000.0 - width);
    let alone = trim(&mut p, skirting, walls[0], true, 0.0).unwrap();
    near(volume(&p, alone), inside.1 * 20.0 * 150.0);
    let mut made = vec![alone];
    for wall in &walls[1..] {
        follows(&mut p, |t| {
            made.push(t.create_wall_trim(skirting, *wall, true, 0.0)?);
            Ok(())
        });
    }
    // Each corner is shared out between two.
    let ring = inside.0 * inside.1 - (inside.0 - 40.0) * (inside.1 - 40.0);
    let total: f64 = made.iter().map(|id| volume(&p, *id)).sum();
    near(total, ring * 150.0);

    // A door takes out as much as it is wide, and a window above does not.
    let door = opening(&mut p, Category::Doors, [900.0, 2000.0]);
    let (host, level) = (walls[1], p.l1);
    let before = volume(&p, made[1]);
    follows(&mut p, |t| {
        t.place_opening(&OpeningPlacement {
            type_id: door,
            host,
            level,
            along: 3000.0,
            sill: 0.0,
            opens_out: false,
            hinge_far: false,
        })
        .map(|_| ())
    });
    let model = BuildingModel::new(&p.doc);
    assert_eq!(model.components()[&made[1]].prisms.len(), 2);
    let opening = model.walls()[&host].openings()[0];
    let gone = (opening.to - opening.from) * 20.0 * 150.0;
    near(before - volume(&p, made[1]), gone);

    // When one goes, those beside it end square again.
    let last = made[3];
    follows(&mut p, |t| t.delete(last).map(|_| ()));
    near(
        volume(&p, alone),
        inside.1 * 20.0 * 150.0 - 20.0 * 20.0 / 2.0 * 150.0,
    );
    let other = walls[0];
    follows(&mut p, |t| t.delete(other).map(|_| ()));
    assert!(p.doc.trimmed_wall(alone).is_none());
}

#[test]
fn reveals_are_cut_out_of_the_wall() {
    let mut p = project();
    let id = wall(&mut p, (0.0, 0.0), (5000.0, 0.0));
    let whole = p.doc.wall_shape(id).unwrap();
    let groove = kind(&p, Category::WallReveals, 1);
    follows(&mut p, |t| {
        t.create_wall_trim(groove, id, false, 1000.0).map(|_| ())
    });
    let shape = p.doc.wall_shape(id).unwrap();
    assert_eq!(shape, BuildingModel::new(&p.doc).walls()[&id]);
    near(whole.volume() - shape.volume(), 5000.0 * 40.0 * 150.0);
    near(whole.area(), shape.area());
    let courses = shape.courses().unwrap();
    assert_eq!(courses.len(), 3);
    assert!(whole.courses().is_none());
    // Where it is thinner in plan, and where it is not.
    let thick = |z: f64| {
        let outlines = shape.outlines_at(z);
        assert_eq!(outlines.len(), 1);
        let ys = || outlines[0].iter().map(|q| q.y);
        ys().fold(f64::MIN, f64::max) - ys().fold(f64::MAX, f64::min)
    };
    let width = whole.geometry.width;
    near(thick(900.0), width);
    near(thick(1075.0), width - 40.0);
    near(thick(1200.0), width);
    assert!(courses[1].is_met(1000.0 + whole.geometry.base_elevation));
    assert!(courses[1].is_seam(1000.0, true) && !courses[1].is_seam(1000.0, false));

    // With one on the other side too, and a window through both.
    follows(&mut p, |t| {
        let both = t.create_wall_trim(groove, id, false, 1000.0)?;
        t.set_trim_side(both, true)
    });
    let shape = p.doc.wall_shape(id).unwrap();
    near(whole.volume() - shape.volume(), 2.0 * 5000.0 * 40.0 * 150.0);
    let window = opening(&mut p, Category::Windows, [1200.0, 1000.0]);
    let level = p.l1;
    follows(&mut p, |t| {
        t.place_opening(&OpeningPlacement {
            type_id: window,
            host: id,
            level,
            along: 2500.0,
            sill: 900.0,
            opens_out: false,
            hinge_far: false,
        })
        .map(|_| ())
    });
    let cut = p.doc.wall_shape(id).unwrap();
    assert_eq!(cut.outlines_at(1075.0).len(), 2);
    let o = cut.openings()[0];
    let gone = (o.to - o.from) * ((o.top - o.bottom) * width - 2.0 * 40.0 * 150.0);
    near(shape.volume() - cut.volume(), gone);

    // Layers are cut as deep as it goes.
    let deeper = p.doc.transact("No", |t| {
        let id = t.create_wall_trim(groove, id, false, 5000.0)?;
        Ok(id)
    });
    assert!(deeper.is_err(), "above the wall");
}

#[test]
fn reveals_go_through_layers() {
    let mut p = project();
    let id = wall(&mut p, (0.0, 0.0), (5000.0, 0.0));
    let wall_type = p.doc.default_wall_type();
    p.doc
        .transact("Layers", |t| {
            t.add_usual_materials()?;
            let all = t.materials();
            let layer = |function, width, n: usize| Layer {
                material: Some(all[n]),
                ..Layer::new(function, width)
            };
            let made = WallStructure::new(
                vec![layer(LayerFunction::Finish, 20.0, 0)],
                vec![layer(LayerFunction::Structure, 200.0, 1)],
                vec![],
            )?;
            t.set_structure(wall_type, made)
        })
        .unwrap();
    let groove = kind(&p, Category::WallReveals, 1);
    trim(&mut p, groove, id, false, 1000.0).unwrap();
    let shape = p.doc.wall_shape(id).unwrap();
    let layers = shape.each_layer();
    let volumes: Vec<f64> = layers.iter().map(|(l, _)| l.volume()).collect();
    near(volumes[0], 5000.0 * 20.0 * (3000.0 - 150.0));
    near(volumes[1], 5000.0 * (200.0 * 3000.0 - 20.0 * 150.0));
    near(volumes.iter().sum(), shape.volume());
    assert!(layers[0].0.outlines_at(1075.0).is_empty());

    // However thin the wall gets, the file can still be read.
    p.doc
        .transact("Thin", |t| {
            let thin = Layer::new(LayerFunction::Structure, 30.0);
            t.set_structure(wall_type, WallStructure::new(vec![], vec![thin], vec![])?)
        })
        .unwrap();
    assert!(p.doc.wall_shape(id).unwrap().volume() > 0.0);
    assert!(Document::from_file(&p.doc.to_file()).is_ok());
    assert!(trim(&mut p, groove, id, true, 0.0).is_err(), "too deep");
}
