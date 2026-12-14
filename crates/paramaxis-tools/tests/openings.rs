//! Placing doors and windows, and how plans show them.

use paramaxis_core::*;
use paramaxis_tools::*;

struct Plan {
    doc: Document,
    level: ElementId,
    wall: ElementId,
    tool: OpeningTool,
}

/// A wall 5 m long on the x axis, and a 1 m door or 1.2 m window to put in it.
fn plan(category: Category) -> Plan {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let (level, wall, kind) = doc
        .transact("Wall", |t| {
            let level = t.create_level(None, 0.0)?;
            let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(5000.0, 0.0));
            let up = WallExtent::Up(3000.0);
            let wall = t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
            let family = t.load_family("Family", category)?;
            let kind = t.create_type(family, "Type")?;
            if category == Category::Doors {
                t.set_parameter(kind, BuiltIn::Width, Value::Length(1000.0))?;
            }
            Ok((level, wall, kind))
        })
        .unwrap();
    let sill = if category == Category::Doors {
        0.0
    } else {
        900.0
    };
    let settings = OpeningSettings {
        type_id: kind,
        sill,
    };
    Plan {
        doc,
        level,
        wall,
        tool: OpeningTool::new(category, settings),
    }
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: Point2::new(x, y),
        reach: 100.0,
        orthogonal: false,
    }
}

impl Plan {
    fn shown(&self) -> Vec<PlanWall> {
        walls_on(&self.doc, &self.doc.wall_shapes(), self.level, CUT_HEIGHT).unwrap()
    }

    fn click(&mut self, x: f64, y: f64) -> Option<ElementId> {
        let walls = self.shown();
        self.tool
            .click(&mut self.doc, self.level, &walls, at(x, y))
            .unwrap()
    }

    fn spans(&self) -> Vec<(f64, f64)> {
        let shape = self.doc.wall_shape(self.wall).unwrap();
        shape.openings().iter().map(|o| (o.from, o.to)).collect()
    }
}

#[test]
fn doors_land_on_round_distances_within_the_wall() {
    let mut p = plan(Category::Doors);
    p.click(1234.0, 20.0).unwrap();
    p.click(2530.0, 20.0).unwrap(); // near the middle
    p.click(4990.0, 20.0).unwrap(); // would run off the end
    assert_eq!(
        p.spans(),
        [(700.0, 1700.0), (2000.0, 3000.0), (4000.0, 5000.0)]
    );
    assert_eq!(p.click(1000.0, 4000.0), None);
    assert_eq!(p.doc.undo_names().next(), Some("Door"));
}

#[test]
fn the_preview_shows_the_result_and_its_clearances() {
    let mut p = plan(Category::Doors);
    let before = p.doc.clone();
    let walls = p.shown();
    p.tool
        .pointer(&mut p.doc, p.level, &walls, at(1234.0, 20.0));
    assert!(p.doc.same_contents(&before));
    let gaps = p.tool.clearances().unwrap().map(|(_, gap)| gap);
    assert_eq!(gaps, [700.0, 3300.0]);
    let preview = p.tool.preview().unwrap().clone();
    p.click(1234.0, 20.0);
    let placed = p.doc.wall_shape(p.wall).unwrap();
    assert_eq!(preview.volume(), placed.volume());
}

#[test]
fn doors_open_towards_the_pointer() {
    // The exterior is above the wall.
    for (y, up) in [(60.0, true), (-60.0, false)] {
        let mut p = plan(Category::Doors);
        p.click(1500.0, y);
        let walls = p.shown();
        let door = &walls[0].openings[0];
        assert_eq!(door.opens_out, up);
        let [hinge, tip, shut] = door.swings()[0];
        let face = if up { 100.0 } else { -100.0 };
        assert_eq!(
            (hinge, shut),
            (Point2::new(1000.0, face), Point2::new(2000.0, face))
        );
        assert_eq!(tip, Point2::new(1000.0, face * 11.0));
        p.tool.flip();
        p.click(3500.0, y);
        assert_eq!(
            p.shown()[0].openings[1].swings()[0][0],
            Point2::new(4000.0, face)
        );
    }
}

#[test]
fn plans_divide_walls_and_pick_openings_first() {
    let mut p = plan(Category::Windows);
    let window = p.click(2500.0, 0.0).unwrap();
    let walls = p.shown();
    assert_eq!(walls[0].outlines.len(), 2);
    assert!(walls[0].openings[0].is_cut);
    let under = |x| {
        pick_all(&walls, &[], &[], Point2::new(x, 0.0), 50.0)
            .first()
            .copied()
    };
    assert_eq!((under(2500.0), under(500.0)), (Some(window), Some(p.wall)));
    let beside = pick_all(&walls, &[], &[], Point2::new(2500.0, 130.0), 50.0);
    assert_eq!(
        beside,
        [p.wall],
        "just outside the window is still by the wall"
    );
    let caught = |crossing| {
        let (a, b) = (Point2::new(1800.0, -200.0), Point2::new(3200.0, 200.0));
        elements_in(&walls, &[], &[], a, b, crossing)
    };
    assert_eq!(caught(false), [window]);
    assert_eq!(caught(true), [p.wall, window]);

    // A high window is above the cut, so the wall reads as solid.
    p.doc
        .transact("Raise", |t| {
            t.set_parameter(window, BuiltIn::SillHeight, Value::Length(1700.0))
        })
        .unwrap();
    let walls = p.shown();
    assert_eq!(walls[0].outlines.len(), 1);
    assert_eq!(
        pick_all(&walls, &[], &[], Point2::new(2500.0, 0.0), 50.0)
            .first()
            .copied(),
        Some(p.wall)
    );
}
