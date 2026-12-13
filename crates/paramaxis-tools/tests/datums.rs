//! Drawing grids, sections and levels.

use paramaxis_core::*;
use paramaxis_tools::*;

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: Point2::new(x, y),
        reach: 100.0,
        orthogonal: false,
    }
}

fn document() -> (Document, ElementId) {
    let mut doc = Document::new();
    let level = doc
        .transact("Level", |t| t.create_level(None, 0.0))
        .unwrap();
    doc.clear_history();
    (doc, level)
}

#[test]
fn grids_are_drawn_and_snapped_to() {
    let (mut doc, level) = document();
    let mut tool = LineTool::new(LineKind::Grid);
    for (a, b) in [
        ((0.0, -1000.0), (0.0, 9000.0)),
        ((-1000.0, 3000.0), (9000.0, 3020.0)),
    ] {
        assert_eq!(tool.click(&mut doc, level, &[], at(a.0, a.1)), Ok(None));
        assert!(
            tool.click(&mut doc, level, &[], at(b.0, b.1))
                .unwrap()
                .is_some()
        );
    }
    let grids = doc.grids();
    assert_eq!(grids[1].1.end.y, 3000.0, "drawn level");
    assert_eq!(doc.name(grids[1].0), Ok("2"));

    // A wall can start where they cross.
    let mut walls = WallTool::new(WallSettings::new(doc.default_wall_type()));
    walls.pointer(&mut doc, level, &[], at(40.0, 3050.0));
    let snap = walls.snap().unwrap();
    assert_eq!(
        (snap.kind, snap.point),
        (SnapKind::Intersection, Point2::new(0.0, 3000.0))
    );

    let shown = lines_on(&doc, level, None);
    let found = pick_all(&[], &[], &shown, Point2::new(500.0, 3010.0), 50.0);
    assert_eq!(found, [grids[1].0]);
    let boxed = |crossing| {
        let (a, b) = (Point2::new(-500.0, -2000.0), Point2::new(500.0, 9500.0));
        elements_in(&[], &[], &shown, a, b, crossing)
    };
    assert_eq!((boxed(false).len(), boxed(true).len()), (1, 2));
}

#[test]
fn sections_take_a_typed_length_and_can_be_abandoned() {
    let (mut doc, level) = document();
    let mut tool = LineTool::new(LineKind::Section);
    tool.click(&mut doc, level, &[], at(0.0, 0.0)).unwrap();
    assert!(tool.escape());
    assert!(!tool.escape());
    tool.click(&mut doc, level, &[], at(0.0, 0.0)).unwrap();
    tool.pointer(&doc, level, &[], at(900.0, 10.0));
    assert!("7.5m".chars().all(|c| tool.type_char(c)));
    let id = tool.enter(&mut doc).unwrap().unwrap();
    let (line, depth) = doc.section_cut(id).unwrap();
    assert_eq!((line.length(), depth), (7500.0, 10_000.0));
    assert_eq!(doc.undo_names().next(), Some("Section"));
}

#[test]
fn levels_go_where_clicked_or_typed() {
    let (mut doc, _) = document();
    let mut tool = LevelTool::default();
    let first = tool.click(&mut doc, 3040.0, 120.0).unwrap();
    assert_eq!(
        (doc.elevation(first), doc.name(first)),
        (Ok(3000.0), Ok("L2"))
    );
    for (typed, expected) in [("6150", 6150.0), ("-2.5m", -2500.0), ("0", 0.0)] {
        assert!(typed.chars().all(|c| tool.type_char(c)), "{typed}");
        let id = tool.enter(&mut doc).unwrap().unwrap();
        assert_eq!(doc.elevation(id), Ok(expected));
    }
    assert!(tool.type_char('-'));
    assert!(tool.enter(&mut doc).is_err());
    assert_eq!(tool.enter(&mut doc), Ok(None));
}

#[test]
fn reference_planes_are_drawn_and_have_no_ends() {
    let mut doc = Document::new();
    let level = doc
        .transact("Level", |t| t.create_level(Some("L1"), 0.0))
        .unwrap();
    let at = |x, y| Pointer {
        at: Point2::new(x, y),
        reach: 100.0,
        orthogonal: false,
    };
    let mut tool = LineTool::new(LineKind::Plane);
    tool.click(&mut doc, level, &[], at(0.0, 0.0)).unwrap();
    let id = tool.click(&mut doc, level, &[], at(1000.0, 0.0)).unwrap();
    let id = id.unwrap();
    assert_eq!(doc.name(id), Ok("Plane 1"));
    // 20 m past the end of what is shown.
    let mut walls = WallTool::new(WallSettings::new(doc.default_wall_type()));
    walls.pointer(&mut doc, level, &[], at(21_000.0, 40.0));
    let snap = walls.snap().unwrap();
    assert!(snap.kind == SnapKind::Nearest && snap.point == Point2::new(21_000.0, 0.0));
    // But it is only picked where it is shown.
    let shown = lines_on(&doc, level, None);
    let pick = |x| pick_all(&[], &[], &shown, Point2::new(x, 10.0), 50.0);
    assert_eq!((pick(500.0), pick(21_000.0)), (vec![id], vec![]));
}

