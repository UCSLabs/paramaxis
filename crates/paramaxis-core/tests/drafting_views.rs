//! Drafting views, which show nothing of the building.

use paramaxis_core::{Document, Draft, Line2, Placed, Point2, Side};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

#[test]
fn drafting_views_only_show_what_is_drawn() {
    let mut doc = Document::new();
    let [first, second] = doc
        .transact("Views", |t| {
            Ok([
                t.create_drafting_view(None, 10)?,
                t.create_drafting_view(Some("Eaves"), 5)?,
            ])
        })
        .unwrap();
    assert_eq!(doc.name(first), Ok("Drafting 1"));
    assert_eq!(doc.drafting_views(), [first, second]);
    assert_eq!(doc.scale_of(Placed::Section(second)), 5);

    // Sections are numbered without regard to them.
    let line = Line2::new(p(0.0, 0.0), p(5000.0, 0.0));
    let section = doc
        .transact("Section", |t| t.create_section(line, 5000.0))
        .unwrap();
    assert_eq!(doc.name(section), Ok("Section 1"));
    assert!(!doc.is_drafting_view(section));

    // They cut nothing, so plans do not mark them, and nothing is enlarged.
    assert!(doc.section_path(first).is_err() && doc.section_path(section).is_ok());
    let on = Side::Section(first);
    let corners = [p(0.0, 0.0), p(900.0, 900.0)];
    let callout = doc.transact("Callout", |t| t.create_side_callout(on, "Part", corners));
    assert!(callout.is_err());

    // What is drawn on one goes with it.
    let line = Draft::Line {
        points: vec![p(0.0, 0.0), p(300.0, 0.0)],
        dashed: false,
        bulges: vec![],
    };
    let drawn = doc
        .transact("Line", |t| t.create_draft_on(on, line))
        .unwrap();
    assert_eq!(doc.drawn_on(on, 10.0).len(), 1);
    assert!(doc.drawn_on(Side::Section(second), 5.0).is_empty());
    doc.transact("Delete", |t| t.delete(first)).unwrap();
    assert!(doc.draft(drawn).is_none());
    assert_eq!(doc.drafting_views(), [second]);

    let again = Document::from_file(&doc.to_file()).unwrap();
    assert!(again.is_drafting_view(second));
    assert!(
        doc.transact("None", |t| t.create_drafting_view(None, 0))
            .is_err()
    );
}
