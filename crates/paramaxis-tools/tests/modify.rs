//! The Modify tools as a user drives them.

use std::collections::BTreeSet;

use paramaxis_core::*;
use paramaxis_tools::*;

struct Plan {
    doc: Document,
    level: ElementId,
    walls: Vec<ElementId>,
    selection: BTreeSet<ElementId>,
    tool: ModifyTool,
}

/// Walls 200 mm thick along the given lines, with the first `selected` chosen.
fn plan(op: Op, lines: &[(f64, f64, f64, f64)], selected: usize) -> Plan {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let (level, walls) = doc
        .transact("Walls", |t| {
            let level = t.create_level(None, 0.0)?;
            let place = |&(a, b, c, d): &(f64, f64, f64, f64)| {
                let line = Line2::new(Point2::new(a, b), Point2::new(c, d));
                t.create_wall(&WallPlacement::new(
                    wall_type,
                    level,
                    line,
                    WallExtent::Up(3000.0),
                ))
            };
            let walls = lines.iter().map(place).collect::<Result<Vec<_>>>()?;
            Ok((level, walls))
        })
        .unwrap();
    doc.clear_history();
    Plan {
        selection: walls[..selected].iter().copied().collect(),
        doc,
        level,
        walls,
        tool: ModifyTool::new(op),
    }
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: Point2::new(x, y),
        reach: 60.0,
        orthogonal: false,
    }
}

impl Plan {
    fn shown(&self) -> Vec<PlanWall> {
        walls_on(&self.doc, &self.doc.wall_shapes(), self.level, CUT_HEIGHT).unwrap()
    }

    fn hover(&mut self, x: f64, y: f64) {
        let walls = self.shown();
        self.tool
            .pointer(&mut self.doc, &walls, &self.selection, at(x, y));
    }

    fn try_click(&mut self, x: f64, y: f64) -> Result<Outcome> {
        let walls = self.shown();
        self.tool
            .click(&mut self.doc, &walls, &self.selection, at(x, y))
    }

    /// Clicks, checking that the preview was what then happened.
    fn click(&mut self, x: f64, y: f64) -> Outcome {
        self.hover(x, y);
        let preview: Vec<_> = self.tool.preview().to_vec();
        let outcome = self.try_click(x, y).unwrap();
        if matches!(outcome, Outcome::Changed { .. }) {
            assert!(!preview.is_empty());
            let now: Vec<_> = self.doc.wall_shapes().into_values().collect();
            assert!(preview.iter().all(|shape| now.contains(shape)));
        }
        outcome
    }

    fn type_in(&mut self, text: &str) -> Result<Outcome> {
        assert!(text.chars().all(|c| self.tool.type_char(c)));
        self.tool.enter(&mut self.doc, &self.selection)
    }

    /// Location lines of every wall, in order of creation.
    fn lines(&self) -> Vec<[f64; 4]> {
        let round = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
        let ids = self.doc.instances_of(self.doc.default_wall_type());
        ids.iter()
            .map(|id| {
                let l = self.doc.wall_geometry(*id).unwrap().location_line;
                [l.start.x, l.start.y, l.end.x, l.end.y].map(round)
            })
            .collect()
    }
}

fn done(select: Option<Vec<ElementId>>) -> Outcome {
    Outcome::Changed {
        select,
        finished: true,
    }
}

const SOUTH: (f64, f64, f64, f64) = (0.0, 0.0, 5000.0, 0.0);
const EAST: (f64, f64, f64, f64) = (5000.0, 0.0, 5000.0, 4000.0);

#[test]
fn move_by_two_clicks() {
    let mut p = plan(Op::Move, &[SOUTH, EAST], 1);
    assert_eq!(p.click(1000.0, 3000.0), Outcome::Picked);
    assert_eq!(p.click(1000.0, 2000.0), done(None));
    assert_eq!(
        p.lines(),
        [
            [0.0, -1000.0, 5000.0, -1000.0],
            [5000.0, -1000.0, 5000.0, 4000.0]
        ]
    );
    assert_eq!(p.doc.undo_names().next(), Some("Move"));
}

