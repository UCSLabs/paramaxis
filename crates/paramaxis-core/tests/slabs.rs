//! Floors, ceilings and flat roofs.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

fn rectangle(x1: f64, y1: f64, x2: f64, y2: f64) -> Loop {
    [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        .map(|(x, y)| Point2::new(x, y))
        .to_vec()
}

fn kind(doc: &Document, category: Category) -> ElementId {
    doc.types_of(doc.system_family(category).unwrap())[0]
}

fn slab(p: &mut Project, category: Category, loops: Vec<Loop>) -> Result<ElementId> {
    let (kind, level) = (kind(&p.doc, category), p.l2);
    p.doc
        .transact("Slab", |t| t.create_slab(kind, level, 100.0, loops))
}

#[test]
fn floors_hang_below_their_height_and_the_rest_stand_on_it() {
    let mut p = project();
    for (category, bottom, top) in [
        (Category::Floors, 2900.0, 3100.0),
        (Category::Roofs, 3100.0, 3350.0),
        (Category::Ceilings, 3100.0, 3150.0),
    ] {
        let id = slab(&mut p, category, vec![rectangle(0.0, 0.0, 5000.0, 4000.0)]).unwrap();
        let shape = p.doc.slab_shape(id).unwrap();
        assert_eq!((shape.bottom, shape.top), (bottom, top), "{category:?}");
        assert_eq!(p.doc.category(id), Ok(category));
        assert_eq!(p.value(id, BuiltIn::Area), Value::Area(20_000_000.0));
        assert_eq!(p.value(id, BuiltIn::Perimeter), Value::Length(18_000.0));
    }
}

#[test]
fn holes_and_islands_count() {
    let mut p = project();
    let loops = vec![
        rectangle(1000.0, 1000.0, 4000.0, 3000.0), // a hole, listed first
        rectangle(0.0, 0.0, 5000.0, 4000.0),
        rectangle(2000.0, 1500.0, 3000.0, 2500.0), // solid again inside it
        rectangle(6000.0, 0.0, 7000.0, 1000.0),    // apart from the rest
    ];
    let id = slab(&mut p, Category::Floors, loops).unwrap();
    let shape = p.doc.slab_shape(id).unwrap();
    assert_eq!(shape.area(), 20e6 - 6e6 + 1e6 + 1e6);
    assert_eq!(shape.volume(), 16e6 * 200.0);
    let mut holes: Vec<_> = shape.regions().iter().map(|r| r.holes.len()).collect();
    holes.sort_unstable();
    assert_eq!(holes, [0, 0, 1]);
    let on = |x, y| shape.covers(Point2::new(x, y));
    assert_eq!(
        [
            on(500.0, 500.0),
            on(1500.0, 1200.0),
            on(2500.0, 2000.0),
            on(5500.0, 500.0)
        ],
        [true, false, true, false]
    );
}

#[test]
fn impossible_boundaries_are_refused() {
    let mut p = project();
    let square = || rectangle(0.0, 0.0, 1000.0, 1000.0);
    let at = |points: &[(f64, f64)]| -> Loop {
        points.iter().map(|&(x, y)| Point2::new(x, y)).collect()
    };
    for (why, loops) in [
        ("nothing", vec![]),
        ("two points", vec![at(&[(0.0, 0.0), (1.0, 0.0)])]),
        (
            "bow tie",
            vec![at(&[
                (0.0, 0.0),
                (1000.0, 1000.0),
                (1000.0, 0.0),
                (0.0, 1000.0),
            ])],
        ),
        ("flat", vec![at(&[(0.0, 0.0), (1000.0, 0.0), (500.0, 0.0)])]),
        (
            "spike",
            vec![at(&[
                (0.0, 0.0),
                (1000.0, 0.0),
                (1000.0, 1000.0),
                (1000.0, 500.0),
                (0.0, 500.0),
            ])],
        ),
        (
            "crossing loops",
            vec![square(), rectangle(500.0, 500.0, 1500.0, 1500.0)],
        ),
        (
            "touching loops",
            vec![square(), rectangle(1000.0, 0.0, 2000.0, 1000.0)],
        ),
        (
            "hole on the edge",
            vec![square(), rectangle(0.0, 200.0, 300.0, 400.0)],
        ),
        (
            "not finite",
            vec![at(&[(0.0, 0.0), (f64::NAN, 0.0), (0.0, 9.0)])],
        ),
        (
            "repeated point",
            vec![at(&[(0.0, 0.0), (0.0, 0.0), (900.0, 0.0), (0.0, 900.0)])],
        ),
    ] {
        assert!(slab(&mut p, Category::Floors, loops).is_err(), "{why}");
    }
    // Corners in line with each other are fine, as are concave shapes.
    let concave = at(&[
        (0.0, 0.0),
        (500.0, 0.0),
        (1000.0, 0.0),
        (1000.0, 1000.0),
        (500.0, 400.0),
        (0.0, 1000.0),
    ]);
    assert!(slab(&mut p, Category::Floors, vec![concave]).is_ok());
    let (wall, level) = (p.doc.default_wall_type(), p.l1);
    let wrong = p
        .doc
        .transact("Wrong", |t| t.create_slab(wall, level, 0.0, vec![square()]));
    assert!(wrong.is_err());
}

#[test]
fn slabs_follow_levels_types_and_edits() {
    let mut p = project();
    let id = slab(
        &mut p,
        Category::Floors,
        vec![rectangle(0.0, 0.0, 5000.0, 4000.0)],
    )
    .unwrap();
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let (l1, l2, ty) = (p.l1, p.l2, kind(&p.doc, Category::Floors));
    let wide = vec![rectangle(0.0, 0.0, 6000.0, 4000.0)];
    let span = |p: &Project| {
        let s = p.doc.slab_shape(id).unwrap();
        (s.bottom, s.top)
    };
    p.doc
        .transact("Level", |t| t.move_level(l2, 3500.0))
        .unwrap();
    assert_eq!(span(&p), (3400.0, 3600.0));
    p.set(ty, BuiltIn::Thickness, Value::Length(300.0)).unwrap();
    assert_eq!(span(&p), (3300.0, 3600.0));
    p.set(id, BuiltIn::HeightOffset, Value::Length(0.0))
        .unwrap();
    p.set(id, BuiltIn::Level, Value::Element(Some(l1))).unwrap();
    assert_eq!(span(&p), (-300.0, 0.0));
    p.doc
        .transact("Edit", |t| t.set_slab_boundary(id, wide))
        .unwrap();
    let shift = Transform::translation(0.0, 1000.0);
    p.doc
        .transact("Move", |t| t.transform(&BTreeSet::from([id]), &shift))
        .unwrap();
    assert!(
        p.doc
            .slab_shape(id)
            .unwrap()
            .covers(Point2::new(5900.0, 4900.0))
    );

    let touched = model.update(&p.doc, Some(&p.doc.clone().take_changes()));
    assert!(touched.contains(&id));
    assert_eq!(model.slabs()[&id], p.doc.slab_shape(id).unwrap());
    let impact = p.doc.deletion_impact(l1).unwrap();
    assert!(impact.deleted.contains(&id));
    p.doc.take_changes();
    p.doc.transact("Delete", |t| t.delete(id)).unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert!(model.slabs().is_empty());
}

#[test]
fn faces_have_patterns_that_start_from_their_middle() {
    let mut p = project();
    let id = slab(
        &mut p,
        Category::Ceilings,
        vec![rectangle(0.0, 0.0, 5000.0, 4000.0)],
    )
    .unwrap();
    assert_eq!(p.doc.face_of(id, true), None, "nothing it is made of");
    let kind = kind(&p.doc, Category::Ceilings);
    let layer = |material, thickness| Layer {
        material: Some(material),
        ..Layer::new(LayerFunction::Finish, thickness)
    };
    let (tile, board) = p
        .doc
        .transact("Tiles", |t| {
            let tile = t.add_material("Ceiling Tile")?;
            let board = t.add_material("Plasterboard")?;
            let core = vec![layer(board, 12.0), layer(tile, 20.0)];
            t.set_structure(kind, WallStructure::new(vec![], core, vec![])?)?;
            Ok((tile, board))
        })
        .unwrap();
    assert_eq!(p.doc.material(board).unwrap().coat.face, Hatch::None);
    assert_eq!(p.doc.face_of(id, false), None, "boards are on top");
    let laid = p.doc.face_of(id, true).unwrap();
    assert_eq!((laid.hatch, laid.turn), (Hatch::Grid600, 0.0));
    assert!((laid.at.x - 2500.0).hypot(laid.at.y - 2000.0) < 1e-6);

    // Eight lines up the 5 m, with the same cut tile at both ends, and seven
    // across the 4 m.
    let shape = p.doc.slab_shape(id).unwrap();
    let loops: Vec<_> = shape.loops.iter().map(|l| &l[..]).collect();
    let lines = p.doc.patterns().laid(&laid, &loops, Sizes::model(100.0));
    let upright = lines.iter().filter(|[a, b]| (a.x - b.x).abs() < 1e-3);
    let mut across: Vec<_> = upright.map(|[a, _]| a.x.round()).collect();
    across.sort_by(f64::total_cmp);
    across.dedup();
    assert_eq!(across.len(), 9, "{across:?}");
    assert_eq!((across[0], across[8]), (100.0, 4900.0));

    // Moved and turned with what it is on.
    p.doc
        .transact("Lay", |t| {
            t.set_parameter(id, BuiltIn::PatternAcross, Value::Length(300.0))?;
            let ids = BTreeSet::from([id]);
            t.transform(&ids, &Transform::translation(1000.0, 0.0))?;
            let turn = std::f64::consts::FRAC_PI_2;
            t.transform(&ids, &Transform::rotation(Point2::new(0.0, 0.0), turn))
        })
        .unwrap();
    let laid = p.doc.face_of(id, true).unwrap();
    assert!((laid.turn - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert!(
        (laid.at.x + 2000.0).hypot(laid.at.y - 3800.0) < 1e-6,
        "{laid:?}"
    );

    // One of the project's own goes with it when it is deleted.
    let own = p
        .doc
        .transact("Own", |t| {
            let own = t.add_pattern(Pattern::plain("Planks", 0.0, 150.0, None))?;
            let face = Hatch::Own(own);
            let mut like = t.material(tile)?.clone();
            like.coat.face = face;
            t.set_material(tile, like)?;
            Ok(own)
        })
        .unwrap();
    assert_eq!(p.doc.face_of(id, true).unwrap().hatch, Hatch::Own(own));
    p.doc.transact("Delete", |t| t.delete(own)).unwrap();
    assert_eq!(p.doc.face_of(id, true), None);
}
