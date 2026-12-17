//! What doors, windows, structure and the parts of families are made of.

mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

fn material(p: &mut Project, name: &str) -> ElementId {
    p.doc
        .transact("Material", |t| t.add_material(name))
        .unwrap()
}

fn set(p: &mut Project, id: ElementId, what: impl Into<ParameterId>, to: Option<ElementId>) {
    let (what, to) = (what.into(), Value::Material(to));
    p.doc
        .transact("Set", |t| t.set_parameter(id, what, to))
        .unwrap();
}

#[test]
fn doors_are_made_of_what_their_type_says() {
    let mut p = project();
    let placement = p.placement(WallExtent::Up(3000.0));
    let wall = p.wall(&placement);
    let l1 = p.l1;
    let kind = p.doc.transact("Door", |t| {
        let family = t.load_design("Door", Design::SingleDoor)?;
        let kind = t.create_type(family, "Usual")?;
        t.place_opening(&OpeningPlacement {
            type_id: kind,
            host: wall,
            level: l1,
            along: 2000.0,
            sill: 0.0,
            opens_out: false,
            hinge_far: false,
        })?;
        Ok(kind)
    });
    let kind = kind.unwrap();
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let coats = |m: &BuildingModel| m.walls()[&wall].openings()[0].coats;
    assert_eq!(coats(&model), [None; 3]);
    let usual = p.doc.parameter(kind, BuiltIn::PanelMaterial).unwrap();
    assert_eq!(usual.value, Some(Value::Material(None)));

    let oak = material(&mut p, "Oak");
    set(&mut p, kind, BuiltIn::PanelMaterial, Some(oak));
    let follow = |p: &mut Project, m: &mut BuildingModel| {
        let changes = p.doc.take_changes();
        m.update(&p.doc, Some(&changes));
        assert_eq!(m.walls(), BuildingModel::new(&p.doc).walls());
    };
    follow(&mut p, &mut model);
    let look = p.doc.material(oak).unwrap().coat;
    assert_eq!(coats(&model), [None, Some(look), None]);
    assert_eq!(p.doc.uses_of_material(oak), [(kind, 1)]);

    // Painting the oak paints the door.
    let red = Color { r: 200, g: 0, b: 0 };
    let mut painted = p.doc.material(oak).unwrap().clone();
    painted.coat.color = red;
    p.doc
        .transact("Paint", |t| t.set_material(oak, painted))
        .unwrap();
    follow(&mut p, &mut model);
    assert_eq!(coats(&model)[1].unwrap().color, red);

    p.doc = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(coats(&BuildingModel::new(&p.doc))[1].unwrap().color, red);
    // Without it the door is as it was.
    p.doc
        .transact("Delete", |t| t.delete(oak).map(|_| ()))
        .unwrap();
    assert_eq!(coats(&BuildingModel::new(&p.doc)), [None; 3]);
    assert!(Document::from_file(&p.doc.to_file()).is_ok());
    // Only a material will do.
    let wrong = Value::Material(Some(kind));
    let wrong = p.doc.transact("Wrong", |t| {
        t.set_parameter(kind, BuiltIn::FrameMaterial, wrong)
    });
    assert!(wrong.is_err());
}

#[test]
fn structure_is_finished_in_a_material() {
    let mut p = project();
    let mut types = p.doc.types_in(Category::StructuralFraming).into_iter();
    let ub = types
        .find(|t| p.doc.name(*t).unwrap().starts_with("UB 305"))
        .unwrap();
    let l2 = p.l2;
    let beam = p.doc.transact("Beam", |t| {
        t.create_beam(ub, l2, line(0.0, 0.0, 6000.0, 0.0), [0.0; 2])
    });
    let beam = beam.unwrap();
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let weight = |p: &Project, m: &BuildingModel| {
        let all = p
            .doc
            .common_parameters(&BTreeSet::from([beam]), Some(m))
            .unwrap();
        all.into_iter()
            .find(|q| q.name == BuiltIn::Weight.name())
            .unwrap()
            .value
    };
    let (before, heavy) = (model.components()[&beam].clone(), weight(&p, &model));
    let timber = material(&mut p, "Oak");
    set(&mut p, ub, BuiltIn::FinishMaterial, Some(timber));
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    let coat = p.doc.material(timber).unwrap().coat;
    let built = &model.components()[&beam];
    assert!(
        built
            .prisms
            .iter()
            .all(|p| (p.color, p.texture) == (coat.color, coat.texture))
    );
    assert_ne!(built.prisms[0].color, before.prisms[0].color);
    // How it looks is all that changes: it is as strong and as heavy.
    assert_eq!(weight(&p, &model), heavy);
    set(&mut p, ub, BuiltIn::FinishMaterial, None);
    assert_eq!(BuildingModel::new(&p.doc).components()[&beam], before);
}