#[test]
fn move_by_a_typed_distance_without_neighbours() {
    let mut p = plan(Op::Move, &[SOUTH, EAST], 1);
    p.tool.settings.disjoin = true;
    p.click(1000.0, 3000.0);
    p.hover(1010.0, 2000.0);
    assert!(p.tool.type_char('7'));
    p.hover(1010.0, 2000.0);
    assert_eq!(p.tool.readout().unwrap().1, "7|");
    p.tool.backspace();
    assert!("1.25m".chars().all(|c| p.tool.type_char(c)));
    p.hover(1010.0, 2000.0);
    assert!(p.tool.enter(&mut p.doc, &p.selection).is_ok());
    assert_eq!(
        p.lines(),
        [
            [0.0, -1250.0, 5000.0, -1250.0],
            [5000.0, 0.0, 5000.0, 4000.0]
        ]
    );
}

#[test]
fn copy_once_or_repeatedly() {
    let mut p = plan(Op::Copy, &[SOUTH], 1);
    p.click(1000.0, 3000.0);
    let Outcome::Changed { select, finished } = p.click(1000.0, 4000.0) else {
        panic!("no copy");
    };
    assert!(finished);
    assert_eq!(select.unwrap().len(), 1);

    let mut p = plan(Op::Copy, &[SOUTH], 1);
    p.tool.settings.multiple = true;
    p.click(1000.0, 3000.0);
    for y in [4000.0, 5000.0] {
        assert!(matches!(
            p.click(1000.0, y),
            Outcome::Changed {
                finished: false,
                select: None
            }
        ));
    }
    assert_eq!(
        p.lines()[1..],
        [[0.0, 1000.0, 5000.0, 1000.0], [0.0, 2000.0, 5000.0, 2000.0]]
    );
    assert_eq!(p.doc.undo_names().count(), 2);
}

#[test]
fn rotate_about_the_middle_or_a_chosen_centre() {
    let mut p = plan(Op::Rotate, &[SOUTH], 1);
    p.click(4500.0, 0.0);
    p.hover(2520.0, 3000.0);
    assert_eq!(p.tool.readout().unwrap().1, "90°");
    assert_eq!(p.click(2520.0, 3000.0), done(None));
    assert_eq!(p.lines(), [[2500.0, -2500.0, 2500.0, 2500.0]]);

    let mut p = plan(Op::Rotate, &[SOUTH], 1);
    p.tool.place_centre();
    p.click(20.0, 10.0); // snaps to the wall's start
    assert_eq!(p.type_in("-90"), Ok(done(None)));
    assert_eq!(p.lines(), [[0.0, 0.0, 0.0, -5000.0]]);
}

#[test]
fn mirror_about_a_wall_or_a_drawn_axis() {
    let mut p = plan(Op::MirrorPick, &[(1000.0, 2000.0, 4000.0, 2000.0), EAST], 1);
    assert!(matches!(
        p.click(5000.0, 1000.0),
        Outcome::Changed {
            select: Some(_),
            ..
        }
    ));
    assert_eq!(p.lines()[2], [9000.0, 2000.0, 6000.0, 2000.0]);

    let mut p = plan(Op::MirrorDraw, &[SOUTH], 1);
    p.tool.settings.copy = false;
    p.click(1000.0, 1000.0);
    p.click(4000.0, 1000.0);
    assert_eq!(p.lines(), [[0.0, 2000.0, 5000.0, 2000.0]]);
}

