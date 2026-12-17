//! What things are made of, and how it shows.

mod common;
use common::*;
use paramaxis_core::*;

#[test]
fn faces_look_like_their_outermost_layers() {
    let mut p = project();
    let placement = p.placement(WallExtent::UpToLevel(p.l2));
    let wall = p.wall(&placement);
    let kind = p.doc.default_wall_type();
    let mut model = BuildingModel::new(&p.doc);
    assert_eq!(model.walls()[&wall].coats, [None; 2]);

    p.doc.take_changes();
    let brick = p.doc.transact("Materials", |t| {
        let made = t.add_usual_materials()?;
        assert_eq!(made.len(), USUAL.len());
        assert!(t.add_usual_materials()?.is_empty());
        let named = |name: &str| made.iter().copied().find(|m| t.name(*m) == Ok(name));
        let (brick, plaster) = (named("Facing Brick"), named("Plaster"));
        let layer = |function, thickness, material| Layer {
            material,
            ..Layer::new(function, thickness)
        };
        let outside = vec![
            // Too thin to be seen.
            layer(LayerFunction::Membrane, 0.0, plaster),
            layer(LayerFunction::Finish, 102.5, brick),
        ];
        let core = vec![Layer::new(LayerFunction::Structure, 100.0)];
        let inside = vec![layer(LayerFunction::Finish, 12.5, plaster)];
        t.set_structure(kind, WallStructure::new(outside, core, inside)?)?;
        Ok(brick.unwrap())
    });
    let brick = brick.unwrap();
    let changed = p.doc.take_changes();
    assert!(model.update(&p.doc, Some(&changed)).contains(&wall));
    let textures = |model: &BuildingModel| model.walls()[&wall].coats.map(|c| c.unwrap().texture);
    assert_eq!(textures(&model), [Texture::Brick, Texture::Plaster]);
    assert_eq!(p.doc.uses_of_material(brick), [(kind, 1)]);

    // A new look reaches what is built of it, and going back does too.
    let mut look = p.doc.material(brick).unwrap().clone();
    look.name = "Ashlar".into();
    look.coat.texture = Texture::Stone;
    p.doc
        .transact("Look", |t| t.set_material(brick, look.clone()))
        .unwrap();
    let changed = p.doc.take_changes();
    assert!(model.update(&p.doc, Some(&changed)).contains(&wall));
    assert_eq!(textures(&model)[0], Texture::Stone);
    assert_eq!(p.doc.name(brick), Ok("Ashlar"));
    look.name = "Plaster".into();
    let clash = p.doc.transact("Look", |t| t.set_material(brick, look));
    assert!(clash.is_err());
    p.doc.undo(1);
    let changed = p.doc.take_changes();
    model.update(&p.doc, Some(&changed));
    assert_eq!(textures(&model)[0], Texture::Brick);

    // Layers do without a material that is gone.
    p.doc.transact("Delete", |t| t.delete(brick)).unwrap();
    let changed = p.doc.take_changes();
    model.update(&p.doc, Some(&changed));
    assert_eq!(model.walls()[&wall].coats[0], None);
}

#[test]
fn project_parameters_can_hold_materials() {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(3000.0)));
    let (param, oak) = p
        .doc
        .transact("Lining", |t| {
            let def = NewParameter::new("Lining", DataType::Material, ParameterScope::Instance);
            let param = t.add_project_parameter(def, &[Category::Walls])?;
            let oak = t.add_material("Oak")?;
            t.set_parameter(wall, param, Value::Material(Some(oak)))?;
            Ok((param, oak))
        })
        .unwrap();
    assert_eq!(p.value(wall, param), Value::Material(Some(oak)));
    // Only a material will do.
    let level = p.l1;
    let wrong = p.doc.transact("Wrong", |t| {
        t.set_parameter(wall, param, Value::Material(Some(level)))
    });
    assert!(wrong.is_err());
    // It is kept, and goes with its material.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    let kept = again.parameter(wall, param).unwrap().value;
    assert_eq!(kept, Some(Value::Material(Some(oak))));
    p.doc.transact("Gone", |t| t.delete(oak)).unwrap();
    let left = p.doc.parameter(wall, param).unwrap().value;
    assert!(
        matches!(left, None | Some(Value::Material(None))),
        "{left:?}"
    );
}
