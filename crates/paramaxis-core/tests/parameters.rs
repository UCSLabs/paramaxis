//! Spec 2.2: named, typed parameters from every source.

mod common;
use common::*;
use paramaxis_core::*;

use DataType as D;
use ParameterScope::{Instance, Type};

fn def(name: &str, data_type: DataType, scope: ParameterScope) -> NewParameter {
    NewParameter::new(name, data_type, scope)
}

#[test]
fn every_data_type_round_trips_and_rejects_the_others() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l2 = p.l2;
    let material = p
        .doc
        .transact("Material", |t| t.add_material("Brick"))
        .unwrap();
    let values = [
        Value::Length(1.5),
        Value::Area(2.0),
        Value::Volume(3.0),
        Value::Angle(0.5),
        Value::Number(-7.25),
        Value::Integer(42),
        Value::Text("note".into()),
        Value::YesNo(true),
        Value::Material(Some(material)),
        Value::Url("https://example.com".into()),
        Value::Element(Some(l2)),
        Value::Currency(9.99),
    ];
    for (i, value) in values.iter().enumerate() {
        let name = format!("P{i}");
        let id = p
            .doc
            .transact("Add", |t| {
                t.add_project_parameter(def(&name, value.data_type(), Instance), &[Category::Walls])
            })
            .unwrap();
        assert_eq!(p.doc.parameter(wall, id).unwrap().value, None);
        p.set(wall, id, value.clone()).unwrap();
        assert_eq!(p.value(wall, id), *value);
        for other in values.iter().filter(|v| *v != value) {
            assert_eq!(
                p.set(wall, id, other.clone()),
                Err(Error::TypeMismatch {
                    parameter: name.clone()
                })
            );
        }
    }
}

#[test]
fn unusable_values_are_refused() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l1 = p.l1;
    for bad in [f64::NAN, f64::INFINITY] {
        assert!(matches!(
            p.set(wall, BuiltIn::BaseOffset, Value::Length(bad)),
            Err(Error::InvalidValue(_))
        ));
    }
    let id = p
        .doc
        .transact("Add", |t| {
            t.add_project_parameter(def("Skin", D::Material, Instance), &[Category::Walls])
        })
        .unwrap();
    assert!(matches!(
        p.set(wall, id, Value::Material(Some(l1))),
        Err(Error::WrongKind { .. })
    ));
}

#[test]
fn type_values_are_shared_and_instance_values_are_not() {
    let mut p = project();
    let (a, b) = (p.wall_to_l2(), p.wall_to_l2());
    let ty = p.doc.default_wall_type();
    let (rating, zone) = p
        .doc
        .transact("Add", |t| {
            Ok((
                t.add_project_parameter(def("Rating", D::Text, Type), &[Category::Walls])?,
                t.add_project_parameter(def("Zone", D::Text, Instance), &[Category::Walls])?,
            ))
        })
        .unwrap();
    p.set(ty, rating, Value::Text("EI60".into())).unwrap();
    p.set(a, zone, Value::Text("North".into())).unwrap();
    assert_eq!(p.value(ty, rating), Value::Text("EI60".into()));
    assert_eq!(p.doc.parameter(b, zone).unwrap().value, None);
    // Each parameter lives only at its own level of the hierarchy.
    for (target, parameter) in [(a, rating), (ty, zone)] {
        assert!(matches!(
            p.doc.parameter(target, parameter),
            Err(Error::NotApplicable { .. })
        ));
        assert!(p.set(target, parameter, Value::Text("x".into())).is_err());
    }
}

