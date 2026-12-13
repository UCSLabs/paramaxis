//! The wall tool as a user drives it, against a real document.

use paramaxis_core::*;
use paramaxis_tools::*;

struct Plan {
    doc: Document,
    l1: ElementId,
    l2: ElementId,
    tool: WallTool,
}

fn plan() -> Plan {
    let mut doc = Document::new();
    let (l1, l2) = doc
        .transact("Levels", |t| {
            Ok((t.create_level(None, 0.0)?, t.create_level(None, 3000.0)?))
        })
        .unwrap();
    doc.clear_history();
    let tool = WallTool::new(WallSettings::new(doc.default_wall_type()));
    Plan { doc, l1, l2, tool }
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: Point2::new(x, y),
        reach: 100.0,
        orthogonal: false,
    }
}

impl Plan {
    fn try_click(&mut self, x: f64, y: f64) -> Result<Clicked> {
        let walls = walls_on(&self.doc, &self.doc.wall_shapes(), self.l1, CUT_HEIGHT).unwrap();
        self.tool.click(&mut self.doc, self.l1, &walls, at(x, y))
    }

    fn click(&mut self, x: f64, y: f64) -> Clicked {
        self.try_click(x, y).unwrap()
    }

    fn hover(&mut self, pointer: Pointer) {
        let walls = walls_on(&self.doc, &self.doc.wall_shapes(), self.l1, CUT_HEIGHT).unwrap();
        self.tool.pointer(&mut self.doc, self.l1, &walls, pointer);
    }

    fn walls(&self) -> Vec<WallGeometry> {
        self.doc
            .instances_of(self.doc.default_wall_type())
            .into_iter()
            .map(|id| self.doc.wall_geometry(id).unwrap())
            .collect()
    }

    /// Location lines as start and end coordinates.
    fn lines(&self) -> Vec<[f64; 4]> {
        let ends = |l: Line2| [l.start.x, l.start.y, l.end.x, l.end.y];
        self.walls().iter().map(|g| ends(g.location_line)).collect()
    }

    fn undo_names(&self) -> Vec<&str> {
        self.doc.undo_names().collect()
    }
}

#[test]
fn a_chain_is_one_undo_step_per_segment() {
    let mut p = plan();
    assert_eq!(p.click(0.0, 0.0), Clicked::Started);
    assert!(matches!(p.click(5000.0, 0.0), Clicked::Placed(ids) if ids.len() == 1));
    p.click(5000.0, 3000.0);
    assert_eq!(
        p.lines(),
        [[0.0, 0.0, 5000.0, 0.0], [5000.0, 0.0, 5000.0, 3000.0]]
    );
    assert_eq!(p.undo_names(), ["Wall - Line", "Wall - Line"]);
    // The first Esc ends the chain, and the second leaves the tool.
    assert!(p.tool.escape());
    assert!(!p.tool.escape());
    assert_eq!(p.walls().len(), 2, "leaving the tool undoes nothing");
}

#[test]
fn without_chain_each_wall_needs_two_clicks() {
    let mut p = plan();
    p.tool.settings.chain = false;
    p.click(0.0, 0.0);
    p.click(5000.0, 0.0);
    assert_eq!(p.click(0.0, 2000.0), Clicked::Started);
}

#[test]
fn returning_to_the_start_closes_and_ends_the_chain() {
    let mut p = plan();
    for (x, y) in [(0.0, 0.0), (0.0, 3000.0), (4000.0, 3000.0), (4000.0, 0.0)] {
        p.click(x, y);
    }
    // Near enough to snap to where it began.
    p.click(40.0, 30.0);
    assert_eq!(p.lines()[3], [4000.0, 0.0, 0.0, 0.0]);
    assert_eq!(p.tool.start(), None);
}

