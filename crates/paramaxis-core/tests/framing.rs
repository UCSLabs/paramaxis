//! Beams that stop clear of what holds them.

mod common;

use common::{Project, line, project};
use paramaxis_core::*;

fn kind(p: &Project, category: Category, name: &str) -> ElementId {
    let types = p.doc.types_in(category).into_iter();
    let mut named = types.filter(|t| p.doc.name(*t).unwrap().starts_with(name));
    named.next().unwrap_or_else(|| panic!("no {name}"))
}

fn column(p: &mut Project, name: &str, x: f64, y: f64, turn: f64) -> ElementId {
    let kind = kind(p, Category::StructuralColumns, name);
    let (l1, level) = (p.l1, p.l2);
    let top = TopConstraint::Level { level, offset: 0.0 };
    let made = p.doc.transact("Column", |t| {
        t.create_post(kind, l1, top, Point2::new(x, y), turn)
    });
    made.unwrap()
}

fn beam(p: &mut Project, name: &str, along: Line2) -> ElementId {
    let (kind, l2) = (kind(p, Category::StructuralFraming, name), p.l2);
    p.doc
        .transact("Beam", |t| t.create_beam(kind, l2, along, [0.0; 2]))
        .unwrap()
}

/// Where its parts are, in plan.
fn extent(model: &BuildingModel, id: ElementId) -> [f64; 4] {
    let shape = &model.components()[&id];
    let mut all = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    for p in shape.prisms.iter().flat_map(|p| &p.outline) {
        all = [
            all[0].min(p.x),
            all[1].max(p.x),
            all[2].min(p.y),
            all[3].max(p.y),
        ];
    }
    all
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.05, "{a} is not {b}");
}

fn size(p: &Project, id: ElementId) -> (f64, f64) {
    let kind = p.doc.type_of(id).unwrap();
    match p.doc.structural_type(kind) {
        Some(StructuralType::Member { profile, .. }) => profile.size(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn beams_stop_at_columns_and_follow_them() {
    let mut p = project();
    let post = column(&mut p, "Concrete 450", 0.0, 0.0, 0.0);
    let one = beam(&mut p, "UB 305", line(0.0, 0.0, 6000.0, 0.0));
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let half = extent(&model, post)[1];
    let start = extent(&model, one)[0];
    assert!(
        start > half - 20.0 + 10.0 && start <= half + 10.05,
        "{start} {half}"
    );
    near(extent(&model, one)[1], 6000.0);
    let length = |p: &Project| match p.doc.parameter(one, BuiltIn::Length).unwrap().value {
        Some(Value::Length(v)) => v,
        other => panic!("{other:?}"),
    };
    near(length(&p), 6000.0 - start);

    // The gap is for choosing, and an extension is used as it is.
    p.set(one, BuiltIn::StartCutback, Value::Length(60.0))
        .unwrap();
    near(length(&p), 6000.0 - start - 50.0);
    assert!(
        p.set(one, BuiltIn::StartCutback, Value::Length(5000.0))
            .is_err()
    );
    p.set(one, BuiltIn::StartExtension, Value::Length(25.0))
        .unwrap();
    near(length(&p), 6025.0);
    p.set(one, BuiltIn::StartExtension, Value::Length(0.0))
        .unwrap();

    // What was worked out bit by bit is the same as all at once.
    let mut same = |p: &mut Project| {
        let changes = p.doc.take_changes();
        model.update(&p.doc, Some(&changes));
        let whole = BuildingModel::new(&p.doc);
        assert_eq!(model.components(), whole.components());
        extent(&whole, one)
    };
    near(same(&mut p)[0], start + 50.0);
    p.doc.transact("Delete", |t| t.delete(post)).unwrap();
    near(same(&mut p)[0], 0.0);
    p.doc.undo(1);
    near(same(&mut p)[0], start + 50.0);
    column(&mut p, "Concrete 450", 6000.0, 0.0, 0.0);
    near(same(&mut p)[1], 6000.0 - start);
    // A column that stops beneath it holds it up without being in its way.
    p.set(post, BuiltIn::TopOffset, Value::Length(-400.0))
        .unwrap();
    near(same(&mut p)[0], 0.0);
}

#[test]
fn a_beam_goes_in_to_the_web_if_it_fits() {
    let mut p = project();
    let post = column(&mut p, "UC", 0.0, 0.0, 0.0);
    let across = beam(&mut p, "UB 305", line(0.0, 0.0, 5000.0, 0.0));
    let along = beam(&mut p, "UB 305", line(0.0, 0.0, 0.0, 5000.0));
    let (_, deep) = size(&p, post);
    let model = BuildingModel::new(&p.doc);
    // One side of it is the flat of a flange, and the other is open.
    let gaps = [extent(&model, along)[2], extent(&model, across)[0]];
    assert!(size(&p, across).0 < deep - 25.0);
    assert!(gaps[1] > 10.0 && gaps[1] < 20.0, "{gaps:?}");
    near(gaps[0], deep / 2.0 + 10.0);
}

#[test]
fn beams_stop_at_beams() {
    let mut p = project();
    let main = beam(&mut p, "UB 305", line(0.0, 0.0, 6000.0, 0.0));
    let side = beam(&mut p, "UB 305", line(3000.0, 0.0, 3000.0, 4000.0));
    let corner = beam(&mut p, "UB 305", line(6000.0, 4000.0, 6000.0, 0.0));
    let over = beam(&mut p, "UB 305", line(1000.0, -2000.0, 1000.0, 2000.0));
    let half = size(&p, main).0 / 2.0;
    let model = BuildingModel::new(&p.doc);
    near(extent(&model, side)[2], half + 10.0);
    // The first one drawn goes on to the corner.
    near(extent(&model, corner)[2], half + 10.0);
    near(extent(&model, main)[1], 6000.0);
    near(extent(&model, over)[2], -2000.0);
    near(extent(&model, over)[3], 2000.0);
    // Well under it, they do not meet.
    p.set(side, BuiltIn::StartOffset, Value::Length(-900.0))
        .unwrap();
    p.set(side, BuiltIn::EndOffset, Value::Length(-900.0))
        .unwrap();
    near(extent(&BuildingModel::new(&p.doc), side)[2], 0.0);
    // An end plate takes up the gap.
    let plate = kind(&p, Category::Connections, "End");
    p.doc
        .transact("Plate", |t| t.create_connection(plate, corner, 1))
        .unwrap();
    near(extent(&BuildingModel::new(&p.doc), corner)[2], half);
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    near(extent(&BuildingModel::new(&again), corner)[2], half);
}

#[test]
fn what_is_demolished_holds_nothing_new() {
    let mut p = project();
    let post = column(&mut p, "Concrete 450", 0.0, 0.0, 0.0);
    let one = beam(&mut p, "UB 305", line(0.0, 0.0, 6000.0, 0.0));
    let last = *p.doc.phases().last().unwrap();
    let held = BuildingModel::new(&p.doc);
    assert!(extent(&held, one)[0] > 100.0);
    p.set(post, BuiltIn::PhaseDemolished, Value::Element(Some(last)))
        .unwrap();
    let length = p.doc.parameter(one, BuiltIn::Length).unwrap().value;
    assert_eq!(length, Some(Value::Length(6000.0)));
}