#[test]
fn project_parameters_reach_only_their_categories() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l1 = p.l1;
    let id = p
        .doc
        .transact("Add", |t| {
            t.add_project_parameter(def("Zone", D::Text, Instance), &[Category::Walls])
        })
        .unwrap();
    let names = |target| -> Vec<String> {
        let all = p.doc.parameters(target).unwrap();
        all.into_iter().map(|p| p.name).collect()
    };
    assert!(names(wall).contains(&"Zone".into()));
    assert_eq!(names(l1), ["Elevation", "Name"]);
    assert_eq!(
        p.doc.parameter(wall, id).unwrap().source,
        ParameterSource::Project
    );
    let mut t = p.doc.begin("None");
    assert!(
        t.add_project_parameter(def("Orphan", D::Text, Instance), &[])
            .is_err()
    );
}

#[test]
fn parameters_carry_their_group_and_source() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let offset = p.doc.parameter(wall, BuiltIn::BaseOffset).unwrap();
    assert_eq!(offset.group, ParameterGroup::Constraints);
    assert_eq!(offset.source, ParameterSource::BuiltIn);
    let mark = p.doc.parameter(wall, BuiltIn::Mark).unwrap();
    assert_eq!(mark.group, ParameterGroup::IdentityData);
    let mut phase = def("Stage", D::Text, Instance);
    phase.group = ParameterGroup::Phasing;
    let id = p
        .doc
        .transact("Add", |t| {
            t.add_project_parameter(phase, &[Category::Walls])
        })
        .unwrap();
    assert_eq!(
        p.doc.parameter(wall, id).unwrap().group,
        ParameterGroup::Phasing
    );
}

#[test]
fn shared_parameters_keep_one_identity() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let guid = SharedGuid(0xABCD);
    let shared = |name: &str, data_type| NewParameter {
        shared: Some(guid),
        ..def(name, data_type, Instance)
    };
    let id = p
        .doc
        .transact("Add", |t| {
            t.add_project_parameter(shared("Asset", D::Text), &[Category::Walls])
        })
        .unwrap();
    let source = p.doc.parameter(wall, id).unwrap().source;
    assert_eq!(source, ParameterSource::Shared(guid));
    assert!(source.is_taggable());
    assert!(!ParameterSource::Project.is_taggable());

    let mut t = p.doc.begin("Conflicts");
    let doors = &[Category::Doors];
    assert!(
        t.add_project_parameter(shared("Asset", D::Number), doors)
            .is_err()
    );
    assert!(
        t.add_project_parameter(shared("Other", D::Text), doors)
            .is_err()
    );
    assert!(
        t.add_project_parameter(shared("Asset", D::Text), doors)
            .is_ok()
    );
}

#[test]
fn names_are_unique_per_element() {
    let mut p = project();
    let mut t = p.doc.begin("Names");
    let walls = &[Category::Walls];
    t.add_project_parameter(def("Zone", D::Text, Instance), walls)
        .unwrap();
    for name in ["Zone", "Base Offset"] {
        assert_eq!(
            t.add_project_parameter(def(name, D::Text, Type), walls),
            Err(Error::DuplicateName(name.into()))
        );
    }
    for name in ["", " Zone", "a\nb"] {
        assert!(matches!(
            t.add_project_parameter(def(name, D::Text, Type), walls),
            Err(Error::InvalidName(_))
        ));
    }
    t.add_project_parameter(def("Zone", D::Text, Instance), &[Category::Doors])
        .unwrap();
}

#[test]
fn computed_parameters_are_read_only() {
    let mut p = project();
    let wall = p.wall_to_l2();
    for (target, parameter, value) in [
        (wall, BuiltIn::Length, Value::Length(5000.0)),
        (wall, BuiltIn::Area, Value::Area(15_000_000.0)),
        (wall, BuiltIn::Volume, Value::Volume(3_000_000_000.0)),
    ] {
        assert!(p.doc.parameter(target, parameter).unwrap().read_only);
        assert_eq!(p.value(target, parameter), value);
        assert_eq!(
            p.set(target, parameter, value),
            Err(Error::ReadOnly {
                parameter: parameter.name().into()
            })
        );
    }
}

