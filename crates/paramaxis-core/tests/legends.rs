//! Legends, which can be on several sheets and show types.

use paramaxis_core::{
    Category, Document, Draft, Placed, Point2, Sheet, Side, Symbol, SymbolView, Viewport,
};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn sheet(number: &str, views: &[(Placed, u32)]) -> Sheet {
    let viewports = views.iter().map(|(view, scale)| Viewport {
        view: *view,
        at: p(100.0, 100.0),
        scale: *scale,
        part: None,
    });
    Sheet {
        number: number.into(),
        name: "Keys".into(),
        viewports: viewports.collect(),
        ..Default::default()
    }
}

#[test]
fn legends_go_on_several_sheets_at_one_scale() {
    let mut doc = Document::new();
    let [legend, plain] = doc
        .transact("Views", |t| {
            Ok([
                t.create_legend(None, 50)?,
                t.create_drafting_view(None, 10)?,
            ])
        })
        .unwrap();
    assert_eq!(doc.name(legend), Ok("Legend 1"));
    assert_eq!(
        (doc.legends(), doc.drafting_views()),
        (vec![legend], vec![plain])
    );
    let on = Placed::Section(legend);
    let [a, b] = doc
        .transact("Sheets", |t| {
            Ok([
                t.create_sheet(sheet("A1", &[(on, 50)]))?,
                t.create_sheet(sheet("A2", &[(on, 50)]))?,
            ])
        })
        .unwrap();
    // Any other view can only be on one.
    let other = Placed::Section(plain);
    let twice = doc.transact("Sheets", |t| {
        t.create_sheet(sheet("A3", &[(other, 10)]))?;
        t.create_sheet(sheet("A4", &[(other, 10)]))
    });
    assert!(twice.is_err());

    let scales = |doc: &Document| [a, b].map(|id| doc.sheet(id).unwrap().viewports[0].scale);
    let side = Side::Section(legend);
    doc.transact("Scale", |t| t.set_side_scale(side, 20))
        .unwrap();
    assert_eq!((scales(&doc), doc.side_scale(side)), ([20, 20], 20));
    doc.transact("Scale", |t| t.set_sheet(b, sheet("A2", &[(on, 100)])))
        .unwrap();
    assert_eq!((scales(&doc), doc.side_scale(side)), ([100, 100], 100));
    doc.transact("Off", |t| t.set_sheet(b, sheet("A2", &[])))
        .unwrap();
    assert_eq!(doc.side_scale(side), 100);
}

#[test]
fn types_are_shown_without_being_built() {
    let mut doc = Document::new();
    let (legend, plain) = doc
        .transact("Views", |t| {
            Ok((
                t.create_legend(None, 20)?,
                t.create_drafting_view(None, 20)?,
            ))
        })
        .unwrap();
    let wall = doc.types_in(Category::Walls)[0];
    let width = doc.structure(wall).unwrap().width();
    let show = |kind, view| Symbol {
        kind,
        at: p(5000.0, 1000.0),
        view,
        length: 1200.0,
    };
    let side = Side::Section(legend);
    let mut size = |kind, view| {
        let id = doc
            .transact("Show", |t| t.create_symbol(legend, show(kind, view)))
            .unwrap();
        let all = doc.drawn_on(side, 20.0);
        let (_, _, drawn) = all.iter().find(|d| d.0 == id).unwrap();
        let loops = drawn.region.iter().flat_map(|r| r.loops.concat());
        let fills = drawn.fills.iter().flat_map(|f| f.0.clone());
        let points: Vec<_> = loops.chain(fills).collect();
        let reach = |of: fn(&Point2) -> f64| {
            let all = || points.iter().map(of);
            let low = all().fold(f64::MAX, f64::min);
            [low, all().fold(f64::MIN, f64::max) - low]
        };
        (reach(|p| p.x), reach(|p| p.y))
    };
    let near = |(a, b): ([f64; 2], [f64; 2]), c: [f64; 4]| {
        let all = [a[0], a[1], b[0], b[1]];
        assert!(
            all.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-6),
            "{all:?} {c:?}"
        );
    };
    let half = width / 2.0;
    near(
        size(wall, SymbolView::Plan),
        [4400.0, 1200.0, 1000.0 - half, width],
    );
    near(
        size(wall, SymbolView::Front),
        [5000.0 - half, width, 1000.0, 1200.0],
    );
    let floor = doc.types_in(Category::Floors)[0];
    let thick = doc.structure(floor).unwrap().width();
    let seen = |doc: &mut Document, kind| {
        let made = doc.transact("Show", |t| {
            t.create_symbol(legend, show(kind, SymbolView::Plan))
        });
        let id = made.unwrap();
        let all = doc.drawn_on(side, 20.0);
        let drawn = all.into_iter().find(|d| d.0 == id).unwrap().2;
        (id, drawn)
    };
    let (_, drawn) = seen(&mut doc, floor);
    let top = drawn.region.iter().flat_map(|r| r.loops.concat());
    let top = top.map(|p| p.y).fold(f64::MIN, f64::max);
    assert!((top - 1000.0 - thick).abs() < 1e-6);

    // All that is listed can be shown, every way.
    for kind in doc.legend_types() {
        for view in SymbolView::ALL {
            let id = doc
                .transact("Show", |t| t.create_symbol(legend, show(kind, view)))
                .unwrap();
            assert!(doc.drawn_on(side, 20.0).iter().any(|d| d.0 == id));
        }
    }
    // Nothing has been built, and they go nowhere else.
    assert!(doc.instances_of(wall).is_empty());
    let wrong = [
        (plain, show(wall, SymbolView::Plan)),
        (legend, show(legend, SymbolView::Plan)),
        (
            legend,
            Symbol {
                length: 0.0,
                ..show(wall, SymbolView::Plan)
            },
        ),
    ];
    for (view, symbol) in wrong {
        assert!(
            doc.transact("Show", |t| t.create_symbol(view, symbol))
                .is_err()
        );
    }

    // It goes when its type does.
    let copy = doc
        .transact("Copy", |t| t.duplicate_type(floor, "Another"))
        .unwrap();
    let (id, _) = seen(&mut doc, copy);
    let again = Document::from_file(&doc.to_file()).unwrap();
    assert!(matches!(again.draft(id), Some(Draft::Symbol(s)) if s.kind == copy));
    doc.transact("Delete", |t| t.delete(copy)).unwrap();
    assert!(doc.draft(id).is_none());
}
