//! Drafting views, legends and schedules copied whole.

mod common;
use common::{line, project};
use paramaxis_core::*;
use std::collections::BTreeSet;

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// A legend with a wall type of its own, and some words.
fn library() -> (Document, ElementId, ElementId) {
    let mut doc = Document::new();
    let (legend, kind) = doc
        .transact("Key", |t| {
            let legend = t.create_legend(Some("Key"), 20)?;
            let kind = t.duplicate_type(t.default_wall_type(), "Boundary wall")?;
            let symbol = Symbol {
                kind,
                at: p(0.0, 0.0),
                view: SymbolView::Front,
                length: 900.0,
            };
            t.create_symbol(legend, symbol)?;
            let words = Draft::Text(Note::new(p(500.0, 0.0), "Boundary"));
            t.create_draft_on(Side::Section(legend), words)?;
            Ok((legend, kind))
        })
        .unwrap();
    (doc, legend, kind)
}

fn symbol_on(doc: &Document, view: ElementId) -> Symbol {
    let drawn = doc.drawn_on(Side::Section(view), 20.0);
    let found = drawn.iter().find_map(|d| match doc.draft(d.0)? {
        Draft::Symbol(symbol) => Some(*symbol),
        _ => None,
    });
    found.unwrap()
}

#[test]
fn a_copy_has_all_that_is_drawn_on_it() {
    let (mut doc, legend, kind) = library();
    let copy = doc.transact("Copy", |t| t.duplicate_whole(legend)).unwrap();
    assert_eq!(doc.name(copy), Ok("Key 2"));
    assert_eq!(doc.legends(), [legend, copy]);
    assert_eq!(doc.side_scale(Side::Section(copy)), 20);
    assert_eq!(symbol_on(&doc, copy), symbol_on(&doc, legend));
    assert_eq!(symbol_on(&doc, copy).kind, kind);
    let count = |view| doc.drawn_on(Side::Section(view), 20.0).len();
    assert_eq!((count(legend), count(copy)), (2, 2));
    // They are separate from then on.
    doc.transact("Delete", |t| t.delete(legend)).unwrap();
    assert_eq!(doc.drawn_on(Side::Section(copy), 20.0).len(), 2);
}

#[test]
fn views_bring_what_they_need_from_another_project() {
    let (other, legend, _) = library();
    let mut doc = Document::new();
    let before = doc.types_in(Category::Walls).len();
    let bring = |doc: &mut Document| {
        doc.transact("Bring", |t| t.bring_views(&other, &[legend]))
            .unwrap()[0]
    };
    let first = bring(&mut doc);
    let kind = symbol_on(&doc, first).kind;
    assert_eq!(doc.name(kind), Ok("Boundary wall"));
    assert_eq!(doc.side_scale(Side::Section(first)), 20);
    assert!(doc.is_legend(first));
    // The second finds the type that came with the first.
    let second = bring(&mut doc);
    assert_eq!(symbol_on(&doc, second).kind, kind);
    assert_eq!(doc.name(second), Ok("Key 2"));
    assert_eq!(doc.types_in(Category::Walls).len(), before + 1);
    assert_eq!(doc.drawn_on(Side::Section(second), 20.0).len(), 2);

    doc.undo(2);
    assert!(doc.legends().is_empty());
    assert_eq!(doc.types_in(Category::Walls).len(), before);
}

#[test]
fn schedules_are_copied_too() {
    let mut other = paramaxis_core::starter::empty().unwrap();
    let schedule = other.schedules()[0];
    let name = other.name(schedule).unwrap().to_string();
    let copy = other
        .transact("Copy", |t| t.duplicate_whole(schedule))
        .unwrap();
    assert_eq!(other.name(copy), Ok(format!("{name} 2").as_str()));
    let fields = |doc: &Document, id| doc.schedule(id).unwrap().fields.len();
    assert_eq!(fields(&other, copy), fields(&other, schedule));

    let mut doc = Document::new();
    let made = doc
        .transact("Bring", |t| t.bring_views(&other, &[copy]))
        .unwrap();
    assert_eq!(fields(&doc, made[0]), fields(&other, copy));
    // Other views show the building, so they stay.
    let level = other.levels()[0];
    assert!(
        doc.transact("Bring", |t| t.bring_views(&other, &[level]))
            .is_err()
    );
}

#[test]
fn elevations_and_sections_are_copied() {
    let mut p = project();
    let (cut, wall) = (
        line(0.0, -2000.0, 6000.0, -2000.0),
        p.doc.default_wall_type(),
    );
    let line_on = |t: &mut Transaction<'_>, side| {
        let points = vec![Point2::new(0.0, 0.0), Point2::new(1000.0, 0.0)];
        let line = Draft::Line {
            points,
            dashed: false,
            bulges: vec![],
        };
        t.create_draft_on(side, line).map(drop)
    };
    let south = Side::Facing(Facing::South);
    let section = p
        .doc
        .transact("Section", |t| {
            let level = t.levels()[0];
            let at = line(0.0, 0.0, 6000.0, 0.0);
            t.create_wall(&WallPlacement::new(wall, level, at, WallExtent::Up(3000.0)))?;
            let section = t.create_section(cut, 5000.0)?;
            for side in [south, Side::Section(section)] {
                line_on(t, side)?;
                t.set_side_scale(side, 20)?;
                t.set_hidden_on(Some(side), BTreeSet::from([Category::Roofs]))?;
            }
            Ok(section)
        })
        .unwrap();
    let drawn = |doc: &Document, side| doc.drawn_on(side, 20.0).len();
    let copy = |doc: &mut Document, side, writing| {
        let made = doc.transact("Copy", |t| t.duplicate_side(side, writing));
        made.unwrap()
    };
    let doc = &mut p.doc;
    for (side, name) in [(south, "South"), (Side::Section(section), "Section 1")] {
        let plain = copy(doc, side, false);
        let whole = copy(doc, side, true);
        assert_eq!(doc.name(plain), Ok(format!("{name} (copy)").as_str()));
        assert_eq!(doc.name(whole), Ok(format!("{name} (copy 2)").as_str()));
        let [plain, whole] = [plain, whole].map(Side::Section);
        assert_eq!([drawn(doc, plain), drawn(doc, whole)], [0, 1]);
        for view in [plain, whole] {
            assert_eq!(doc.side_scale(view), 20);
            assert!(doc.hidden_on(Some(view)).contains(&Category::Roofs));
        }
        assert_eq!(doc.whole_side(plain) == south, side == south);
        assert!(doc.side_callouts(side).is_empty(), "it is no callout");
        doc.transact("Scale", |t| t.set_side_scale(plain, 50))
            .unwrap();
        assert_eq!(doc.side_scale(side), 20);
    }
    // Numbers go on from the sections, not from copies of them.
    let next = doc.transact("Section", |t| t.create_section(cut, 5000.0));
    assert_eq!(doc.name(next.unwrap()), Ok("Section 2"));

    // A callout of a copy is of the elevation, and is copied as another.
    let part = [Point2::new(0.0, 0.0), Point2::new(900.0, 900.0)];
    let callout = doc
        .transact("Callout", |t| t.create_side_callout(south, "Sill", part))
        .unwrap();
    let again = copy(doc, Side::Section(callout), true);
    assert!(doc.is_side_callout(again));
    assert_eq!(doc.side_callouts(south).len(), 2);
}
