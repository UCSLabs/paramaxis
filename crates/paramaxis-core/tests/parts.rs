//! Walls and slabs taken apart into layers, divided, merged and left out.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;
use std::f64::consts::FRAC_PI_4;

fn set(ids: &[ElementId]) -> BTreeSet<ElementId> {
    ids.iter().copied().collect()
}

/// Brick, a membrane that is not a part, insulation and block.
fn layered() -> WallStructure {
    let layer = |function, thickness| Layer::new(function, thickness);
    WallStructure::new(
        vec![
            layer(LayerFunction::Finish, 100.0),
            layer(LayerFunction::Membrane, 0.0),
            layer(LayerFunction::ThermalAir, 60.0),
        ],
        vec![layer(LayerFunction::Structure, 140.0)],
        vec![],
    )
    .unwrap()
}

fn layered_project() -> Project {
    let mut p = project();
    let ty = p.doc.default_wall_type();
    let change = |t: &mut Transaction<'_>| t.set_structure(ty, layered());
    p.doc.transact("Layers", change).unwrap();
    p
}

fn wall(p: &mut Project, line: Line2) -> ElementId {
    let mut placement = p.placement(WallExtent::Up(3000.0));
    placement.line = line;
    p.wall(&placement)
}

fn create(p: &mut Project, host: ElementId) -> Vec<ElementId> {
    let hosts = set(&[host]);
    p.doc.transact("Parts", |t| t.create_parts(&hosts)).unwrap()
}

/// Volumes of the parts of something, and of it as a whole.
fn volumes(p: &Project, host: ElementId) -> (Vec<f64>, f64) {
    let model = BuildingModel::new(&p.doc);
    let parts = model.parts(&p.doc).remove(&host).unwrap_or_default();
    let parts = parts
        .into_iter()
        .map(|(_, s)| s.map_or(0.0, |s| s.volume()));
    let whole = match model.walls().get(&host) {
        Some(wall) => wall.volume(),
        None => model.slabs()[&host].volume(),
    };
    (parts.collect(), whole)
}

fn check_whole(p: &Project, host: ElementId, count: usize) {
    let (parts, whole) = volumes(p, host);
    assert_eq!(parts.len(), count);
    assert!(parts.iter().all(|v| *v > 0.0), "{parts:?}");
    let sum: f64 = parts.iter().sum();
    assert!((sum / whole - 1.0).abs() < 1e-4, "{sum} of {whole}");
}

fn divide(p: &mut Project, parts: &[ElementId], line: Line2) -> Result<Vec<ElementId>> {
    let parts = set(parts);
    p.doc.transact("Divide", |t| t.divide_parts(&parts, line))
}

#[test]
fn layers_of_joined_walls_add_up() {
    let mut p = layered_project();
    // Corners, a tee, and one that stands alone.
    let walls = [
        wall(&mut p, line(0.0, 0.0, 6000.0, 0.0)),
        wall(&mut p, line(6000.0, 0.0, 6000.0, -5000.0)),
        wall(&mut p, line(3000.0, 0.0, 3500.0, -5000.0)),
        wall(&mut p, line(20_000.0, 0.0, 25_000.0, 0.0)),
    ];
    for w in walls {
        assert_eq!(create(&mut p, w).len(), 3);
    }
    for w in walls {
        check_whole(&p, w, 3);
    }
    // The last is simple enough to work out.
    let (parts, _) = volumes(&p, walls[3]);
    for (part, thickness) in parts.iter().zip([100.0, 60.0, 140.0]) {
        assert!((part - 5000.0 * 3000.0 * thickness).abs() < 1.0);
    }
    let parts = p.doc.parts_of(walls[3]);
    assert_eq!(
        p.value(parts[0], BuiltIn::PartThickness),
        Value::Length(100.0)
    );
    assert_eq!(
        p.value(parts[1], BuiltIn::PartMaterial),
        Value::Text("Thermal/Air".into())
    );
    assert!(
        p.set(parts[0], BuiltIn::PartThickness, Value::Length(9.0))
            .is_err()
    );
    // The walls themselves are as they were.
    assert_eq!(BuildingModel::new(&p.doc).walls().len(), 4);
}

