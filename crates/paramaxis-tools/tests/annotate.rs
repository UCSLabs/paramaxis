//! Dimensions and text as a user draws them.

use paramaxis_core::*;
use paramaxis_tools::*;

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: Point2::new(x, y),
        reach: 100.0,
        orthogonal: false,
    }
}

#[test]
fn a_string_is_clicked_then_placed() {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let level = doc
        .transact("Walls", |t| {
            let level = t.create_level(None, 0.0)?;
            for x in [0.0, 3000.0, 7000.0] {
                let line = Line2::new(Point2::new(x, 0.0), Point2::new(x, 4000.0));
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
            }
            t.create_grid(
                None,
                Line2::new(Point2::new(0.0, 5000.0), Point2::new(9.0, 5000.0)),
            )?;
            Ok(level)
        })
        .unwrap();
    let view = doc.view_of(ViewKind::FloorPlan { level }).unwrap();
    let walls = walls_on(&doc, &doc.wall_shapes(), level, CUT_HEIGHT).unwrap();
    let mut tool = DimensionTool::new(Prefer::Centrelines);
    assert_eq!(
        tool.click(&mut doc, view, &walls, at(10.0, 1000.0)),
        Ok(None)
    );
    assert!(tool.preview().is_none());
    tool.click(&mut doc, view, &walls, at(7010.0, 1000.0))
        .unwrap();
    tool.click(&mut doc, view, &walls, at(3010.0, 1000.0))
        .unwrap();
    // Square to the rest, so it counts as empty space. It is hovered first.
    tool.pointer(&doc, &walls, at(5.0, 5010.0));
    assert_eq!(tool.under(), None);
    let lengths = tool.preview().unwrap().lengths.clone();
    assert_eq!(lengths, [3000.0, 4000.0]);
    let made = tool.click(&mut doc, view, &walls, at(5.0, 5010.0)).unwrap();
    assert_eq!(doc.category(made.unwrap()), Ok(Category::Dimensions));
    assert!(!tool.escape(), "ready for the next");

    // Clicking again takes a reference away.
    tool.prefer = Prefer::Faces;
    for _ in 0..2 {
        tool.click(&mut doc, view, &walls, at(110.0, 1000.0))
            .unwrap();
    }
    assert!(tool.picked(&doc).is_empty());
}

#[test]
fn text_is_typed_in_place() {
    let mut doc = Document::new();
    let level = doc
        .transact("Level", |t| t.create_level(None, 0.0))
        .unwrap();
    let view = doc.view_of(ViewKind::FloorPlan { level }).unwrap();
    let mut tool = NoteTool::default();
    assert!(!tool.type_char('a'), "nowhere to put it yet");
    tool.click(&mut doc, view, Point2::new(5.0, 6.0)).unwrap();
    assert_eq!(tool.enter(&mut doc, view), Ok(None), "nothing to say");
    for c in "Fire door".chars() {
        assert!(tool.type_char(c));
    }
    tool.backspace();
    let note = tool.enter(&mut doc, view).unwrap().unwrap();
    let text = doc.parameter(note, BuiltIn::Contents).unwrap().value;
    assert_eq!(text, Some(Value::Text("Fire doo".into())));
    assert!(!tool.escape());
}

#[test]
fn text_can_point_to_things_and_have_several_lines() {
    let mut doc = Document::new();
    let level = doc
        .transact("Level", |t| t.create_level(None, 0.0))
        .unwrap();
    let view = doc.view_of(ViewKind::FloorPlan { level }).unwrap();
    let p = Point2::new;
    let mut tool = NoteTool::default();
    tool.set_corners(2, false);
    assert_eq!(tool.writing(), None);
    tool.click(&mut doc, view, p(0.0, 0.0)).unwrap();
    assert!(!tool.type_char('a'));
    tool.pointer(None, p(400.0, 400.0));
    assert_eq!(tool.writing().unwrap().at, p(400.0, 400.0));
    tool.click(&mut doc, view, p(500.0, 500.0)).unwrap();
    tool.click(&mut doc, view, p(900.0, 500.0)).unwrap();
    assert!("One\ntwo\n".chars().all(|c| tool.type_char(c)));
    let id = tool.enter(&mut doc, view).unwrap().unwrap();
    let note = doc.note(id).unwrap();
    assert_eq!(note.text, "One\ntwo");
    assert_eq!(note.leader, [p(0.0, 0.0), p(500.0, 500.0)]);
    assert_eq!(note.at, p(900.0, 500.0));

    // One begun on a plan does not carry on in an elevation.
    tool.click(&mut doc, view, p(0.0, 0.0)).unwrap();
    let side = paramaxis_core::Side::Facing(paramaxis_core::Facing::South);
    for (x, y) in [(10.0, 10.0), (20.0, 20.0), (90.0, 20.0)] {
        tool.side_click(&mut doc, side, p(x, y)).unwrap();
    }
    tool.type_char('x');
    let id = tool.enter(&mut doc, view).unwrap().unwrap();
    let note = doc.note(id).unwrap();
    assert_eq!(note.leader, [p(10.0, 10.0), p(20.0, 20.0)]);
}
