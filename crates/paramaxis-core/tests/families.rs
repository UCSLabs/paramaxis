//! Families made of parts, and as files.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

const WOOD: Color = Color {
    r: 180,
    g: 140,
    b: 90,
};

fn block(name: &str, from: [&str; 3], to: [&str; 3]) -> Solid {
    Solid {
        name: name.into(),
        shape: SolidShape::Box {
            from: from.map(String::from),
            to: to.map(String::from),
        },
        color: WOOD,
        visible: String::new(),
        in_plan: true,
    }
}

struct Desk {
    p: Project,
    family: ElementId,
    kind: ElementId,
    width: ElementId,
    drawers: ElementId,
    desk: ElementId,
}

/// A desk 1600 mm wide, centred where it is placed, with optional drawers.
fn desk() -> Desk {
    let mut p = project();
    let l1 = p.l1;
    let (family, kind, width, drawers, desk) = p
        .doc
        .transact("Desk", |t| {
            let family = t.load_family("Desk", Category::Furniture)?;
            let add = |t: &mut Transaction<'_>, name, kind, scope, value| {
                t.add_family_parameter(family, NewParameter::new(name, kind, scope), value)
            };
            let (own, shared) = (ParameterScope::Instance, ParameterScope::Type);
            let width = add(t, "Width", DataType::Length, shared, Value::Length(1600.0))?;
            let drawers = add(t, "Drawers", DataType::YesNo, own, Value::YesNo(false))?;
            let top = block(
                "Top",
                ["-Width/2", "-400", "700"],
                ["Width/2", "400", "730"],
            );
            let mut unit = block(
                "Unit",
                ["Width/2 - 400", "-390", "0"],
                ["Width/2", "390", "700"],
            );
            unit.visible = "Drawers".into();
            t.set_solids(family, vec![top, unit])?;
            let kind = t.create_type(family, "Usual")?;
            let desk = t.place_component(kind, l1, 0.0, Point2::new(5000.0, 2000.0))?;
            Ok((family, kind, width, drawers, desk))
        })
        .unwrap();
    Desk {
        p,
        family,
        kind,
        width,
        drawers,
        desk,
    }
}

impl Desk {
    fn shape(&self) -> ComponentShape {
        BuildingModel::new(&self.p.doc).components()[&self.desk].clone()
    }

    /// Left, right, front and back of a part.
    fn span(&self, part: usize) -> [f64; 4] {
        let outline = self.shape().prisms[part].outline.clone();
        let x = || outline.iter().map(|p| p.x);
        let y = || outline.iter().map(|p| p.y);
        [
            x().fold(f64::INFINITY, f64::min),
            x().fold(f64::NEG_INFINITY, f64::max),
            y().fold(f64::INFINITY, f64::min),
            y().fold(f64::NEG_INFINITY, f64::max),
        ]
        .map(f64::round)
    }
}

#[test]
fn parts_follow_their_parameters() {
    let mut h = desk();
    assert_eq!(h.shape().prisms.len(), 1);
    assert_eq!(h.span(0), [4200.0, 5800.0, 1600.0, 2400.0]);
    assert_eq!(h.shape().extent(), (700.0, 730.0));
    let mut model = BuildingModel::new(&h.p.doc);
    h.p.doc.take_changes();
    h.p.set(h.kind, h.width, Value::Length(1000.0)).unwrap();
    h.p.set(h.desk, h.drawers, Value::YesNo(true)).unwrap();
    assert_eq!(h.span(0), [4500.0, 5500.0, 1600.0, 2400.0]);
    assert_eq!(h.span(1), [5100.0, 5500.0, 1610.0, 2390.0]);
    let changes = h.p.doc.take_changes();
    let touched = model.update(&h.p.doc, Some(&changes));
    assert!(touched.contains(&h.desk));
    assert_eq!(model.components()[&h.desk], h.shape());
}

#[test]
fn families_that_cannot_be_built_are_refused() {
    let mut h = desk();
    let family = h.family;
    for (from, to) in [
        (["0", "0", "0"], ["Width", "Depth", "10"]),
        (["0", "0", "0"], ["Width", "10", "0"]),
        (["0", "0", "0"], ["Width * 2 mm", "10", "10"]),
        (["", "0", "0"], ["10", "10", "10"]),
    ] {
        let bad = vec![block("Bad", from, to)];
        assert!(
            h.p.doc
                .transact("Bad", |t| t.set_solids(family, bad))
                .is_err(),
            "{to:?}"
        );
    }
    // Nor can a type be given sizes that leave a part with none.
    let narrow = vec![block("Gap", ["100", "0", "0"], ["Width", "10", "10"])];
    h.p.doc
        .transact("Gap", |t| t.set_solids(family, narrow))
        .unwrap();
    assert!(h.p.set(h.kind, h.width, Value::Length(100.0)).is_err());
    let width = h.width;
    let gone = h.p.doc.transact("Delete", |t| t.delete(width));
    assert!(matches!(gone, Err(Error::InUse(_))));
}