#[test]
fn every_listed_parameter_can_be_read_and_writable_ones_rewritten() {
    let mut p = project();
    let connected = p.wall_to_l2();
    let free = p.wall(&p.placement(WallExtent::Up(2500.0)));
    let ty = p.doc.default_wall_type();
    for target in [connected, free, ty, p.l1] {
        for parameter in p.doc.parameters(target).unwrap() {
            let value = parameter.value.unwrap();
            assert_eq!(value.data_type(), parameter.data_type);
            if !parameter.read_only {
                let before = p.doc.clone();
                p.set(target, parameter.id, value.clone()).unwrap();
                assert_eq!(p.value(target, parameter.id), value, "{}", parameter.name);
                if target != connected && target != free {
                    continue;
                }
                assert_eq!(
                    p.doc.wall_geometry(target),
                    before.wall_geometry(target),
                    "{}",
                    parameter.name
                );
            }
        }
    }
}

/// A desk family with Width and Depth, where Top Area is computed per type
/// and Reach per instance.
fn desk(p: &mut Project) -> (ElementId, [ElementId; 5], ElementId) {
    let l1 = p.l1;
    p.doc
        .transact("Desk", |t| {
            let family = t.load_family("Desk", Category::Furniture)?;
            let mut add = |name, data_type, scope, default| {
                t.add_family_parameter(family, def(name, data_type, scope), default)
            };
            // Furniture has a mark already, but no width.
            let mark = add("Mark", D::Length, Type, Value::Length(0.0));
            assert_eq!(mark, Err(Error::DuplicateName("Mark".into())));
            let width = add("Desk Width", D::Length, Type, Value::Length(1200.0))?;
            let depth = add("Desk Depth", D::Length, Type, Value::Length(600.0))?;
            let area = add("Top Area", D::Area, Type, Value::Area(0.0))?;
            let arm = add("Arm", D::Length, Instance, Value::Length(100.0))?;
            let reach = add("Reach", D::Length, Instance, Value::Length(0.0))?;
            t.set_formula(area, Some("Desk Width * Desk Depth"))?;
            t.set_formula(reach, Some("sqrt(Top Area) + Arm"))?;
            let ty = t.create_type(family, "Standard")?;
            t.place_component(ty, l1, 0.0, Point2::new(0.0, 0.0))?;
            Ok((ty, [width, depth, area, arm, reach], family))
        })
        .unwrap()
}

#[test]
fn family_formulas_follow_their_inputs() {
    let mut p = project();
    let (ty, [width, depth, area, arm, reach], _) = desk(&mut p);
    let instance = p.doc.instances_of(ty)[0];
    assert_eq!(
        p.doc.parameter(ty, width).unwrap().source,
        ParameterSource::Family
    );
    assert_eq!(p.value(ty, area), Value::Area(720_000.0));

    p.set(ty, width, Value::Length(900.0)).unwrap();
    p.set(ty, depth, Value::Length(400.0)).unwrap();
    p.set(instance, arm, Value::Length(50.0)).unwrap();
    assert_eq!(p.value(ty, area), Value::Area(360_000.0));
    assert_eq!(p.value(instance, reach), Value::Length(650.0));

    assert!(p.doc.parameter(ty, area).unwrap().read_only);
    assert_eq!(
        p.set(ty, area, Value::Area(1.0)),
        Err(Error::ReadOnly {
            parameter: "Top Area".into()
        })
    );
    p.doc
        .transact("Clear", |t| t.set_formula(area, None))
        .unwrap();
    p.set(ty, area, Value::Area(1.0)).unwrap();
    assert_eq!(p.value(ty, area), Value::Area(1.0));
}

