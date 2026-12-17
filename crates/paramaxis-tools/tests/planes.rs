//! Drawing on the work plane.

use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, Line2, Point2, ViewKind, WorkPlane,
};
use paramaxis_tools::{Facing, ModelLineTool, Plane, Pointer, Shape, model_lines_on};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: p(x, y),
        reach: 10.0,
        orthogonal: false,
    }
}

fn setting() -> (Document, ElementId, ElementId) {
    let mut doc = Document::new();
    let made = doc.transact("Start", |t| {
        let level = t.create_level(None, 0.0)?;
        // Runs north-east, away from where it starts.
        let line = Line2::new(p(1000.0, 1000.0), p(4000.0, 5000.0));
        Ok((level, t.create_reference_plane(None, line)?))
    });
    let (level, plane) = made.unwrap();
    (doc, level, plane)
}

fn plan(doc: &Document, level: ElementId) -> Vec<Line2> {
    let lines = model_lines_on(doc, &BuildingModel::new(doc), level, 1200.0);
    lines.into_iter().map(|l| l.line).collect()
}

#[test]
fn plans_draw_on_their_level_or_another_that_is_flat() {
    let (mut doc, level, plane) = setting();
    let mut tool = ModelLineTool::default();
    for (x, y) in [(0.0, 9000.0), (2000.0, 9000.0), (2000.0, 8000.0)] {
        assert_eq!(tool.click(&mut doc, level, &[], at(x, y)), Ok(None));
    }
    assert_eq!(tool.preview(&doc).len(), 3);
    // Back where it began closes it.
    let made = tool.click(&mut doc, level, &[], at(0.0, 9004.0)).unwrap();
    let line = doc.model_line(made.unwrap()).unwrap().clone();
    assert_eq!(
        (line.plane, line.points.len()),
        (WorkPlane::Level(level), 4)
    );
    assert_eq!(plan(&doc, level).len(), 3);
    // Too high up for this plan, though drawn in it.
    tool.plane = Some(WorkPlane::Flat(2500.0));
    tool.pen.set_shape(Shape::Rectangle);
    tool.click(&mut doc, level, &[], at(0.0, 7000.0)).unwrap();
    let made = tool.click(&mut doc, level, &[], at(500.0, 6000.0)).unwrap();
    assert_eq!(doc.elevation(made.unwrap()), Ok(2500.0));
    assert_eq!(plan(&doc, level).len(), 3);
    tool.plane = Some(WorkPlane::Datum(plane));
    assert!(tool.click(&mut doc, level, &[], at(0.0, 0.0)).is_err());
    assert!(!tool.escape());
}

#[test]
fn upright_views_draw_where_they_see_the_plane() {
    let (mut doc, level, plane) = setting();
    let south = Plane::facing(Facing::South);
    let mut tool = ModelLineTool::default();
    assert!(
        tool.side_click(&mut doc, &south, p(0.0, 0.0), 10.0)
            .is_err()
    );
    tool.plane = Some(WorkPlane::Datum(plane));
    for (x, z) in [(1000.0, 200.0), (4000.0, 900.0)] {
        tool.side_click(&mut doc, &south, p(x, z), 10.0).unwrap();
    }
    let line = tool.finish(&mut doc).unwrap().unwrap();
    // 3 m across is 5 m along a plane that slants away.
    let points = &doc.model_line(line).unwrap().points;
    assert!((points[1].x - points[0].x - 5000.0).abs() < 1e-6);
    let seen = doc.model_line_points(line).unwrap();
    assert!((seen[1].0.y - 5000.0).abs() < 1e-6 && seen[1].1 == 900.0);
    assert_eq!(doc.category(line), Ok(Category::Lines));
    assert_eq!(plan(&doc, level).len(), 1);
    // One that looks along it cannot be drawn on.
    let along = Plane::section(Line2::new(p(0.0, 0.0), p(4000.0, -3000.0)));
    assert!(
        tool.side_click(&mut doc, &along, p(0.0, 0.0), 10.0)
            .is_err()
    );
    let view = doc.views()[0].1;
    assert!(matches!(view, ViewKind::FloorPlan { .. }));
}

#[test]
fn circles_are_closed() {
    let (mut doc, level, _) = setting();
    let mut tool = ModelLineTool::new(Some(WorkPlane::Level(level)));
    tool.pen.set_shape(Shape::Circle);
    tool.click(&mut doc, level, &[], at(0.0, 9000.0)).unwrap();
    assert_eq!(tool.click(&mut doc, level, &[], at(0.0, 9000.0)), Ok(None));
    let made = tool
        .click(&mut doc, level, &[], at(1000.0, 9000.0))
        .unwrap();
    let line = doc.model_line(made.unwrap()).unwrap();
    assert_eq!(line.points.first(), line.points.last());
    assert!((line.length() - 6283.185).abs() < 0.01);
}

#[test]
fn sight_lines_meet_work_planes() {
    use paramaxis_core::{Line2, Point2, Surface};
    use paramaxis_tools::meet;
    // Looking down from above, onto a level at 3 m.
    let at = meet(
        Surface::Flat(3000.0),
        [1000.0, 2000.0, 9000.0],
        [0.0, 0.0, -1.0],
    );
    assert_eq!(at, Some(Point2::new(1000.0, 2000.0)));
    // Looking north at an upright plane along y = 5 m: across it, then up.
    let wall = Surface::Upright(Line2::new(
        Point2::new(0.0, 5000.0),
        Point2::new(10_000.0, 5000.0),
    ));
    let at = meet(wall, [2000.0, 0.0, 1500.0], [0.0, 1.0, 0.0]).unwrap();
    assert!(
        (at.x - 2000.0).abs() < 1e-9 && (at.y - 1500.0).abs() < 1e-9,
        "{at:?}"
    );
    // Along it, or looking away, it is not met.
    assert_eq!(meet(wall, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), None);
    assert_eq!(meet(wall, [0.0, 0.0, 0.0], [0.0, -1.0, 0.0]), None);
}