#[test]
fn parts_of_families_are_of_what_each_type_says() {
    let mut p = project();
    let oak = material(&mut p, "Oak");
    let part = |name: &str, from: &str, to: &str, material: &str| Solid {
        name: name.into(),
        shape: SolidShape::Box {
            from: ["0".into(), "0".into(), from.into()],
            to: ["900".into(), "600".into(), to.into()],
        },
        color: Color { r: 1, g: 2, b: 3 },
        material: material.into(),
        visible: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    };
    let solids = vec![
        part("Leg", "0", "700", ""),
        part("Top", "700", "730", "Top Material"),
    ];
    let made = p.doc.transact("Table", |t| {
        let family = t.load_family("Table", Category::Furniture)?;
        let def = NewParameter::new("Top Material", DataType::Material, ParameterScope::Type);
        let top = t.add_family_parameter(family, def, Value::Material(None))?;
        t.set_solids(family, solids.clone())?;
        Ok((
            family,
            top,
            t.create_type(family, "Oak")?,
            t.create_type(family, "Plain")?,
        ))
    });
    let (family, top, fine, plain) = made.unwrap();
    assert_eq!(
        p.doc.material_parameters(family),
        [(top, "Top Material".into())]
    );
    set(&mut p, fine, top, Some(oak));
    let colors = |doc: &Document, kind| -> Vec<Color> {
        let parts = doc.prisms(kind, None, 200.0).unwrap();
        parts.iter().map(|p| p.color).collect()
    };
    let own = Color { r: 1, g: 2, b: 3 };
    let coat = p.doc.material(oak).unwrap().coat;
    assert_eq!(colors(&p.doc, fine), [own, coat.color]);
    assert_eq!(colors(&p.doc, plain), [own; 2]);
    assert_eq!(
        p.doc.prisms(fine, None, 200.0).unwrap()[1].texture,
        coat.texture
    );
    assert_eq!(p.doc.uses_of_material(oak), [(fine, 0)]);
    // A part cannot be of what there is not, and what is used is kept.
    let wrong = vec![part("Leg", "0", "700", "Leg Material")];
    assert!(
        p.doc
            .transact("Wrong", |t| t.set_solids(family, wrong))
            .is_err()
    );
    assert!(
        p.doc
            .transact("Gone", |t| t.delete(top).map(|_| ()))
            .is_err()
    );

    // Files of families have materials by name, and bring those along.
    let file = p.doc.family_to_file(family).unwrap();
    let mut other = project();
    let loaded = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    let mut types = other.doc.types_of(loaded).into_iter();
    let same = types.find(|t| other.doc.name(*t) == Ok("Oak")).unwrap();
    assert_eq!(colors(&other.doc, same), [own, coat.color]);
    let count = other.doc.materials().len();
    other
        .doc
        .transact("Again", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.doc.materials().len(), count);
    assert_eq!(other.doc.family_to_file(loaded).unwrap(), file);

    // What new types start with goes too, if that is deleted.
    let made = p.doc.transact("Default", |t| {
        let def = NewParameter::new("Leg Material", DataType::Material, ParameterScope::Type);
        t.add_family_parameter(family, def, Value::Material(Some(oak)))
    });
    let leg = made.unwrap();
    p.doc
        .transact("Delete", |t| t.delete(oak).map(|_| ()))
        .unwrap();
    assert_eq!(p.doc.parameter_default(leg), Some(Value::Material(None)));
    assert_eq!(colors(&p.doc, fine), [own; 2]);
    assert!(Document::from_file(&p.doc.to_file()).is_ok());
}
