//! Drawing along lines that are there already.

use paramaxis_core::{
    Boundary, Category, Document, ElementId, Line2, Point2, ViewKind, WallExtent, WallPlacement,
};
use paramaxis_tools::{
    Clicked, DraftKind, DraftTool, ModelLineTool, PlanWall, Pointer, Sketch, SketchMode,
    SketchSettings, WallSettings, WallTool, walls_on,
};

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

struct Plan {
    doc: Document,
    level: ElementId,
    view: ElementId,
    wall: ElementId,
}

/// A wall 200 mm thick along x, a round floor, and a plane that slants.
fn plan() -> Plan {
    let mut doc = Document::new();
    let (wall_type, floor) = (doc.default_wall_type(), doc.types_in(Category::Floors)[0]);
    let made = doc.transact("Start", |t| {
        let level = t.create_level(None, 0.0)?;
        let line = Line2::new(p(0.0, 0.0), p(5000.0, 0.0));
        let up = WallExtent::Up(3000.0);
        let wall = t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
        let round = Boundary {
            loops: vec![vec![p(0.0, 3000.0), p(2000.0, 3000.0)]],
            bulges: vec![vec![-1.0, -1.0]],
            ..Boundary::default()
        };
        t.create_slab(floor, level, 0.0, round)?;
        t.create_reference_plane(None, Line2::new(p(6000.0, 0.0), p(9000.0, 3000.0)))?;
        Ok((level, wall))
    });
    let (level, wall) = made.unwrap();
    let view = doc.view_of(ViewKind::FloorPlan { level }).unwrap();
    Plan {
        doc,
        level,
        view,
        wall,
    }
}

impl Plan {
    fn walls(&self) -> Vec<PlanWall> {
        let shapes = self.doc.wall_shapes();
        walls_on(&self.doc, &shapes, self.level, paramaxis_tools::CUT_HEIGHT).unwrap()
    }
}

#[test]
fn detail_and_model_lines_follow_edges() {
    let mut plan = plan();
    let walls = plan.walls();
    let mut tool = DraftTool::new(DraftKind::Line);
    tool.pen.start_picking();
    let on = (plan.view, plan.level);
    let mut draw = |tool: &mut DraftTool, x, y| {
        let made = tool.click(&mut plan.doc, on, &walls, at(x, y)).unwrap();
        made.map(|id| plan.doc.detail_line(id).unwrap()[0])
    };
    let face = draw(&mut tool, 2500.0, 92.0).unwrap();
    assert_eq!(
        (face.start.y, face.end.y, face.length()),
        (100.0, 100.0, 5000.0)
    );
    // The edge of the floor is as round here.
    let edge = draw(&mut tool, 1000.0, 4005.0).unwrap();
    assert!(edge.is_arc() && (edge.circle().unwrap().1 - 1000.0).abs() < 1e-6);
    // Only as long as the plane is drawn, and to the side that was pointed to.
    tool.pen.offset = 300.0;
    let beside = draw(&mut tool, 7500.0, 1490.0).unwrap();
    assert!((beside.length() - 3000.0 * 2f64.sqrt()).abs() < 1e-6);
    assert!(beside.start.x > 6000.0 && beside.start.y < 0.0);
    assert_eq!(draw(&mut tool, 4000.0, 6000.0), None);

    let mut tool = ModelLineTool::default();
    tool.pen.start_picking();
    tool.pointer(&plan.doc, plan.level, &walls, at(2500.0, -95.0));
    assert_eq!(tool.preview(&plan.doc).len(), 2);
    let made = tool.click(&mut plan.doc, plan.level, &walls, at(2500.0, -95.0));
    let made = made.unwrap().unwrap();
    assert_eq!(plan.doc.model_line(made).unwrap().points[0].y, -100.0);
}

#[test]
fn walls_are_built_along_lines() {
    let mut plan = plan();
    let walls = plan.walls();
    let kind = plan.doc.type_of(plan.wall).unwrap();
    let mut tool = WallTool::new(WallSettings::new(kind));
    tool.settings.picking = true;
    tool.pointer(&mut plan.doc, plan.level, &walls, at(1000.0, 4005.0));
    assert_eq!(tool.preview().len(), 1);
    let made = tool.click(&mut plan.doc, plan.level, &walls, at(1000.0, 4005.0));
    let Ok(Clicked::Placed(ids)) = made else {
        panic!("{made:?}")
    };
    let line = plan.doc.wall_geometry(ids[0]).unwrap().location_line;
    assert!((line.length() - 3141.6).abs() < 0.1);
    let made = tool.click(&mut plan.doc, plan.level, &walls, at(4000.0, 6000.0));
    assert_eq!(made, Ok(Clicked::Ignored));
}

#[test]
fn corners_of_a_sketch_are_rounded() {
    let mut plan = plan();
    let walls = plan.walls();
    let floor = plan.doc.types_in(Category::Floors)[0];
    let settings = SketchSettings::new(Category::Floors, floor);
    let mut sketch = Sketch::new(Category::Floors, settings);
    let click = |sketch: &mut Sketch, x, y| sketch.click(&plan.doc, plan.level, &walls, at(x, y));
    sketch.set_mode(SketchMode::PickLines);
    click(&mut sketch, 2500.0, 98.0).unwrap();
    assert_eq!(sketch.lines().len(), 1);
    sketch.set_mode(SketchMode::Draw(paramaxis_tools::Shape::Line));
    for (x, y) in [
        (5000.0, 100.0),
        (5000.0, 1100.0),
        (0.0, 1100.0),
        (0.0, 100.0),
    ] {
        click(&mut sketch, x, y).unwrap();
    }
    sketch.set_mode(SketchMode::Fillet);
    click(&mut sketch, 2500.0, 1100.0).unwrap();
    click(&mut sketch, 5000.0, 600.0).unwrap();
    // There is no room for one so large.
    sketch.settings.radius = 5000.0;
    click(&mut sketch, 2500.0, 1100.0).unwrap();
    assert!(click(&mut sketch, 0.0, 600.0).is_err());
    assert_eq!(sketch.lines().len(), 5);
    let made = sketch.finish(&mut plan.doc).unwrap();
    let edges = plan.doc.slab_boundary(made).unwrap().edges();
    let arc = edges.iter().find(|e| e.is_arc()).unwrap();
    assert!((arc.circle().unwrap().1 - 500.0).abs() < 1e-6);
    assert!((arc.length() - 250.0 * std::f64::consts::PI).abs() < 1e-6);
}
