//! Symbols of one's own for drawings, and bars that show a scale.

mod common;

use common::{Project, project};
use paramaxis_core::starter::SYMBOLS;
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn sheet() -> Sheet {
    Sheet {
        number: "A101".into(),
        name: "Plans".into(),
        ..Default::default()
    }
}

fn load(p: &mut Project, name: &str) -> ElementId {
    let entry = SYMBOLS.iter().find(|e| e.name == name).unwrap();
    let family = p.doc.transact("Load", |t| t.load_family_file(entry.file));
    p.doc.types_of(family.unwrap())[0]
}

fn sign(kind: ElementId, at: Point2, degrees: f64) -> Draft {
    Draft::Sign {
        kind,
        at,
        turn: f64::to_radians(degrees),
        mirrored: false,
    }
}

fn drawn(p: &Project, view: ElementId, id: ElementId) -> (Category, Drawn) {
    let model = BuildingModel::new(&p.doc);
    let all = p.doc.annotations(view, &model).into_iter();
    let mut all = all.filter(|(i, _)| *i == id);
    match all.next() {
        Some((_, Annotation::Drawn(category, drawn))) => (category, drawn),
        other => panic!("{other:?}"),
    }
}

/// How far across its lines go.
fn across(drawn: &Drawn) -> f64 {
    let xs = drawn.lines.iter().flat_map(|(l, _)| l.iter().map(|p| p.x));
    let (a, b) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    b - a
}

fn parameter(p: &Project, kind: ElementId, name: &str) -> ElementId {
    let family = p.doc.family_of(kind).unwrap();
    let mut all = p.doc.family_parameters(family).into_iter();
    all.find(|id| p.doc.name(*id) == Ok(name)).unwrap()
}

#[test]
fn symbols_are_as_large_on_paper_at_any_scale() {
    let mut p = project();
    let view = p.doc.views()[0].0;
    let kind = load(&mut p, "Detail Number");
    let id = p.doc.transact("S", |t| {
        t.create_draft(view, sign(kind, at(1000.0, 0.0), 90.0))
    });
    let id = id.unwrap();
    for scale in [100, 20] {
        p.doc
            .transact("Scale", |t| t.set_view_scale(view, scale))
            .unwrap();
        let (category, drawn) = drawn(&p, view, id);
        assert_eq!(category, Category::Symbols);
        assert!((across(&drawn) - 12.0 * f64::from(scale)).abs() < 1e-6);
        let says: Vec<_> = drawn.words.iter().map(|w| w.says.as_str()).collect();
        assert_eq!(says, ["1", "A101"]);
        assert_eq!(drawn.words[0].height, 2.5);
        // Turned a quarter, what was over is to the left, and reads upwards.
        assert!(drawn.words[0].at.x < 1000.0);
        assert!((drawn.words[0].angle.to_degrees() - 90.0).abs() < 1e-6);
    }
    // Each has its own number.
    let number = parameter(&p, kind, "Number");
    p.doc
        .transact("Number", |t| {
            t.set_parameter(id, number, Value::Text("7".into()))
        })
        .unwrap();
    assert_eq!(drawn(&p, view, id).1.words[0].says, "7");
    assert!(p.doc.instances_of(kind).contains(&id));
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert!(again.same_contents(&p.doc));
}

#[test]
fn every_symbol_goes_on_plans_sections_and_sheets() {
    let mut p = project();
    let view = p.doc.views()[0].0;
    let all: Vec<_> = SYMBOLS.iter().map(|e| load(&mut p, e.name)).collect();
    let sides = p.doc.transact("All", |t| {
        let sheet = t.create_sheet(sheet())?;
        let sides = [Side::Facing(Facing::South), Side::Sheet(sheet)];
        for kind in &all {
            let put = sign(*kind, at(100.0, 100.0), 0.0);
            t.create_draft(view, put.clone())?;
            for side in sides {
                t.create_draft_on(side, put.clone())?;
            }
        }
        Ok(sides)
    });
    for side in sides.unwrap() {
        let drawn = p.doc.drawn_on(side, 1.0);
        assert_eq!(drawn.len(), SYMBOLS.len());
        for (_, category, d) in drawn {
            assert_eq!(category, Category::Symbols);
            assert!(!d.words.is_empty());
        }
    }
    // They are not for building with, and other things are not symbols.
    let level = p.l1;
    let refused = p.doc.transact("No", |t| {
        t.place_component(all[0], level, 0.0, at(0.0, 0.0))
    });
    assert!(refused.is_err());
    let post = p.doc.types_in(Category::StructuralColumns)[0];
    let refused = p.doc.transact("No", |t| {
        t.create_draft(view, sign(post, at(0.0, 0.0), 0.0))
    });
    assert!(refused.is_err());
}

