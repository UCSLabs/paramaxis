//! Spec 2.1: category > family > type > instance, and object styles.

mod common;
use common::*;
use paramaxis_core::*;

#[test]
fn an_instance_resolves_up_to_its_category() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let ty = p.doc.type_of(wall).unwrap();
    let family = p.doc.family_of(wall).unwrap();
    assert_eq!(ty, p.doc.default_wall_type());
    assert_eq!(family, p.doc.wall_family());
    assert_eq!(p.doc.name(family), Ok("Basic Wall"));
    assert_eq!(p.doc.family_kind(family), Ok(FamilyKind::System));
    assert_eq!(p.doc.types_of(family), [ty]);
    assert_eq!(p.doc.instances_of(ty), [wall]);
    for id in [wall, ty, family] {
        assert_eq!(p.doc.category(id), Ok(Category::Walls));
    }
    assert_eq!(p.doc.category(p.l1), Ok(Category::Levels));
}

#[test]
fn categories_cover_all_four_kinds() {
    for (category, kind) in [
        (Category::Walls, CategoryKind::Model),
        (Category::Dimensions, CategoryKind::Annotation),
        (Category::AnalyticalMembers, CategoryKind::AnalyticalModel),
        (Category::ImportsInFamilies, CategoryKind::Imported),
    ] {
        assert_eq!(category.kind(), kind);
    }
}

#[test]
fn object_styles_hold_category_and_subcategory_graphics() {
    let mut p = project();
    let style = ObjectStyle {
        graphics: Graphics {
            color: Some(Color { r: 255, g: 0, b: 0 }),
            weight: Some(4),
            cut_weight: Some(6),
            pattern: Some(LinePattern::Dashed),
            ..Graphics::default()
        },
        material: None,
    };
    p.doc
        .transact("Object Styles", |t| {
            t.set_object_style(Category::Walls, None, style.clone())?;
            t.add_subcategory(Category::Walls, "Trim")?;
            t.set_object_style(Category::Walls, Some("Trim"), style.clone())
        })
        .unwrap();
    assert_eq!(p.doc.object_style(Category::Walls, None), Some(&style));
    assert_eq!(
        p.doc.object_style(Category::Walls, Some("Trim")),
        Some(&style)
    );
    assert_ne!(
        p.doc.object_style(Category::Walls, Some("Common Edges")),
        Some(&style)
    );

    let mut t = p.doc.begin("Invalid");
    let mut heavy = style.clone();
    heavy.graphics.weight = Some(17);
    assert!(t.set_object_style(Category::Walls, None, heavy).is_err());
    let mut faded = style.clone();
    faded.graphics.halftone = true;
    assert!(t.set_object_style(Category::Walls, None, faded).is_err());
    // Furniture is never cut, so a cut weight makes no sense.
    assert!(
        t.set_object_style(Category::Furniture, None, style)
            .is_err()
    );
    assert_eq!(
        t.add_subcategory(Category::Walls, "Trim"),
        Err(Error::DuplicateName("Trim".into()))
    );
}

#[test]
fn only_user_subcategories_can_be_deleted() {
    let mut p = project();
    let custom = p
        .doc
        .transact("New", |t| t.add_subcategory(Category::Doors, "Handle"))
        .unwrap();
    assert_eq!(
        p.doc.subcategories(Category::Doors),
        ["Frame/Mullion", "Glass", "Opening", "Panel", "Handle"]
    );
    p.doc.transact("Delete", |t| t.delete(custom)).unwrap();
    assert!(!p.doc.subcategories(Category::Doors).contains(&"Handle"));
}

#[test]
fn system_families_cannot_be_loaded_renamed_extended_or_deleted() {
    let mut p = project();
    let walls = p.doc.wall_family();
    let mut t = p.doc.begin("Try");
    assert!(matches!(
        t.load_family("My Wall", Category::Walls),
        Err(Error::Locked(_))
    ));
    assert!(matches!(t.create_type(walls, "X"), Err(Error::Locked(_))));
    assert!(matches!(t.rename(walls, "X"), Err(Error::Locked(_))));
    assert!(matches!(t.delete(walls), Err(Error::Locked(_))));
}