#[test]
fn mirror_about_a_line() {
    let grid = |p: &mut Plan, x: f64| {
        let line = Line2::new(Point2::new(x, -9000.0), Point2::new(x, 9000.0));
        let made = p.doc.transact("Grid", |t| t.create_grid(None, line));
        made.unwrap();
    };
    let mut p = plan(Op::MirrorPick, &[SOUTH], 1);
    grid(&mut p, 7000.0);
    p.tool.settings.copy = false;
    // Too far from it.
    p.click(6900.0, 3000.0);
    assert_eq!(p.lines(), [[0.0, 0.0, 5000.0, 0.0]]);
    p.click(6950.0, 3000.0);
    assert_eq!(p.lines(), [[14000.0, 0.0, 9000.0, 0.0]]);

    // One that has no ends is not shown as longer than can be drawn.
    let mut p = plan(Op::MirrorPick, &[SOUTH], 1);
    let line = Line2::new(Point2::new(6000.0, 0.0), Point2::new(6000.0, 1000.0));
    let made = p
        .doc
        .transact("Plane", |t| t.create_reference_plane(None, line));
    made.unwrap();
    p.hover(6000.0, 40_000.0);
    assert_eq!(p.tool.guides()[0].length(), 100_000.0);
    p.tool.settings.copy = false;
    p.click(6000.0, 40_000.0);
    assert_eq!(p.lines(), [[12000.0, 0.0, 7000.0, 0.0]]);

    // Lines drawn in the view, and no curves.
    let mut p = plan(Op::MirrorPick, &[SOUTH], 1);
    p.tool.settings.copy = false;
    let [a, b] = [0.0, 1000.0].map(|y| Point2::new(8000.0, y));
    p.tool.axes = vec![Line2::through(a, Point2::new(8500.0, 500.0), b)];
    p.click(8500.0, 500.0);
    assert_eq!(p.lines(), [[0.0, 0.0, 5000.0, 0.0]]);
    p.tool.axes = vec![Line2::new(a, b)];
    p.click(8010.0, 500.0);
    assert_eq!(p.lines(), [[16000.0, 0.0, 11000.0, 0.0]]);
}

#[test]
fn offset_goes_to_the_side_pointed_at() {
    let mut p = plan(Op::Offset, &[SOUTH], 0);
    p.tool.settings.distance = 1500.0;
    assert!(matches!(
        p.click(2000.0, 130.0),
        Outcome::Changed {
            finished: false,
            ..
        }
    ));
    p.click(2000.0, -130.0);
    assert_eq!(
        p.lines()[1..],
        [
            [0.0, 1500.0, 5000.0, 1500.0],
            [0.0, -1500.0, 5000.0, -1500.0]
        ]
    );
    p.tool.settings.copy = false;
    p.click(2000.0, 130.0);
    assert_eq!(p.lines()[0], [0.0, 1500.0, 5000.0, 1500.0]);
}

#[test]
fn offset_and_scale_go_by_clicks() {
    let mut p = plan(Op::Offset, &[SOUTH], 0);
    p.tool.settings.graphical = true;
    // By the part of it that is held, so a face goes to the place.
    assert_eq!(p.click(2000.0, 100.0), Outcome::Picked);
    assert!(matches!(p.click(2200.0, 1600.0), Outcome::Changed { .. }));
    let lines = [[0.0, 0.0, 5000.0, 0.0], [0.0, 1500.0, 5000.0, 1500.0]];
    assert_eq!(p.lines(), lines);
    assert!(!p.tool.escape(), "ready for another wall");

    let mut p = plan(Op::Scale, &[SOUTH], 1);
    p.tool.settings.graphical = true;
    assert_eq!(p.click(0.0, 0.0), Outcome::Picked);
    assert_eq!(p.click(5000.0, 0.0), Outcome::Picked);
    assert!(matches!(p.click(0.0, 7500.0), Outcome::Changed { .. }));
    assert_eq!(p.lines(), [[0.0, 0.0, 7500.0, 0.0]]);
}