#[test]
fn components_turn_and_mirror() {
    let mut h = desk();
    h.p.set(h.desk, h.drawers, Value::YesNo(true)).unwrap();
    let ids = BTreeSet::from([h.desk]);
    let at = Point2::new(5000.0, 2000.0);
    let quarter = Transform::rotation(at, std::f64::consts::FRAC_PI_2);
    h.p.doc
        .transact("Turn", |t| t.transform(&ids, &quarter))
        .unwrap();
    // The drawers, which were on the right, are now at the top.
    assert_eq!(h.span(1), [4610.0, 5390.0, 2400.0, 2800.0]);
    let axis = Line2::new(at, Point2::new(6000.0, 2000.0));
    let mirror = Transform::mirror(axis).unwrap();
    h.p.doc
        .transact("Mirror", |t| t.transform(&ids, &mirror))
        .unwrap();
    assert_eq!(h.span(1), [4610.0, 5390.0, 1200.0, 1600.0]);
    h.p.doc
        .transact("Mirror", |t| t.transform(&ids, &mirror))
        .unwrap();
    assert_eq!(
        h.p.value(h.desk, BuiltIn::Rotation),
        Value::Angle(std::f64::consts::FRAC_PI_2)
    );
    assert_eq!(h.span(1), [4610.0, 5390.0, 2400.0, 2800.0]);
}

#[test]
fn doors_can_have_parts_of_their_own() {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(3000.0)));
    let l1 = p.l1;
    let door = p
        .doc
        .transact("Door", |t| {
            let family = t.load_design("Special", Design::SingleDoor)?;
            // A knob near the far side, proud of the exterior.
            let knob = block(
                "Knob",
                ["Width/2 - 100", "Wall Thickness/2", "1000"],
                ["Width/2 - 50", "Wall Thickness/2 + 60", "Height/2 + 100"],
            );
            t.set_solids(family, vec![knob])?;
            let type_id = t.create_type(family, "A")?;
            t.place_opening(&OpeningPlacement {
                type_id,
                host: wall,
                level: l1,
                along: 2000.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            })
        })
        .unwrap();
    let knob = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        assert!(model.walls()[&wall].openings()[0].has_parts);
        let outline = &model.components()[&door].prisms[0].outline;
        let middle = outline
            .iter()
            .fold((0.0, 0.0), |m, p| (m.0 + p.x / 4.0, m.1 + p.y / 4.0));
        (middle.0.round(), middle.1.round())
    };
    assert_eq!(knob(&p), (2388.0, 130.0), "926 wide, in a wall 200 thick");
    p.doc.transact("Hand", |t| t.flip_hand(door)).unwrap();
    assert_eq!(knob(&p), (1612.0, 130.0));
    p.doc.transact("Face", |t| t.flip_facing(door)).unwrap();
    assert_eq!(knob(&p), (1612.0, -130.0));
    // It goes with its wall.
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc
        .transact("Move", |t| {
            t.move_joined(&BTreeSet::from([wall]), 0.0, 500.0)
        })
        .unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert_eq!(model.components(), BuildingModel::new(&p.doc).components());
}

#[test]
fn families_move_between_projects_as_files() {
    let h = desk();
    let file = h.p.doc.family_to_file(h.family).unwrap();
    let mut other = project();
    let family = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.doc.family_to_file(family).unwrap(), file);
    let kind = other.doc.types_of(family)[0];
    let l1 = other.l1;
    let placed = other
        .doc
        .transact("Place", |t| {
            t.place_component(kind, l1, 0.0, Point2::new(0.0, 0.0))
        })
        .unwrap();
    // Loading a changed one updates what is there.
    let wider = file.replace("-400", "-500");
    let again = other
        .doc
        .transact("Load", |t| t.load_family_file(&wider))
        .unwrap();
    assert_eq!(again, family);
    let model = BuildingModel::new(&other.doc);
    let front = model.components()[&placed].prisms[0]
        .outline
        .iter()
        .map(|p| p.y);
    assert_eq!(front.fold(0.0, f64::min), -500.0);
    for bad in ["{}", "[1]", &file.replace("paramaxis-family", "other")] {
        assert!(
            other
                .doc
                .transact("Bad", |t| t.load_family_file(bad))
                .is_err()
        );
    }
}