#[test]
fn bad_formulas_are_refused() {
    let mut p = project();
    let (_, [width, depth, area, ..], _) = desk(&mut p);
    let mut t = p.doc.begin("Formulas");
    assert_eq!(
        t.set_formula(width, Some("Top Area / Desk Depth")),
        Err(Error::CircularReference("Desk Width".into()))
    );
    assert!(matches!(
        t.set_formula(width, Some("Desk Width")),
        Err(Error::CircularReference(_))
    ));
    // Wrong units, an instance value used by a type, and an unknown name.
    for text in ["Desk Depth * 2 mm", "Arm", "Missing + 1 mm"] {
        assert!(
            matches!(t.set_formula(width, Some(text)), Err(Error::Formula(_))),
            "{text}"
        );
    }
    assert_eq!(t.formula(width), Ok(None));
    assert_eq!(t.formula(area), Ok(Some("Desk Width * Desk Depth")));
    assert!(t.set_formula(depth, Some("60 cm")).is_ok());
}

#[test]
fn a_formula_that_cannot_be_evaluated_rolls_the_edit_back() {
    let mut p = project();
    let (ty, [width, depth, area, ..], _) = desk(&mut p);
    p.doc
        .transact("Formula", |t| {
            t.set_formula(area, Some("Desk Width ^ 3 / Desk Depth"))
        })
        .unwrap();
    let before = p.doc.clone();
    assert!(matches!(
        p.set(ty, depth, Value::Length(0.0)),
        Err(Error::Formula(_))
    ));
    assert!(p.doc.same_contents(&before));
    p.set(ty, width, Value::Length(1.0)).unwrap();
}

#[test]
fn instances_drop_old_family_values_when_they_change_family() {
    let mut p = project();
    let (ty, [_, _, _, arm, _], _) = desk(&mut p);
    let instance = p.doc.instances_of(ty)[0];
    p.set(instance, arm, Value::Length(1.0)).unwrap();
    p.set(instance, BuiltIn::Mark, Value::Text("F1".into()))
        .unwrap();
    p.doc
        .transact("Swap", |t| {
            let chair = t.load_family("Chair", Category::Furniture)?;
            let chair_type = t.create_type(chair, "A")?;
            t.change_type(instance, chair_type)?;
            assert!(t.parameter(instance, arm).is_err());
            t.change_type(instance, ty)
        })
        .unwrap();
    assert_eq!(p.value(instance, arm), Value::Length(100.0));
    assert_eq!(p.value(instance, BuiltIn::Mark), Value::Text("F1".into()));
}

#[test]
fn global_parameters_hold_values_and_formulas() {
    let mut p = project();
    let mut t = p.doc.begin("Globals");
    let bay = t
        .add_global_parameter("Bay", Value::Length(6000.0))
        .unwrap();
    let half = t
        .add_global_parameter("Half Bay", Value::Length(0.0))
        .unwrap();
    t.set_formula(half, Some("Bay / 2")).unwrap();
    assert_eq!(t.global_value(half), Ok(Value::Length(3000.0)));
    t.set_global_value(bay, Value::Length(8000.0)).unwrap();
    assert_eq!(t.global_value(half), Ok(Value::Length(4000.0)));
    assert!(matches!(
        t.set_global_value(half, Value::Length(1.0)),
        Err(Error::ReadOnly { .. })
    ));
    assert!(matches!(
        t.set_global_value(bay, Value::Number(1.0)),
        Err(Error::TypeMismatch { .. })
    ));
    assert!(matches!(
        t.set_formula(bay, Some("Half Bay * 2")),
        Err(Error::CircularReference(_))
    ));
    assert!(matches!(t.delete(bay), Err(Error::InUse(_))));
    assert!(t.add_global_parameter("Bay", Value::YesNo(true)).is_err());
    assert!(t.add_global_parameter("sqrt", Value::YesNo(true)).is_err());
}

