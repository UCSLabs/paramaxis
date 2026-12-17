//! Solid lettering.

use paramaxis_core::*;

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

struct Set {
    doc: Document,
    level: ElementId,
    kind: ElementId,
}

fn setting() -> Set {
    let mut doc = Document::new();
    let level = doc.transact("L", |t| t.create_level(None, 3000.0)).unwrap();
    let kind = doc.types_in(Category::ModelText)[0];
    Set { doc, level, kind }
}

fn add(s: &mut Set, text: ModelText) -> ElementId {
    let kind = s.kind;
    s.doc
        .transact("Text", |t| t.create_model_text(kind, text))
        .unwrap()
}

fn shape(doc: &Document, id: ElementId) -> ComponentShape {
    BuildingModel::new(doc).components()[&id].clone()
}

/// The least and most of where it is east, north and up.
fn extent(shape: &ComponentShape) -> [(f64, f64); 3] {
    let spots = shape.strokes.iter().flatten();
    let parts = |of: fn(&(Point2, f64)) -> f64| {
        let all = spots.clone().map(of);
        (
            all.clone().fold(f64::INFINITY, f64::min),
            all.fold(f64::NEG_INFINITY, f64::max),
        )
    };
    [parts(|s| s.0.x), parts(|s| s.0.y), parts(|s| s.1)]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn text_lies_on_a_level_or_stands_out_from_a_wall() {
    let mut s = setting();
    let mut text = ModelText::new(WorkPlane::Level(s.level), p(1000.0, 2000.0), "HE");
    text.align = TextAlign::Left;
    let flat = add(&mut s, text.clone());
    let built = shape(&s.doc, flat);
    let [x, y, z] = extent(&built);
    assert!(x.0 > 1000.0 && x.0 < 1030.0 && x.1 > 1150.0, "{x:?}");
    // Capitals are as tall as its type says.
    assert!(near(y.0, 2000.0) && near(y.1, 2150.0), "{y:?}");
    assert_eq!(z, (3000.0, 3020.0));
    let heights = built.prisms.iter().all(|p| p.extent() == (3000.0, 3020.0));
    assert!(heights && built.prisms.iter().all(|p| p.is_bare));

    // Along a wall that runs east, seen from the south.
    let wall = Line2::new(p(0.0, 0.0), p(5000.0, 0.0));
    text.plane = WorkPlane::Upright(wall);
    let front = add(&mut s, text.clone());
    let [x, y, z] = extent(&shape(&s.doc, front));
    assert!(x.0 > 1000.0 && x.1 < 1300.0, "{x:?}");
    assert!(near(y.0, -20.0) && near(y.1, 0.0), "{y:?}");
    assert!(near(z.0, 2000.0) && near(z.1, 2150.0), "{z:?}");
    // Then from the north, where it is read the other way.
    text.backwards = true;
    let back = add(&mut s, text);
    let built = shape(&s.doc, back);
    let [x, y, _] = extent(&built);
    assert!(x.1 < 1000.0 && near(y.1, 20.0), "{x:?} {y:?}");
    let (low, high) = built.extent();
    assert!(near(low, 2000.0) && near(high, 2150.0));
    assert!(!runs_backwards(wall, p(0.0, -9.0)) && runs_backwards(wall, p(0.0, 9.0)));
}

#[test]
fn values_change_how_it_looks() {
    let mut s = setting();
    let text = ModelText::new(WorkPlane::Level(s.level), p(0.0, 0.0), "Model Text");
    let id = add(&mut s, text);
    let kind = s.kind;
    let wide = |doc: &Document| {
        let [(a, b), ..] = extent(&shape(doc, id));
        b - a
    };
    let mut model = BuildingModel::new(&s.doc);
    s.doc.take_changes();
    let before = wide(&s.doc);
    let set =
        |doc: &mut Document, id, b: BuiltIn, v| doc.transact("Set", |t| t.set_parameter(id, b, v));
    set(&mut s.doc, kind, BuiltIn::TextHeight, Value::Length(300.0)).unwrap();
    assert!(near(wide(&s.doc), before * 2.0));
    set(&mut s.doc, kind, BuiltIn::TextBold, Value::YesNo(true)).unwrap();
    assert!(wide(&s.doc) > before * 2.0);
    set(
        &mut s.doc,
        id,
        BuiltIn::TextFinish,
        Value::Choice("Brass".into()),
    )
    .unwrap();
    set(&mut s.doc, id, BuiltIn::TextDepth, Value::Length(50.0)).unwrap();
    let built = shape(&s.doc, id);
    assert_eq!(built.prisms[0].color, TextFinish::Brass.color());
    assert_eq!(built.extent(), (3000.0, 3050.0));
    // A second line goes below the first.
    let [_, (low, _), _] = extent(&built);
    set(
        &mut s.doc,
        id,
        BuiltIn::Contents,
        Value::Text("Model\nText".into()),
    )
    .unwrap();
    assert!(extent(&shape(&s.doc, id))[1].0 < low - 300.0);
    // What changed alone gives the same as starting again.
    let changes = s.doc.take_changes();
    model.update(&s.doc, Some(&changes));
    assert_eq!(model.components(), BuildingModel::new(&s.doc).components());

    for (id, b, v) in [
        (kind, BuiltIn::TextHeight, Value::Length(0.0)),
        (id, BuiltIn::TextDepth, Value::Length(0.0)),
        (id, BuiltIn::Contents, Value::Text(" ".into())),
        (id, BuiltIn::TextAlign, Value::Choice("Up".into())),
    ] {
        assert!(set(&mut s.doc, id, b, v).is_err(), "{b:?}");
    }
}

#[test]
fn text_stays_readable_when_it_is_moved() {
    let mut s = setting();
    let mut text = ModelText::new(WorkPlane::Level(s.level), p(1000.0, 0.0), "HE");
    text.align = TextAlign::Left;
    let flat = add(&mut s, text.clone());
    text.plane = WorkPlane::Upright(Line2::new(p(0.0, 500.0), p(5000.0, 500.0)));
    let upright = add(&mut s, text);
    let before = [flat, upright].map(|id| extent(&shape(&s.doc, id)));
    // In a mirror that runs north, the far end becomes the near one.
    let axis = Line2::new(p(0.0, 0.0), p(0.0, 1000.0));
    let all = [flat, upright].into();
    s.doc
        .transact("Mirror", |t| t.transform(&all, &Transform::mirror(axis)?))
        .unwrap();
    for (id, was) in [flat, upright].into_iter().zip(before) {
        let now = extent(&shape(&s.doc, id));
        // Near enough, as the letters are still the right way round.
        assert!((now[0].0 + was[0].1).abs() < 40.0, "{now:?} {was:?}");
        assert!(
            near(now[1].0, was[1].0) && near(now[1].1, was[1].1),
            "{now:?} {was:?}"
        );
        assert!(near(now[2].1, was[2].1));
        assert_eq!(s.doc.model_text(id).unwrap().align, TextAlign::Right);
    }
    assert!(s.doc.model_text(flat).unwrap().rotation.abs() < 1e-9);
}

#[test]
fn text_goes_with_its_plane() {
    let mut s = setting();
    let (a, b) = (p(2000.0, 0.0), p(2000.0, 5000.0));
    let (plane, other) = s
        .doc
        .transact("Planes", |t| {
            let plane = t.create_reference_plane(Some("Side"), Line2::new(a, b))?;
            Ok((
                plane,
                t.create_reference_plane(
                    Some("Far"),
                    Line2::new(p(3000.0, 5000.0), p(3000.0, 0.0)),
                )?,
            ))
        })
        .unwrap();
    let id = add(
        &mut s,
        ModelText::new(WorkPlane::Datum(plane), p(1000.0, 1500.0), "HE"),
    );
    let seen = extent(&shape(&s.doc, id));
    // The other runs the other way, but the text still faces east.
    s.doc
        .transact("Put", |t| t.set_work_plane(id, WorkPlane::Datum(other)))
        .unwrap();
    let now = extent(&shape(&s.doc, id));
    assert!(near(now[0].1, seen[0].1 + 1000.0), "{now:?} {seen:?}");
    assert!(near(now[1].0, seen[1].0) && near(now[2].0, seen[2].0));
    let up = s
        .doc
        .transact("No", |t| t.set_work_plane(id, WorkPlane::Flat(0.0)));
    assert!(up.is_err());
    assert_eq!(
        s.doc.parameter(id, BuiltIn::WorkPlane).unwrap().value,
        Some(Value::Text("Reference plane: Far".into()))
    );
    s.doc.transact("Gone", |t| t.delete(other)).unwrap();
    assert_eq!(s.doc.model_texts().count(), 0);
}

#[test]
fn text_can_be_of_a_material() {
    let mut s = setting();
    let text = ModelText::new(WorkPlane::Level(s.level), p(0.0, 0.0), "A");
    let id = add(&mut s, text);
    let usual = shape(&s.doc, id).prisms[0].color;
    let brick = s
        .doc
        .transact("Brick", |t| t.add_material("Red brick"))
        .unwrap();
    let coat = s.doc.material(brick).unwrap().coat;
    s.doc
        .transact("Of", |t| {
            t.set_parameter(id, BuiltIn::TextMaterial, Value::Material(Some(brick)))
        })
        .unwrap();
    let made = shape(&s.doc, id).prisms[0].clone();
    assert_eq!((made.color, made.texture), (coat.color, coat.texture));
    assert_ne!(made.color, usual);
    // Without the material, it has its finish again.
    s.doc.transact("Gone", |t| t.delete(brick)).unwrap();
    assert_eq!(s.doc.model_text(id).unwrap().material, None);
    assert_eq!(shape(&s.doc, id).prisms[0].color, usual);
}