#[test]
fn align_matches_the_lines_clicked() {
    let mut p = plan(Op::Align, &[SOUTH, (0.0, 2000.0, 5000.0, 2000.0), EAST], 0);
    // Top face of one to the top face of the other.
    assert_eq!(p.click(1000.0, 95.0), Outcome::Picked);
    assert!(p.try_click(5000.0, 3000.0).is_err(), "not parallel");
    assert!(matches!(p.click(1000.0, 2095.0), Outcome::Changed { .. }));
    assert_eq!(p.lines()[1], [0.0, 0.0, 5000.0, 0.0]);

    let mut p = plan(Op::Align, &[SOUTH, (0.0, 2000.0, 5000.0, 2000.0)], 0);
    p.click(1000.0, 95.0);
    p.click(1000.0, 2000.0);
    assert_eq!(p.lines()[1], [0.0, 100.0, 5000.0, 100.0]);
}

#[test]
fn trim_keeps_the_parts_clicked() {
    // They cross at (3000, 0), each running past the other.
    let crossed = [SOUTH, (3000.0, -2000.0, 3000.0, 2000.0)];
    let mut p = plan(Op::TrimCorner, &crossed, 0);
    p.click(1000.0, 0.0);
    p.click(3000.0, 1500.0);
    assert_eq!(
        p.lines(),
        [[0.0, 0.0, 3000.0, 0.0], [3000.0, 0.0, 3000.0, 2000.0]]
    );

    // Short of each other, so both extend.
    let apart = [(0.0, 0.0, 2000.0, 0.0), (3000.0, 3000.0, 3000.0, 1000.0)];
    let mut p = plan(Op::TrimCorner, &apart, 0);
    p.click(1000.0, 0.0);
    p.click(3000.0, 2000.0);
    assert_eq!(
        p.lines(),
        [[0.0, 0.0, 3000.0, 0.0], [3000.0, 3000.0, 3000.0, 0.0]]
    );
}

#[test]
fn trim_to_a_boundary_once_or_repeatedly() {
    let lines = [
        SOUTH,
        (1000.0, 500.0, 1000.0, 3000.0),
        (2000.0, -900.0, 2000.0, 3000.0),
    ];
    let mut p = plan(Op::TrimMultiple, &lines, 0);
    p.click(4000.0, 0.0);
    p.click(1000.0, 2000.0);
    p.click(2000.0, 2000.0);
    assert_eq!(p.lines()[0], [0.0, 0.0, 5000.0, 0.0]);
    assert_eq!(
        p.lines()[1..],
        [[1000.0, 0.0, 1000.0, 3000.0], [2000.0, 0.0, 2000.0, 3000.0]]
    );

    let mut p = plan(Op::TrimSingle, &lines, 0);
    p.click(4000.0, 0.0);
    p.click(1000.0, 2000.0);
    assert_eq!(
        p.click(2000.0, 2000.0),
        Outcome::Picked,
        "needs a new boundary"
    );

    let parallel = [SOUTH, (0.0, 2000.0, 5000.0, 2000.0)];
    let mut p = plan(Op::TrimSingle, &parallel, 0);
    p.click(1000.0, 0.0);
    assert!(p.try_click(1000.0, 2000.0).is_err());
}

#[test]
fn split_where_clicked() {
    let mut p = plan(Op::Split, &[SOUTH], 0);
    p.click(2000.0, 30.0);
    assert_eq!(
        p.lines(),
        [[0.0, 0.0, 2000.0, 0.0], [2000.0, 0.0, 5000.0, 0.0]]
    );
    assert_eq!(p.click(2000.0, 3000.0), Outcome::Nothing);
}

#[test]
fn escape_steps_back_then_exits() {
    let mut p = plan(Op::Move, &[SOUTH], 1);
    let before = p.doc.clone();
    p.click(1000.0, 3000.0);
    p.hover(1000.0, 4000.0);
    assert!(p.tool.escape());
    assert!(!p.tool.escape());
    assert!(p.doc.same_contents(&before));
}

