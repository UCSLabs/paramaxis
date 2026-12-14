//! Drafting views, legends and schedules copied whole.

use paramaxis_core::{
    Category, Document, Draft, ElementId, Note, Point2, Side, Symbol, SymbolView,
};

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