#[test]
fn writing_in_families_is_checked() {
    let mut p = project();
    let kind = load(&mut p, "Letter in a Circle");
    let family = p.doc.family_of(kind).unwrap();
    let solids = p.doc.solids(family).unwrap().to_vec();
    let mut with = |says: &str, height: &str| {
        let mut solids = solids.clone();
        solids.last_mut().unwrap().shape = SolidShape::Words {
            at: ["0".into(), "0".into()],
            height: height.into(),
            says: says.into(),
        };
        p.doc.transact("Words", |t| t.set_solids(family, solids))
    };
    assert!(with("{Nothing}", "3").is_err());
    assert!(with(" ", "3").is_err());
    assert!(with("A", "0").is_err());
    assert_eq!(with("No. {Letter}", "3"), Ok(()));
    let words = p.doc.family_words(kind, None).unwrap();
    assert_eq!(words[0].says, "No. A");
    // What it mentions cannot go without it.
    let letter = parameter(&p, kind, "Letter");
    assert!(p.doc.transact("Delete", |t| t.delete(letter)).is_err());
    // Nor is there any in something for the model.
    let words = p.doc.solids(family).unwrap().last().unwrap().clone();
    let refused = p.doc.transact("Table", |t| {
        let table = t.load_family("Table", Category::Furniture)?;
        t.set_solids(table, vec![words])
    });
    assert!(refused.is_err());
    // It goes through a file and back.
    let file = p.doc.family_to_file(family).unwrap();
    let mut other = project();
    let family = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    let kind = other.doc.types_of(family)[0];
    assert_eq!(other.doc.family_words(kind, None).unwrap()[0].says, "No. A");
}

#[test]
fn bars_follow_the_scale_of_their_view() {
    let mut p = project();
    let view = p.doc.views()[0].0;
    let bar = Draft::ScaleBar { at: at(0.0, 0.0) };
    let id = p
        .doc
        .transact("Bar", |t| t.create_draft(view, bar.clone()))
        .unwrap();
    for (scale, last, long) in [
        (100, "10 m", 10_000.0),
        (50, "5 m", 5000.0),
        (5, "500 mm", 500.0),
    ] {
        p.doc
            .transact("Scale", |t| t.set_view_scale(view, scale))
            .unwrap();
        let (category, drawn) = drawn(&p, view, id);
        assert_eq!(category, Category::DetailLines);
        assert_eq!(drawn.numbers.last().unwrap().1, last);
        assert_eq!(across(&drawn), long);
    }
    // A sheet has views of many scales.
    let refused = p.doc.transact("Sheet", |t| {
        let sheet = t.create_sheet(sheet())?;
        t.create_draft_on(Side::Sheet(sheet), bar)
    });
    assert!(refused.is_err());
}

#[test]
fn detail_items_show_lines_and_writing_at_full_size() {
    let mut p = project();
    let view = p.doc.views()[0].0;
    let part = |shape| Solid {
        name: "Part".into(),
        shape,
        color: Color { r: 0, g: 0, b: 0 },
        visible: String::new(),
        material: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    };
    let point = |x: &str, y: &str| [x.to_string(), y.to_string()];
    let id = p.doc.transact("Item", |t| {
        let family = t.load_family("Batten", Category::DetailItems)?;
        let kind = t.create_type(family, "Usual")?;
        let parts = vec![
            part(SolidShape::Line {
                path: vec![point("-100", "0"), point("100", "0")],
            }),
            part(SolidShape::Words {
                at: point("0", "50"),
                height: "25".into(),
                says: "SW".into(),
            }),
        ];
        t.set_solids(family, parts)?;
        let draft = Draft::Item {
            kind,
            at: at(0.0, 0.0),
            turn: 0.0,
            mirrored: false,
        };
        t.create_draft(view, draft)
    });
    let id = id.unwrap();
    p.doc
        .transact("Scale", |t| t.set_view_scale(view, 10))
        .unwrap();
    let (_, drawn) = drawn(&p, view, id);
    assert_eq!(across(&drawn), 200.0);
    assert_eq!((drawn.words[0].height, drawn.words[0].at.y), (2.5, 50.0));
}