#[test]
fn boxes_catch_walls() {
    let p = plan(
        Op::Move,
        &[SOUTH, EAST, (1000.0, 1000.0, 2000.0, 1000.0)],
        0,
    );
    let walls = p.shown();
    let corners = |a, b, c, d| (Point2::new(a, b), Point2::new(c, d));
    let caught = |(a, b), crossing| elements_in(&walls, &[], &[], a, b, crossing);
    let around_one = corners(800.0, 800.0, 2200.0, 1200.0);
    assert_eq!(caught(around_one, false), [p.walls[2]]);
    let clipping = corners(1500.0, 1500.0, 500.0, -500.0);
    assert_eq!(caught(clipping, false), []);
    assert_eq!(caught(clipping, true), [p.walls[0], p.walls[2]]);
    // Within a wall's body, touching no edge.
    let within = corners(2500.0, -10.0, 2600.0, 10.0);
    assert_eq!(caught(within, true), [p.walls[0]]);
}

#[test]
fn corners_are_rounded() {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let p = Point2::new;
    let (level, a, b) = doc
        .transact("Corner", |t| {
            let level = t.create_level(None, 0.0)?;
            let mut wall = |from, to| {
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(
                    wall_type,
                    level,
                    Line2::new(from, to),
                    up,
                ))
            };
            let a = wall(p(0.0, 0.0), p(5000.0, 0.0))?;
            let b = wall(p(5000.0, 0.0), p(5000.0, 4000.0))?;
            Ok((level, a, b))
        })
        .unwrap();
    let walls = walls_on(&doc, &doc.wall_shapes(), level, CUT_HEIGHT).unwrap();
    let mut tool = ModifyTool::new(Op::Fillet);
    let at = |x, y| Pointer {
        at: p(x, y),
        reach: 100.0,
        orthogonal: false,
    };
    let none = Default::default();
    tool.click(&mut doc, &walls, &none, at(1000.0, 0.0))
        .unwrap();
    tool.click(&mut doc, &walls, &none, at(5000.0, 3000.0))
        .unwrap();
    let line = |id| doc.wall_geometry(id).unwrap().location_line;
    assert_eq!(line(a), Line2::new(p(0.0, 0.0), p(4000.0, 0.0)));
    assert!((line(b).start.y - 1000.0).abs() < 1e-6 && line(b).end == p(5000.0, 4000.0));
    let all = doc.instances_of(wall_type);
    assert_eq!(all.len(), 3);
    let arc = line(all[2]);
    let (centre, radius) = arc.circle().unwrap();
    assert!((centre.x - 4000.0).abs() < 1e-6 && (centre.y - 1000.0).abs() < 1e-6);
    assert!((radius - 1000.0).abs() < 1e-6);
    let shapes = doc.wall_shapes();
    assert!(all.iter().all(|w| shapes[w].joined().contains(&true)));
}

#[test]
fn arrays_go_along_a_line() {
    let mut p = plan(Op::Array, &[SOUTH], 1);
    p.tool.settings.count = 4;
    p.click(0.0, 2000.0);
    assert!(
        matches!(p.click(0.0, 5000.0), Outcome::Changed { select: Some(s), finished: true } if s.len() == 3)
    );
    let ys: Vec<_> = p.lines().iter().map(|l| l[1]).collect();
    assert_eq!(ys, [0.0, 3000.0, 6000.0, 9000.0]);
    assert_eq!(p.doc.undo_names().count(), 1);
    // The same length with the last where the click is.
    let mut p = plan(Op::Array, &[SOUTH], 1);
    p.tool.settings.count = 4;
    p.tool.settings.to_last = true;
    p.click(0.0, 2000.0);
    p.click(0.0, 5000.0);
    let ys: Vec<_> = p.lines().iter().map(|l| l[1]).collect();
    assert_eq!(ys, [0.0, 1000.0, 2000.0, 3000.0]);
}