#[test]
fn grids_are_drawn_as_arcs() {
    let (mut doc, level) = document();
    let mut tool = LineTool::new(LineKind::Grid);
    let click = |doc: &mut Document, tool: &mut LineTool, x, y| {
        let made = tool.click(doc, level, &[], at(x, y)).unwrap();
        made.is_some()
    };
    tool.set_shape(Shape::CentreArc);
    assert!(!click(&mut doc, &mut tool, 0.0, 0.0));
    tool.type_char('6');
    tool.type_char('m');
    assert!(!click(&mut doc, &mut tool, 4000.0, 0.0));
    assert!(tool.typed().is_empty());
    assert!(click(&mut doc, &mut tool, 0.0, 9000.0));
    let (centre, radius) = doc.grids()[0].1.circle().unwrap();
    assert!(centre.x.hypot(centre.y) < 1e-6 && (radius - 6000.0).abs() < 1e-6);
    // It goes on with the same shape, and a click by the last picks beside it.
    assert_eq!(tool.shape(), Some(Shape::CentreArc));
    tool.set_picking(true);
    tool.offset = 1000.0;
    let by = 6050.0 * std::f64::consts::FRAC_1_SQRT_2;
    assert!(click(&mut doc, &mut tool, by, by));
    let (centre, radius) = doc.grids()[1].1.circle().unwrap();
    assert!(centre.x.hypot(centre.y) < 1e-6 && (radius - 7000.0).abs() < 1e-6);
    // Sections are only ever straight.
    let mut tool = LineTool::new(LineKind::Section);
    tool.set_shape(Shape::CentreArc);
    assert_eq!(tool.shape(), Some(Shape::Line));
}

#[test]
fn grids_that_turn_are_drawn_part_by_part() {
    let (mut doc, level) = document();
    let mut tool = LineTool::new(LineKind::Grid);
    let click = |doc: &mut Document, tool: &mut LineTool, x, y| {
        let made = tool.click(doc, level, &[], at(x, y)).unwrap();
        made.is_some()
    };
    tool.set_shape(Shape::CentreArc);
    tool.set_joined(true);
    assert_eq!(
        tool.shape(),
        Some(Shape::Line),
        "that has no start to go on from"
    );
    for (x, y) in [
        (0.0, 0.0),
        (0.0, 6000.0),
        (5000.0, 6000.0),
        (7000.0, 1000.0),
    ] {
        assert!(!click(&mut doc, &mut tool, x, y));
    }
    // The last is taken back, and an arc goes there instead.
    tool.backspace();
    assert_eq!(tool.joined().unwrap().len(), 2);
    tool.set_shape(Shape::EndsArc);
    assert!(!click(&mut doc, &mut tool, 9000.0, 10_000.0));
    assert!(!click(&mut doc, &mut tool, 8000.0, 7000.0));
    assert!(doc.grids().is_empty());
    let made = tool.enter(&mut doc).unwrap().unwrap();
    let parts = doc.grid_parts(made).unwrap();
    assert_eq!(parts.len(), 3);
    assert!(parts[2].is_arc() && parts[2].start == parts[1].end);
    assert!((parts[2].end.x - 9000.0).abs() < 100.0);

    // So does a second click on the last point, and Escape drops the rest.
    tool.set_shape(Shape::Line);
    for (x, y) in [(20e3, 0.0), (20e3, 6000.0), (25e3, 6000.0)] {
        assert!(!click(&mut doc, &mut tool, x, y));
    }
    assert!(click(&mut doc, &mut tool, 25e3, 6000.0));
    assert_eq!(doc.grids().len(), 5);
    click(&mut doc, &mut tool, 40e3, 0.0);
    click(&mut doc, &mut tool, 40e3, 5000.0);
    assert!(tool.escape());
    assert_eq!(tool.joined().map(<[Line2]>::len), Some(0));
    assert!(tool.enter(&mut doc).unwrap().is_none());
    assert_eq!(doc.grids().len(), 5);
}
