//! Detail and model lines that are snapped to and sketched again.

use paramaxis_core::{
    Document, Draft, ElementId, Facing, Line2, Point2, Side, ViewKind, WorkPlane,
};
use paramaxis_tools::{DraftKind, DraftTool, Pointer, Shape, Sketch, SketchMode, SnapKind};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: p(x, y),
        reach: 20.0,
        orthogonal: false,
    }
}

fn setting() -> (Document, ElementId, ElementId) {
    let mut doc = Document::new();
    let level = doc
        .transact("Level", |t| t.create_level(None, 0.0))
        .unwrap();
    let view = doc.view_of(ViewKind::FloorPlan { level }).unwrap();
    (doc, level, view)
}

#[test]
fn detail_lines_snap_to_each_other() {
    let (mut doc, level, view) = setting();
    let arc = Draft::Line {
        points: vec![p(0.0, 0.0), p(2000.0, 0.0)],
        dashed: false,
        bulges: vec![-1.0],
    };
    doc.transact("Arc", |t| t.create_draft(view, arc)).unwrap();
    let mut tool = DraftTool::new(DraftKind::Line);
    for (x, y, kind) in [
        (5.0, -4.0, SnapKind::Endpoint),
        (1004.0, 1003.0, SnapKind::Midpoint),
        (1003.0, 5.0, SnapKind::Centre),
        (300.0, 705.0, SnapKind::Nearest),
    ] {
        tool.pointer(&doc, (view, level), &[], at(x, y));
        assert_eq!(tool.snap().map(|s| s.kind), Some(kind), "{x} {y}");
    }
    // An arc carries on from where that one ends.
    tool.pen.set_shape(Shape::TangentArc);
    for (x, y) in [(2003.0, 2.0), (4000.0, 0.0)] {
        tool.click(&mut doc, (view, level), &[], at(x, y)).unwrap();
    }
    let made = tool.finish(&mut doc, view).unwrap().unwrap();
    let line = doc.detail_line(made).unwrap()[0];
    assert!((line.bulge - 1.0).abs() < 1e-6, "{line:?}");
    // Another plan does not show them, so does not snap to them either.
    let other = doc.transact("Other", |t| t.create_level(None, 3000.0));
    let other = other.unwrap();
    let above = doc.view_of(ViewKind::FloorPlan { level: other }).unwrap();
    tool.escape();
    tool.pointer(&doc, (above, other), &[], at(5.0, -4.0));
    assert_eq!(tool.snap().map(|s| s.kind), Some(SnapKind::Free));
}

#[test]
fn upright_model_lines_are_sketched_in_a_view_that_faces_them() {
    let (mut doc, _, _) = setting();
    // Seen from the south it runs the other way.
    let plane = WorkPlane::Upright(Line2::new(p(5000.0, 900.0), p(0.0, 900.0)));
    let points = vec![p(1000.0, 500.0), p(2000.0, 500.0), p(3000.0, 500.0)];
    let line = doc
        .transact("Line", |t| {
            t.create_model_curve(plane, points.clone(), vec![0.0, 0.5], true)
        })
        .unwrap();
    let mut sketch = Sketch::edit(&doc, line).unwrap();
    assert_eq!(sketch.side(), Some(Side::Facing(Facing::South)));
    let shown = sketch.lines();
    assert_eq!(
        (shown[0].start, shown[0].end),
        (p(4000.0, 500.0), p(3000.0, 500.0))
    );
    assert!((shown[1].bulge + 0.5).abs() < 1e-9);
    // As it was, if nothing is done to it.
    sketch.finish(&mut doc).unwrap();
    let same = doc.model_line(line).unwrap();
    assert_eq!(
        (&same.points, same.dashed, same.plane),
        (&points, true, plane)
    );
    assert!((same.bulges[1] - 0.5).abs() < 1e-9);

    let mut sketch = Sketch::edit(&doc, line).unwrap();
    sketch.set_mode(SketchMode::Draw(Shape::Line));
    for (x, z) in [(4000.0, 500.0), (4000.0, 1500.0)] {
        sketch.side_click((&[], &[]), at(x, z)).unwrap();
    }
    sketch.finish(&mut doc).unwrap();
    let line_now = doc.model_line(line).unwrap();
    assert_eq!(line_now.points.len(), 4);
    assert_eq!(line_now.points[0], p(1000.0, 1500.0));
    // Three that meet cannot follow each other.
    let mut sketch = Sketch::edit(&doc, line).unwrap();
    sketch.set_mode(SketchMode::Draw(Shape::Line));
    for (x, z) in [(3000.0, 500.0), (3000.0, 1500.0)] {
        sketch.side_click((&[], &[]), at(x, z)).unwrap();
    }
    assert!(sketch.finish(&mut doc).is_err());
    assert_eq!((0..4).filter(|i| sketch.is_fault(*i)).count(), 3);

    // Nothing looks straight at one that slants, until there is a section.
    let slanted = Line2::new(p(0.0, 0.0), p(3000.0, 4000.0));
    let line = doc
        .transact("Line", |t| {
            t.create_model_line(WorkPlane::Upright(slanted), points.clone(), false)
        })
        .unwrap();
    assert!(Sketch::edit(&doc, line).is_err());
    doc.transact("Section", |t| t.create_section(slanted, 3000.0))
        .unwrap();
    assert!(matches!(
        Sketch::edit(&doc, line).unwrap().side(),
        Some(Side::Section(_))
    ));
}