#[test]
fn walls_divide_past_doors_and_curves() {
    let mut p = layered_project();
    let straight = wall(&mut p, line(0.0, 0.0, 6000.0, 0.0));
    let curve = Line2::arc(Point2::new(0.0, 9000.0), Point2::new(8000.0, 9000.0), 0.5);
    let curve = wall(&mut p, curve);
    p.doc.transact("Types", starter::furnish).unwrap();
    let door = p.doc.types_in(Category::Doors)[0];
    let placement = OpeningPlacement {
        type_id: door,
        host: straight,
        level: p.l1,
        along: 2000.0,
        sill: 0.0,
        opens_out: false,
        hinge_far: false,
    };
    p.doc
        .transact("Door", |t| t.place_opening(&placement))
        .unwrap();
    for (host, across) in [
        // Through the door itself, askew.
        (straight, line(1900.0, -500.0, 2100.0, 500.0)),
        (curve, line(3000.0, 0.0, 3500.0, 20_000.0)),
    ] {
        let parts = create(&mut p, host);
        assert_eq!(divide(&mut p, &parts, across).unwrap().len(), 3);
        check_whole(&p, host, 6);
        // It carries on past its ends, but has to cross.
        let aside = line(-9000.0, 0.0, -9000.0, 10.0);
        assert!(divide(&mut p, &parts, aside).is_err());
        let parts = p.doc.parts_of(host);
        divide(&mut p, &parts, line(5000.0, 0.0, 5000.0, 900.0)).unwrap();
        check_whole(&p, host, 9);
    }
    // Lines go along with the wall, even mirrored.
    let before = volumes(&p, straight).0;
    for by in [
        Transform::translation(700.0, 300.0),
        Transform::rotation(Point2::new(0.0, 0.0), FRAC_PI_4),
        Transform::mirror(line(0.0, 0.0, 10.0, 70.0)).unwrap(),
    ] {
        let ids = set(&[straight]);
        p.doc.transact("Move", |t| t.transform(&ids, &by)).unwrap();
        let after = volumes(&p, straight).0;
        for (a, b) in before.iter().zip(&after) {
            assert!((a - b).abs() < 1e4, "{before:?} {after:?}");
        }
    }
}

#[test]
fn slabs_and_sloping_roofs_divide() {
    let mut p = layered_project();
    let corners = [(0.0, 0.0), (8000.0, 0.0), (8000.0, 5000.0), (0.0, 5000.0)];
    let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
    let hole = [
        (3500.0, 1000.0),
        (4500.0, 1000.0),
        (4500.0, 2000.0),
        (3500.0, 2000.0),
    ];
    let hole = hole.map(|(x, y)| Point2::new(x, y)).to_vec();
    let (floor, roof) = p
        .doc
        .transact("Slabs", |t| {
            let floor = t.types_in(Category::Floors)[0];
            let roof = t.types_in(Category::Roofs)[0];
            t.set_structure(floor, layered())?;
            t.set_structure(roof, layered())?;
            let (l1, l2) = (t.levels()[0], t.levels()[1]);
            let boundary = Boundary {
                slopes: vec![vec![Some(0.5); 4]],
                ..vec![outline.clone()].into()
            };
            Ok((
                t.create_slab(floor, l1, 0.0, vec![outline.clone(), hole])?,
                t.create_slab(roof, l2, 0.0, boundary)?,
            ))
        })
        .unwrap();
    for host in [floor, roof] {
        let parts = create(&mut p, host);
        check_whole(&p, host, 3);
        // Through the hole, or across the hips.
        divide(&mut p, &parts, line(4000.0, -9.0, 4100.0, 9000.0)).unwrap();
        check_whole(&p, host, 6);
    }
    // A wall that rises into the roof.
    let gable = wall(&mut p, line(1000.0, 2000.0, 7000.0, 2500.0));
    p.doc
        .transact("Attach", |t| t.attach_top(gable, Some(roof)))
        .unwrap();
    let parts = create(&mut p, gable);
    divide(&mut p, &parts, line(4000.0, 0.0, 4000.0, 9.0)).unwrap();
    check_whole(&p, gable, 6);
    // From the top down, so that the finish of a floor is on it.
    let model = BuildingModel::new(&p.doc);
    let parts = model.parts(&p.doc);
    let PartShape::Slab(finish) = parts[&floor][0].1.clone().unwrap() else {
        panic!("a floor is a slab");
    };
    assert!((finish.bottom + 100.0).abs() < 1e-9 && finish.top.abs() < 1e-9);
    let PartShape::Slab(block) = parts[&floor][2].1.clone().unwrap() else {
        panic!("a floor is a slab");
    };
    assert!((block.bottom + 300.0).abs() < 1e-9 && (block.top + 160.0).abs() < 1e-9);
}

#[test]
fn parts_merge_if_they_make_one() {
    let mut p = layered_project();
    let host = wall(&mut p, line(0.0, 0.0, 6000.0, 0.0));
    let [a, b, c]: [ElementId; 3] = create(&mut p, host).try_into().unwrap();
    let merge = |p: &mut Project, ids: &[ElementId]| {
        let ids = set(ids);
        p.doc.transact("Merge", |t| t.merge_parts(&ids))
    };
    // Not with a gap between, nor alone.
    assert!(merge(&mut p, &[a, c]).is_err());
    assert!(merge(&mut p, &[a]).is_err());
    assert_eq!(merge(&mut p, &[b, c]), Ok(b));
    let Value::Length(thickness) = p.value(b, BuiltIn::PartThickness) else {
        panic!("a thickness is a length");
    };
    assert!((thickness - 200.0).abs() < 1e-9);
    let text = Value::Text("Thermal/Air + Structure".into());
    assert_eq!(p.value(b, BuiltIn::PartMaterial), text);
    check_whole(&p, host, 2);
    // Divided twice, and put back together in one go.
    let second = divide(&mut p, &[b], line(2000.0, 0.0, 2000.0, 9.0)).unwrap()[0];
    let third = divide(&mut p, &[b, second], line(4000.0, 0.0, 4000.0, 9.0)).unwrap()[0];
    check_whole(&p, host, 4);
    assert!(merge(&mut p, &[a, b]).is_err());
    assert!(merge(&mut p, &[b, second, third]).is_ok());
    check_whole(&p, host, 2);
    let other = wall(&mut p, line(0.0, 9000.0, 6000.0, 9000.0));
    let other = create(&mut p, other);
    assert!(merge(&mut p, &[a, other[0]]).is_err());
}