#[test]
fn arrays_go_round_a_centre() {
    let mut p = plan(Op::Array, &[(5000.0, -500.0, 5000.0, 500.0)], 1);
    p.tool.settings.radial = true;
    p.tool.settings.count = 4;
    assert_eq!(p.click(0.0, 0.0), Outcome::Picked);
    assert_eq!(p.click(3000.0, 0.0), Outcome::Picked);
    p.click(0.0, 3000.0);
    assert_eq!(p.lines().len(), 4);
    assert_eq!(p.lines()[1], [500.0, 5000.0, -500.0, 5000.0]);
    assert_eq!(p.lines()[3], [-500.0, -5000.0, 500.0, -5000.0]);
    // Ending where it began goes all the way round evenly.
    let mut p = plan(Op::Array, &[(5000.0, -500.0, 5000.0, 500.0)], 1);
    p.tool.settings.radial = true;
    p.tool.settings.count = 2;
    p.click(0.0, 0.0);
    p.click(3000.0, 0.0);
    p.click(3000.0, 0.0);
    assert_eq!(p.lines()[1], [-5000.0, 500.0, -5000.0, -500.0]);
}

#[test]
fn scaling_keeps_one_point_still_and_doors_their_size() {
    let mut p = plan(Op::Scale, &[SOUTH, EAST], 2);
    let (host, level) = (p.walls[0], p.level);
    let door = p
        .doc
        .transact("Door", |t| {
            starter::load_families(t, Category::Doors)?;
            t.place_opening(&OpeningPlacement {
                type_id: t.types_in(Category::Doors)[0],
                host,
                level,
                along: 1000.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            })
        })
        .unwrap();
    p.tool.settings.factor = 2.0;
    p.click(5000.0, 0.0);
    assert_eq!(
        p.lines(),
        [[-5000.0, 0.0, 5000.0, 0.0], [5000.0, 0.0, 5000.0, 8000.0]]
    );
    let shape = p.doc.wall_shape(host).unwrap();
    let opening = &shape.openings()[0];
    assert_eq!(opening.id, door);
    assert!((opening.from + opening.to - 4000.0).abs() < 1e-6);
    assert!((opening.to - opening.from - 726.0).abs() < 1e-6);
}

#[test]
fn splitting_can_leave_a_gap() {
    let mut p = plan(Op::Split, &[SOUTH], 0);
    p.tool.settings.gap = 50.0;
    p.click(2000.0, 0.0);
    assert_eq!(
        p.lines(),
        [[0.0, 0.0, 1975.0, 0.0], [2025.0, 0.0, 5000.0, 0.0]]
    );
    assert!(p.try_click(10.0, 0.0).is_err(), "no room by the end");
}

#[test]
fn pinned_things_stay_put() {
    let mut p = plan(Op::Move, &[SOUTH, EAST], 1);
    let [south, east] = [p.walls[0], p.walls[1]];
    let pin = |p: &mut Plan, id, on| {
        p.doc
            .transact("Pin", |t| t.set_pinned(&BTreeSet::from([id]), on))
            .unwrap();
    };
    pin(&mut p, south, true);
    p.click(1000.0, 3000.0);
    let refused = p.try_click(1000.0, 2000.0).unwrap_err();
    assert!(refused.to_string().contains("pinned"), "{refused}");
    assert!(p.doc.transact("Delete", |t| t.delete(south)).is_err());
    // A neighbour that is pinned is left behind rather than stretched.
    pin(&mut p, south, false);
    pin(&mut p, east, true);
    p.tool.restart();
    p.click(1000.0, 3000.0);
    p.click(1000.0, 2000.0);
    assert_eq!(p.lines()[1], [5000.0, 0.0, 5000.0, 4000.0]);
    assert_eq!(p.lines()[0][1], -1000.0);
    // Copies are free to move.
    let copy = p.doc.transact("Copy", |t| {
        t.copy(
            &BTreeSet::from([east]),
            &Transform::translation(0.0, 9000.0),
        )
    });
    assert!(!p.doc.is_pinned(copy.unwrap()[0]) && p.doc.is_pinned(east));
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert!(again.is_pinned(east));
}
