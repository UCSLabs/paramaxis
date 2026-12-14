//! Keynotes that say what something, or what it is made of, has for its own.

mod common;
use common::*;
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// A wall and a floor, each with two materials.
fn built() -> (Project, ElementId, ElementId, [ElementId; 2]) {
    let mut p = project();
    let wall = p.wall_to_l2();
    let (l1, walls) = (p.l1, p.doc.default_wall_type());
    let (floor, made) = p
        .doc
        .transact("Materials", |t| {
            let [brick, block] = ["Facing Brick", "Concrete Block"].map(|n| t.add_material(n));
            let (brick, block) = (brick?, block?);
            let of = |material, thickness| Layer {
                material: Some(material),
                ..Layer::new(LayerFunction::Structure, thickness)
            };
            let both =
                || WallStructure::new(vec![], vec![of(brick, 100.0), of(block, 100.0)], vec![]);
            t.set_structure(walls, both()?)?;
            let corners = vec![
                at(0.0, -100.0),
                at(5000.0, -100.0),
                at(5000.0, -4000.0),
                at(0.0, -4000.0),
            ];
            let kind = t.types_in(Category::Floors)[0];
            t.set_structure(kind, both()?)?;
            let floor = t.create_slab(kind, l1, 0.0, vec![corners])?;
            Ok((floor, [brick, block]))
        })
        .unwrap();
    (p, wall, floor, made)
}

#[test]
fn materials_are_found_where_they_are() {
    let (p, wall, floor, [brick, block]) = built();
    let model = BuildingModel::new(&p.doc);
    let of = |id, at, side| p.doc.material_at(&model, id, at, side);
    // The exterior is to the north.
    assert_eq!(of(wall, at(1000.0, 50.0), None), Some(brick));
    assert_eq!(of(wall, at(1000.0, -50.0), None), Some(block));
    assert_eq!(of(floor, at(1000.0, -2000.0), None), Some(brick));
    // Cut through.
    let west = (1.0, 0.0);
    assert_eq!(
        of(wall, at(1000.0, -50.0), Some((900.0, west))),
        Some(block)
    );
    assert_eq!(
        of(floor, at(1000.0, -2000.0), Some((-50.0, west))),
        Some(brick)
    );
    assert_eq!(
        of(floor, at(1000.0, -2000.0), Some((-150.0, west))),
        Some(block)
    );
    // Seen from either side.
    let far = at(1000.0, 9.0e6);
    assert_eq!(of(wall, far, Some((900.0, (0.0, -1.0)))), Some(brick));
    assert_eq!(of(wall, far, Some((900.0, (0.0, 1.0)))), Some(block));
}

#[test]
fn keynotes_follow_what_they_are_about() {
    let (mut p, wall, _, [brick, _]) = built();
    let view = p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap();
    let key = |about| Draft::Keynote {
        at: at(2000.0, 900.0),
        to: at(1000.0, 50.0),
        key: String::new(),
        about: Some(about),
    };
    let material = KeynoteOf::Material {
        of: wall,
        material: brick,
    };
    let [one, two] = [KeynoteOf::Element(wall), material].map(|about| {
        let made = p
            .doc
            .transact("Keynote", |t| t.create_draft(view, key(about)));
        made.unwrap()
    });
    let shown = |doc: &Document| {
        let model = BuildingModel::new(doc);
        let all = doc.annotations(view, &model).into_iter();
        let all = all.filter_map(|(_, a)| match a {
            Annotation::Drawn(_, d) => d.label.map(|l| l.1),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    assert_eq!(shown(&p.doc), ["?", "?"]);
    assert!(p.doc.keynotes_used().is_empty());

    // Saying what one is says it for the type, or for the material.
    p.doc.transact("Key", |t| t.set_key(one, "F10")).unwrap();
    p.doc.transact("Key", |t| t.set_key(two, "Z2")).unwrap();
    assert_eq!(shown(&p.doc), ["F10", "Z2"]);
    let kind = p.doc.default_wall_type();
    assert_eq!(p.value(kind, BuiltIn::Keynote), Value::Text("F10".into()));
    assert_eq!(p.doc.material(brick).unwrap().keynote, "Z2");
    p.set(kind, BuiltIn::Keynote, Value::Text("F20".into()))
        .unwrap();
    assert_eq!(shown(&p.doc), ["F20", "Z2"]);
    assert_eq!(p.doc.keynotes_used().len(), 2);

    // They go with what they point to.
    p.doc.transact("Delete", |t| t.delete(wall)).unwrap();
    assert!(p.doc.draft(one).is_none() && p.doc.draft(two).is_none());
}