#[test]
fn loadable_families_hold_many_types_and_instances() {
    let mut p = project();
    let (l1, at) = (p.l1, Point2::new(0.0, 0.0));
    p.doc
        .transact("Load", |t| {
            let desk = t.load_family("Desk", Category::Furniture)?;
            let small = t.create_type(desk, "1200")?;
            let large = t.create_type(desk, "1800")?;
            let a = t.place_component(small, l1, 0.0, at)?;
            let b = t.place_component(small, l1, 0.0, at)?;
            assert_eq!(t.types_of(desk), [small, large]);
            assert_eq!(t.instances_of(small), [a, b]);
            t.change_type(b, large)?;
            assert_eq!(t.instances_of(large), [b]);
            assert_eq!(
                t.load_family("Desk", Category::Furniture),
                Err(Error::DuplicateName("Desk".into()))
            );
            assert_eq!(
                t.create_type(desk, "1200"),
                Err(Error::DuplicateName("1200".into()))
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn in_place_families_are_one_offs() {
    let mut p = project();
    let (l1, at) = (p.l1, Point2::new(0.0, 0.0));
    let mut t = p.doc.begin("Model In-Place");
    let (family, ty) = t
        .create_in_place_family("Plinth", Category::GenericModels)
        .unwrap();
    assert_eq!(t.family_kind(family), Ok(FamilyKind::InPlace));
    t.place_component(ty, l1, 0.0, at).unwrap();
    assert!(t.place_component(ty, l1, 0.0, at).is_err());
    assert!(t.create_type(family, "Second").is_err());
    assert!(t.duplicate_type(ty, "Second").is_err());
    assert!(t.create_in_place_family("Tag", Category::DoorTags).is_err());
}

#[test]
fn changing_a_type_parameter_affects_every_instance() {
    let mut p = project();
    let (a, b) = (p.wall_to_l2(), p.wall_to_l2());
    let ty = p.doc.default_wall_type();
    let other = p
        .doc
        .transact("Duplicate", |t| t.duplicate_type(ty, "Thick"))
        .unwrap();
    let c = p.wall_to_l2();
    p.doc
        .transact("Type", |t| {
            t.change_type(c, other)?;
            t.set_structure(ty, WallStructure::single(300.0)?)
        })
        .unwrap();
    let width = |id| p.doc.wall_geometry(id).unwrap().width;
    assert_eq!([width(a), width(b), width(c)], [300.0, 300.0, 200.0]);
}

#[test]
fn types_only_change_within_a_category() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l1 = p.l1;
    let mut t = p.doc.begin("Try");
    let desk = t.load_family("Desk", Category::Furniture).unwrap();
    let desk_type = t.create_type(desk, "A").unwrap();
    let (_, in_place_wall) = t
        .create_in_place_family("Odd wall", Category::Walls)
        .unwrap();
    assert!(t.change_type(wall, desk_type).is_err());
    assert!(t.change_type(wall, in_place_wall).is_err());
    let wall_type = t.default_wall_type();
    assert!(
        t.place_component(wall_type, l1, 0.0, Point2::new(0.0, 0.0))
            .is_err()
    );
}

#[test]
fn deleting_a_type_takes_its_instances_but_the_last_type_stays() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let ty = p.doc.default_wall_type();
    assert!(matches!(p.doc.deletion_impact(ty), Err(Error::InUse(_))));
    p.doc
        .transact("Duplicate", |t| t.duplicate_type(ty, "Other"))
        .unwrap();
    let impact = p.doc.deletion_impact(ty).unwrap();
    assert_eq!(impact.deleted, [ty, wall]);
    assert_eq!(p.doc.transact("Delete", |t| t.delete(ty)), Ok(impact));
    assert_eq!(p.doc.type_of(wall), Err(Error::NotFound(wall)));
}

#[test]
fn deleting_a_family_takes_types_instances_and_parameters() {
    let mut p = project();
    let l1 = p.l1;
    let before = p.doc.clone();
    let family = p
        .doc
        .transact("Load", |t| {
            let f = t.load_family("Desk", Category::Furniture)?;
            let ty = t.create_type(f, "A")?;
            t.place_component(ty, l1, 0.0, Point2::new(0.0, 0.0))?;
            let def = NewParameter::new("Depth", DataType::Length, ParameterScope::Type);
            let depth = t.add_family_parameter(f, def, Value::Length(1.0))?;
            let def = NewParameter::new("Half", DataType::Length, ParameterScope::Type);
            let half = t.add_family_parameter(f, def, Value::Length(1.0))?;
            t.set_formula(half, Some("Depth / 2"))?;
            assert!(matches!(t.delete(depth), Err(Error::InUse(_))));
            Ok(f)
        })
        .unwrap();
    let impact = p.doc.transact("Delete", |t| t.delete(family)).unwrap();
    assert_eq!(impact.deleted.len(), 5);
    assert!(p.doc.same_contents(&before));
}