#[test]
fn a_rectangle_is_four_walls_facing_out_in_one_step() {
    // Whichever corner is first, the exterior ends up outside.
    for (a, b) in [
        ((0.0, 0.0), (6000.0, 4000.0)),
        ((6000.0, 0.0), (0.0, 4000.0)),
    ] {
        let mut p = plan();
        p.tool.settings.shape = Shape::Rectangle;
        p.click(a.0, a.1);
        assert!(matches!(p.click(b.0, b.1), Clicked::Placed(ids) if ids.len() == 4));
        assert_eq!(p.undo_names(), ["Wall - Rectangle"]);
        for g in p.walls() {
            let from_centre = |l: Line2| {
                let (x, y) = ((l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0);
                (x - 3000.0).hypot(y - 2000.0)
            };
            assert!(from_centre(g.exterior_face) > from_centre(g.interior_face));
        }
        p.doc.undo(1);
        assert!(p.walls().is_empty());
    }
}

#[test]
fn a_typed_length_is_exact() {
    let mut p = plan();
    p.click(0.0, 0.0);
    p.hover(at(1800.0, 20.0));
    for c in "2345.5".chars() {
        assert!(p.tool.type_char(&mut p.doc, c));
    }
    assert_eq!(p.tool.preview()[0].geometry.length(), 2345.5);
    p.tool.backspace(&mut p.doc);
    p.tool.backspace(&mut p.doc);
    assert!(matches!(p.tool.enter(&mut p.doc), Ok(Clicked::Placed(_))));
    assert_eq!(p.lines(), [[0.0, 0.0, 2345.0, 0.0]]);

    p.hover(at(2345.0, 900.0));
    for c in "1.5m".chars() {
        assert!(p.tool.type_char(&mut p.doc, c));
    }
    p.tool.enter(&mut p.doc).unwrap();
    assert_eq!(p.lines()[1], [2345.0, 0.0, 2345.0, 1500.0]);

    // Nothing is taken before drawing starts, nor is nonsense accepted.
    p.tool.type_char(&mut p.doc, '.');
    assert!(p.tool.enter(&mut p.doc).is_err());
    p.tool.escape();
    assert!(!p.tool.type_char(&mut p.doc, '5'));
}

#[test]
fn the_preview_matches_the_result_and_changes_nothing() {
    let mut p = plan();
    p.tool.settings.offset = 300.0;
    p.tool.settings.location_line = LocationLine::FinishFaceInterior;
    p.click(0.0, 0.0);
    p.click(5000.0, 0.0);
    let before = p.doc.clone();
    p.hover(at(5000.0, 4000.0));
    let preview = p.tool.preview().to_vec();
    assert!(p.doc.same_contents(&before));
    assert_eq!(p.undo_names(), ["Wall - Line"]);
    p.click(5000.0, 4000.0);
    let wall = p.doc.instances_of(p.doc.default_wall_type())[1];
    assert_eq!(preview, [p.doc.wall_shape(wall).unwrap()]);
}

#[test]
fn offset_chains_meet_at_their_corners() {
    let mut p = plan();
    p.tool.settings.offset = 500.0;
    // Clockwise, so the exterior and the offset are outwards.
    for (x, y) in [
        (0.0, 0.0),
        (0.0, 3000.0),
        (4000.0, 3000.0),
        (4000.0, 0.0),
        (0.0, 0.0),
    ] {
        p.click(x, y);
    }
    assert_eq!(
        p.lines(),
        [
            [-500.0, -500.0, -500.0, 3500.0],
            [-500.0, 3500.0, 4500.0, 3500.0],
            [4500.0, 3500.0, 4500.0, -500.0],
            [4500.0, -500.0, -500.0, -500.0],
        ]
    );
    // Undoing a segment also puts back the neighbour it adjusted.
    p.doc.undo(2);
    assert_eq!(p.lines()[1], [-500.0, 3500.0, 4000.0, 3500.0]);
}

#[test]
fn space_flips_the_exterior_side() {
    let mut p = plan();
    p.click(0.0, 0.0);
    p.hover(at(5000.0, 0.0));
    assert_eq!(p.tool.preview()[0].geometry.exterior_face.start.y, 100.0);
    p.tool.flip(&mut p.doc);
    assert_eq!(p.tool.preview()[0].geometry.exterior_face.start.y, -100.0);
    p.click(5000.0, 0.0);
    assert_eq!(p.walls()[0].exterior_face.start.y, -100.0);
}

#[test]
fn settings_reach_the_new_wall() {
    let mut p = plan();
    let (l1, l2) = (p.l1, p.l2);
    let s = &mut p.tool.settings;
    s.to_level = Some(l2);
    s.base_offset = 100.0;
    s.top_offset = -200.0;
    s.structural = true;
    p.click(0.0, 0.0);
    p.click(5000.0, 0.0);
    let g = p.walls()[0];
    assert_eq!((g.base_elevation, g.top_elevation), (100.0, 2800.0));
    let wall = p.doc.instances_of(p.doc.default_wall_type())[0];
    let value = |b| p.doc.parameter(wall, b).unwrap().value;
    assert_eq!(value(BuiltIn::Structural), Some(Value::YesNo(true)));
    assert_eq!(
        value(BuiltIn::BaseConstraint),
        Some(Value::Element(Some(l1)))
    );

    // A wall that cannot exist is refused, and the tool carries on.
    p.tool.settings.to_level = Some(l1);
    assert!(matches!(
        p.try_click(5000.0, 3000.0),
        Err(Error::Unsatisfiable { .. })
    ));
    p.tool.settings.to_level = None;
    p.tool.settings.direction = Direction::Depth;
    assert!(matches!(p.click(5000.0, 3000.0), Clicked::Placed(_)));
    assert_eq!(p.walls()[1].top_elevation, 100.0);
}

#[test]
fn segments_without_length_are_ignored() {
    let mut p = plan();
    p.click(0.0, 0.0);
    assert_eq!(p.click(0.0, 0.0), Clicked::Ignored);
    p.tool.settings.shape = Shape::Rectangle;
    assert_eq!(p.click(5000.0, 0.0), Clicked::Ignored);
    assert!(p.walls().is_empty());
}

#[test]
fn a_snap_override_lasts_for_one_click() {
    let mut p = plan();
    p.click(0.0, 0.0);
    p.click(5000.0, 0.0);
    p.tool.escape();
    p.tool.override_snap(SnapOverride::Off);
    p.click(20.0, 30.0);
    assert_eq!(p.tool.start(), Some(Point2::new(20.0, 30.0)));
    p.hover(at(5010.0, 10.0));
    assert_eq!(p.tool.snap().unwrap().kind, SnapKind::Endpoint);
}

#[test]
fn shift_draws_straight_along_an_axis() {
    let mut p = plan();
    p.click(0.0, 0.0);
    p.hover(Pointer {
        orthogonal: true,
        ..at(3000.0, 1400.0)
    });
    assert_eq!(p.tool.target(), Some(Point2::new(3000.0, 0.0)));
}

#[test]
fn a_plan_shows_walls_from_its_level_to_the_cut_plane() {
    let mut p = plan();
    let (l1, l2) = (p.l1, p.l2);
    let wall_type = p.doc.default_wall_type();
    let mut add = |level, y: f64, extent| {
        let line = Line2::new(Point2::new(0.0, y), Point2::new(5000.0, y));
        p.doc
            .transact("Wall", |t| {
                t.create_wall(&WallPlacement::new(wall_type, level, line, extent))
            })
            .unwrap()
    };
    let full = add(l1, 0.0, WallExtent::UpToLevel(l2));
    let low = add(l1, 1000.0, WallExtent::Up(900.0));
    let basement = add(l1, 2000.0, WallExtent::Down(2500.0));
    let upper = add(l2, 3000.0, WallExtent::Up(2500.0));
    let seen = |level| -> Vec<_> {
        let walls = walls_on(&p.doc, &p.doc.wall_shapes(), level, CUT_HEIGHT).unwrap();
        walls.iter().map(|w| (w.id, w.is_cut)).collect()
    };
    assert_eq!(seen(l1), [(full, true), (low, false)]);
    assert_eq!(seen(l2), [(upper, true)]);
    assert!(!seen(l1).iter().any(|(id, _)| *id == basement));

    let walls = walls_on(&p.doc, &p.doc.wall_shapes(), l1, CUT_HEIGHT).unwrap();
    let pick = |x, y| {
        pick_all(&walls, &[], &[], Point2::new(x, y), 50.0)
            .first()
            .copied()
    };
    assert_eq!(pick(2500.0, 60.0), Some(full));
    assert_eq!(pick(2500.0, 140.0), Some(full));
    assert_eq!(pick(2500.0, 1000.0), Some(low));
    assert_eq!(pick(2500.0, 500.0), None);
}

#[test]
fn chains_run_smoothly_from_lines_into_arcs() {
    let mut p = plan();
    p.tool.settings.offset = 200.0;
    p.click(0.0, 0.0);
    p.click(4000.0, 0.0);
    p.tool.settings.shape = Shape::TangentArc;
    p.tool.override_snap(SnapOverride::Off);
    assert!(matches!(p.click(7000.0, 3000.0), Clicked::Placed(_)));
    p.tool.settings.shape = Shape::Line;
    p.click(7000.0, 6000.0);
    let walls = p.walls();
    let arc = walls[1].location_line;
    // Drawn at 3 m, and moved 200 mm in by the offset.
    assert!((arc.circle().unwrap().1 - 2800.0).abs() < 1e-6);
    for pair in walls.windows(2) {
        let (a, b) = (pair[0].location_line.end, pair[1].location_line.start);
        assert!((a.x - b.x).hypot(a.y - b.y) < 1e-6, "{a:?} {b:?}");
    }
    let shapes = p.doc.wall_shapes();
    assert_eq!(shapes.values().nth(1).unwrap().joined(), [true, true]);
}

#[test]
fn arcs_take_three_clicks_and_typed_radii() {
    let mut p = plan();
    p.tool.settings.shape = Shape::EndsArc;
    assert_eq!(p.click(0.0, 0.0), Clicked::Started);
    assert_eq!(p.click(4000.0, 0.0), Clicked::Started);
    p.hover(at(2000.0, -300.0));
    for c in "2500".chars() {
        assert!(p.tool.type_char(&mut p.doc, c));
    }
    assert!(matches!(p.tool.enter(&mut p.doc), Ok(Clicked::Placed(_))));
    let arc = p.walls()[0].location_line;
    assert!((arc.circle().unwrap().1 - 2500.0).abs() < 1e-6 && arc.bulge > 0.0);
    assert_eq!(p.tool.start(), Some(Point2::new(4000.0, 0.0)), "it chains");

    p.tool.escape();
    p.tool.settings.shape = Shape::InscribedPolygon;
    p.tool.settings.sides = 5;
    p.click(20_000.0, 0.0);
    p.click(23_000.0, 0.0);
    assert_eq!(p.walls().len(), 6);
    assert_eq!(p.undo_names()[0], "Wall - Polygon to corner");
    assert_eq!(p.tool.start(), None);
}

/// How many of the walls curve, each by the radius given.
fn curved(p: &Plan, radius: f64) -> usize {
    let walls = p.walls();
    let arcs = walls.iter().filter_map(|g| g.location_line.circle());
    let radii: Vec<_> = arcs.map(|(_, r)| r).collect();
    assert!(radii.iter().all(|r| (r - radius).abs() < 1e-6), "{radii:?}");
    radii.len()
}

fn length(p: &Plan) -> f64 {
    let walls = p.walls();
    walls.iter().map(|g| g.location_line.length()).sum()
}

#[test]
fn corners_of_walls_are_rounded_as_they_are_drawn() {
    let quarter = 2.0 * 500.0 - 500.0 * std::f64::consts::FRAC_PI_2;
    let mut p = plan();
    (p.tool.settings.rounds, p.tool.settings.radius) = (true, 500.0);
    for (x, y) in [(0.0, 0.0), (0.0, 3000.0)] {
        p.click(x, y);
    }
    assert_eq!(p.walls().len(), 1);
    p.hover(at(4000.0, 3000.0));
    assert_eq!(
        p.tool.preview().len(),
        2,
        "the corner shows before the click"
    );
    assert_eq!(p.walls().len(), 1);
    p.click(4000.0, 3000.0);
    assert_eq!((p.walls().len(), curved(&p, 500.0)), (3, 1));
    // One step takes back the wall and its corner.
    assert_eq!(p.doc.undo(1), 1);
    assert_eq!(p.lines(), [[0.0, 0.0, 0.0, 3000.0]]);
    assert_eq!(p.doc.redo(1), 1);
    p.click(4000.0, 0.0);
    p.click(40.0, 30.0);
    assert_eq!((p.walls().len(), curved(&p, 500.0)), (8, 4));
    assert_eq!(p.tool.start(), None, "it is closed");
    assert!((length(&p) - (14_000.0 - 4.0 * quarter)).abs() < 1e-6);

    // A rectangle is rounded in one step, to one side as well.
    let mut p = plan();
    (p.tool.settings.rounds, p.tool.settings.radius) = (true, 500.0);
    p.tool.settings.shape = Shape::Rectangle;
    p.tool.settings.offset = 100.0;
    p.click(0.0, 0.0);
    p.click(4000.0, 3000.0);
    assert_eq!((p.walls().len(), curved(&p, 500.0)), (8, 4));
    assert!((length(&p) - (14_800.0 - 4.0 * quarter)).abs() < 1e-6);
    assert_eq!(p.undo_names().len(), 1);

    // Where there is no room, the corner stays as it was drawn.
    let mut p = plan();
    (p.tool.settings.rounds, p.tool.settings.radius) = (true, 5000.0);
    for (x, y) in [(0.0, 0.0), (0.0, 3000.0), (4000.0, 3000.0)] {
        p.click(x, y);
    }
    assert_eq!((p.walls().len(), curved(&p, 5000.0)), (2, 0));
}