#[test]
fn deleting_a_parameter_or_material_clears_what_used_it() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let ty = p.doc.default_wall_type();
    let before = p.doc.clone();
    let (brick, skin) = p
        .doc
        .transact("Add", |t| {
            let brick = t.add_material("Brick")?;
            let skin =
                t.add_project_parameter(def("Skin", D::Material, Instance), &[Category::Walls])?;
            t.set_parameter(wall, skin, Value::Material(Some(brick)))?;
            let mut layer = Layer::new(LayerFunction::Structure, 200.0);
            layer.material = Some(brick);
            t.set_structure(ty, WallStructure::new(vec![], vec![layer], vec![])?)?;
            Ok((brick, skin))
        })
        .unwrap();
    let impact = p.doc.transact("Delete", |t| t.delete(brick)).unwrap();
    assert_eq!(impact.deleted, [brick]);
    assert_eq!(impact.changed, [ty, wall]);
    assert_eq!(p.value(wall, skin), Value::Material(None));
    assert_eq!(p.doc.wall_structure(ty).unwrap().core()[0].material, None);
    p.doc.transact("Delete", |t| t.delete(skin)).unwrap();
    assert!(p.doc.same_contents(&before));
}

#[test]
fn several_elements_share_what_they_have_in_common() {
    let mut p = project();
    let walls: Vec<_> = (0..6).map(|_| p.wall_to_l2()).collect();
    let l1 = p.l1;
    p.set(walls[2], BuiltIn::BaseOffset, Value::Length(100.0))
        .unwrap();
    p.set(walls[3], BuiltIn::TopConstraint, Value::Element(None))
        .unwrap();
    // Both few and many, as they are worked out differently.
    for count in [4, 6] {
        let some = walls[..count].iter().copied().collect();
        let common = p.doc.common_parameters(&some, None).unwrap();
        let find = |b: BuiltIn| common.iter().find(|p| p.id == b.into()).unwrap();
        assert_eq!(find(BuiltIn::BaseOffset).value, None);
        assert_eq!(find(BuiltIn::TopConstraint).value, None);
        assert_eq!(find(BuiltIn::Length).value, Some(Value::Length(5000.0)));
        assert!(find(BuiltIn::TopOffset).read_only && find(BuiltIn::UnconnectedHeight).read_only);
        assert!(!find(BuiltIn::BaseOffset).read_only);
    }
    let mixed = [walls[0], l1].into();
    assert_eq!(p.doc.common_parameters(&mixed, None), Ok(vec![]));
    assert_eq!(
        p.doc.common_parameters(&Default::default(), None),
        Ok(vec![])
    );
}

#[test]
fn what_a_parameter_is_known_by_is_written_one_way() {
    let guid = SharedGuid::random([0xff; 16]);
    let text = "ffffffff-ffff-4fff-bfff-ffffffffffff";
    assert_eq!(guid.to_string(), text);
    assert_eq!(SharedGuid::read(text), Some(guid));
    assert_eq!(
        SharedGuid::read(&format!("{{{}}}", text.to_uppercase())),
        Some(guid)
    );
    for wrong in ["", "ffff", "+fffffffffffffffffffffffffffffff", "é"] {
        assert_eq!(SharedGuid::read(wrong), None);
    }
    // Other projects know it by its name, so that stays, and so does this.
    let mut p = project();
    let def = NewParameter {
        shared: Some(guid),
        ..NewParameter::new("Asset", DataType::Text, ParameterScope::Instance)
    };
    let mut t = p.doc.begin("Add");
    let id = t.add_project_parameter(def, &[Category::Walls]).unwrap();
    assert!(t.rename(id, "Other").is_err());
    let now = t.project_parameter(id).unwrap();
    let none = ProjectParameter {
        shared: None,
        ..now.clone()
    };
    assert!(t.edit_project_parameter(id, none).is_err());
    // What is said about it can change, but is short.
    let mut said = now.clone();
    said.about = "x".repeat(MOST_ABOUT + 1);
    assert!(t.edit_project_parameter(id, said.clone()).is_err());
    said.about.pop();
    assert!(t.edit_project_parameter(id, said.clone()).is_ok());
    assert_eq!(t.about_parameter(id.into()), Some(said.about.as_str()));
    let doors = ProjectParameter {
        categories: [Category::Doors].into(),
        ..now
    };
    assert!(t.edit_project_parameter(id, doors).is_ok());
}