#[test]
fn parts_are_left_out_restored_and_deleted() {
    let mut p = layered_project();
    let host = wall(&mut p, line(0.0, 0.0, 6000.0, 0.0));
    let parts = create(&mut p, host);
    let exclude = |p: &mut Project, ids: &[ElementId], out| {
        let ids = set(ids);
        p.doc.transact("Exclude", |t| t.exclude_parts(&ids, out))
    };
    exclude(&mut p, &parts[..1], true).unwrap();
    assert!(p.doc.is_excluded(parts[0]));
    assert_eq!(p.value(parts[0], BuiltIn::Volume), Value::Volume(0.0));
    assert!(
        exclude(&mut p, &parts[1..], true).is_err(),
        "one has to stay"
    );

    // What is shown has the parts, and the wall without a body.
    let model = BuildingModel::new(&p.doc);
    let (shown, _) = model.hiding(&p.doc, &BTreeSet::new(), &BTreeSet::new());
    assert_eq!(shown.walls().len(), 3);
    assert!(shown.walls()[&host].is_divided() && shown.walls()[&parts[1]].is_part());
    let (whole, _) = model.hiding(&p.doc, &BTreeSet::from([Category::Parts]), &BTreeSet::new());
    assert_eq!(whole.walls().len(), 1);

    // A schedule has only those that are there.
    let standard = Schedule::standard(Category::Parts);
    let made = p.doc.transact("Schedule", |t| t.create_schedule(standard));
    let schedule = made.unwrap();
    let rows = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        p.doc.schedule_rows(schedule, &model).unwrap().len()
    };
    assert_eq!(rows(&p), 2);
    exclude(&mut p, &parts, false).unwrap();
    assert_eq!(rows(&p), 3);

    // With other layers they mean nothing, and the wall is whole again.
    let ty = p.doc.default_wall_type();
    let single = WallStructure::single(200.0).unwrap();
    p.doc
        .transact("Type", |t| t.set_structure(ty, single))
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    assert!(model.parts(&p.doc).is_empty());
    assert!(
        !model
            .hiding(&p.doc, &BTreeSet::new(), &BTreeSet::new())
            .0
            .walls()[&host]
            .is_divided()
    );
    p.doc.undo(1);

    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.parts_of(host), parts);
    // All go together, and with what they are part of.
    p.doc.transact("Delete", |t| t.delete(parts[2])).unwrap();
    assert!(!p.doc.has_parts() && p.doc.wall_geometry(host).is_ok());
    create(&mut p, host);
    p.doc.transact("Delete", |t| t.delete(host)).unwrap();
    assert!(!p.doc.has_parts());
}

#[test]
fn parts_stay_where_they_are_and_belong_to_walls() {
    let mut p = layered_project();
    let host = wall(&mut p, line(0.0, 0.0, 6000.0, 0.0));
    let parts = create(&mut p, host);
    let ids = set(&parts);
    let by = Transform::translation(9.0, 0.0);
    assert!(p.doc.transact("Move", |t| t.transform(&ids, &by)).is_err());
    assert!(p.doc.transact("Copy", |t| t.copy(&ids, &by)).is_err());
    // A copy of the wall is whole.
    let hosts = set(&[host]);
    let copy = p.doc.transact("Copy", |t| t.copy(&hosts, &by)).unwrap()[0];
    assert!(p.doc.parts_of(copy).is_empty());
    assert!(p.doc.transact("Parts", |t| t.create_parts(&ids)).is_err());
    p.set(copy, BuiltIn::Slant, Value::Angle(0.1)).unwrap();
    let leaning = set(&[copy]);
    assert!(
        p.doc
            .transact("Parts", |t| t.create_parts(&leaning))
            .is_err()
    );
    // Dimensions find the faces of the layers.
    let references = [Part::Exterior, Part::Interior].map(|part| Reference {
        element: parts[1],
        part,
    });
    let measured = p.doc.measure(&references, Point2::new(100.0, 0.0), None);
    assert!((measured.unwrap().lengths[0] - 60.0).abs() < 1e-9);
}

#[test]
fn layers_stop_where_another_wall_runs_through() {
    let mut p = layered_project();
    let through = wall(&mut p, line(0.0, 0.0, 6000.0, 0.0));
    let stops = wall(&mut p, line(2000.0, -3000.0, 3000.0, 3000.0));
    for w in [through, stops] {
        assert_eq!(create(&mut p, w).len(), 3);
        check_whole(&p, w, 3);
    }
    let shape = p.doc.wall_shape(stops).unwrap();
    assert!(shape.is_crossed());
}
