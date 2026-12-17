//! Lines that families have for plans.

mod common;

use common::{Project, project};
use paramaxis_core::*;

fn part(name: &str, shape: SolidShape) -> Solid {
    Solid {
        name: name.into(),
        shape,
        color: Color { r: 9, g: 9, b: 9 },
        material: String::new(),
        visible: String::new(),
        in_plan: false,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Levels::default(),
        void: false,
        part: String::new(),
    }
}

fn s<const N: usize>(all: [&str; N]) -> [String; N] {
    all.map(String::from)
}

/// The leaf of a door when it is open, and the way that it goes.
fn swing() -> Vec<Solid> {
    let leaf = SolidShape::Line {
        path: vec![s(["-Width/2", "0"]), s(["-Width/2", "Width"])],
    };
    let arc = SolidShape::Arc {
        centre: s(["-Width/2", "0"]),
        from: s(["-Width/2", "Width"]),
        to: s(["Width/2", "0"]),
    };
    vec![part("Open leaf", leaf), part("Swing", arc)]
}

fn door(p: &mut Project, solids: Vec<Solid>, flips: [bool; 2]) -> [ElementId; 3] {
    let placement = p.placement(WallExtent::Up(3000.0));
    let wall = p.wall(&placement);
    let l1 = p.l1;
    let made = p.doc.transact("Door", |t| {
        let family = t.load_design("Drawn", Design::SingleDoor)?;
        let kind = t.create_type(family, "Usual")?;
        t.set_parameter(kind, BuiltIn::Width, Value::Length(900.0))?;
        t.set_solids(family, solids)?;
        let id = t.place_opening(&OpeningPlacement {
            type_id: kind,
            host: wall,
            level: l1,
            along: 2000.0,
            sill: 0.0,
            opens_out: flips[0],
            hinge_far: flips[1],
        })?;
        Ok([family, kind, id])
    });
    made.unwrap()
}

#[test]
fn lines_are_placed_and_turned_with_what_they_are_for() {
    for flips in [[false, false], [true, false], [false, true], [true, true]] {
        let mut p = project();
        let [family, kind, id] = door(&mut p, swing(), flips);
        assert!(p.doc.has_own_symbol(family));
        let model = BuildingModel::new(&p.doc);
        let shape = &model.components()[&id];
        // They are nothing that is really there.
        assert!(shape.prisms.is_empty());
        assert!(p.doc.prisms(kind, None, 200.0).unwrap().is_empty());
        let wall = model.walls().values().next().unwrap();
        assert!(!wall.openings()[0].has_parts);
        let [leaf, arc] = [0, 1].map(|i| shape.lines[i].line);
        assert!((leaf.length() - 900.0).abs() < 1e-6);
        assert!((arc.length() - 450.0 * std::f64::consts::PI).abs() < 1e-6);
        // A quarter of a circle round the hinge, whichever way it is turned.
        for q in arc.points() {
            let far = (q.x - leaf.start.x).hypot(q.y - leaf.start.y);
            assert!((far - 900.0).abs() < 1e-6, "{flips:?} {far}");
        }
        let start = Line2::new(leaf.end, arc.start);
        assert!((start.end.x - start.start.x).hypot(start.end.y - start.start.y) < 1e-6);
        // It opens to the side that it should.
        let side = wall.geometry.centerline.left_of(leaf.end)
            * wall
                .geometry
                .centerline
                .left_of(wall.geometry.exterior_face.at(0.0));
        assert_eq!(side > 0.0, flips[0], "{flips:?}");
    }
}

#[test]
fn lines_have_conditions_and_formulas_like_other_parts() {
    let mut p = project();
    let [family, kind, _] = door(&mut p, swing(), [false, false]);
    let made = p.doc.transact("Condition", |t| {
        let def = NewParameter::new("Shown", DataType::YesNo, ParameterScope::Type);
        let shown = t.add_family_parameter(family, def, Value::YesNo(true))?;
        let mut solids = swing();
        solids[1].visible = "Shown".into();
        t.set_solids(family, solids)?;
        Ok(shown)
    });
    let shown = made.unwrap();
    let count = |doc: &Document| doc.symbol_lines(kind, None, 200.0).unwrap().len();
    assert_eq!(count(&p.doc), 2);
    p.doc
        .transact("Hide", |t| {
            t.set_parameter(kind, shown, Value::YesNo(false))
        })
        .unwrap();
    assert_eq!(count(&p.doc), 1);
    // What they use stays, and what makes no sense is refused.
    assert!(
        p.doc
            .transact("Gone", |t| t.delete(shown).map(|_| ()))
            .is_err()
    );
    for path in [
        vec![],
        vec![s(["0", "0"])],
        vec![s(["0", "0"]), s(["0", "0"])],
        vec![s(["Nothing", "0"]), s(["0", "0"])],
    ] {
        let wrong = vec![part("Wrong", SolidShape::Line { path })];
        assert!(
            p.doc
                .transact("Wrong", |t| t.set_solids(family, wrong))
                .is_err()
        );
    }
    let round = SolidShape::Arc {
        centre: s(["0", "0"]),
        from: s(["500", "0"]),
        to: s(["900", "0"]),
    };
    assert!(
        p.doc
            .transact("Wrong", |t| t
                .set_solids(family, vec![part("Round", round)]))
            .is_err()
    );

    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.solids(family), p.doc.solids(family));
    let file = p.doc.family_to_file(family).unwrap();
    let mut other = project();
    let loaded = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.doc.family_to_file(loaded).unwrap(), file);
}

#[test]
fn doors_can_look_like_another_design() {
    let mut p = project();
    let [family, _, id] = door(&mut p, vec![], [false, false]);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc
        .transact("Pair", |t| t.set_design(family, Design::DoubleDoor))
        .unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    let wall = model.walls().values().next().unwrap();
    assert_eq!(wall.openings()[0].id, id);
    assert_eq!(wall.openings()[0].design, Some(Design::DoubleDoor));
    let wrong = p
        .doc
        .transact("Window", |t| t.set_design(family, Design::SashWindow));
    assert!(wrong.is_err());
}
