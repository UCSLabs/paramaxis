//! Sketch mode, against a real document.

use paramaxis_core::*;
use paramaxis_tools::*;

struct Plan {
    doc: Document,
    level: ElementId,
    sketch: Sketch,
}

/// A room 5 × 4 m to wall centrelines, with walls 200 mm thick.
fn plan() -> Plan {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let level = doc
        .transact("Room", |t| {
            let level = t.create_level(None, 0.0)?;
            let corners = [(0.0, 0.0), (5000.0, 0.0), (5000.0, 4000.0), (0.0, 4000.0)]
                .map(|(x, y)| Point2::new(x, y));
            for i in 0..4 {
                let line = Line2::new(corners[i], corners[(i + 1) % 4]);
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
            }
            Ok(level)
        })
        .unwrap();
    doc.clear_history();
    let type_id = doc.types_in(Category::Floors)[0];
    let settings = SketchSettings::new(Category::Floors, type_id);
    Plan {
        sketch: Sketch::new(Category::Floors, settings),
        doc,
        level,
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

    fn click(&mut self, x: f64, y: f64) -> Result<()> {
        let walls = self.shown();
        self.sketch.click(&self.doc, self.level, &walls, at(x, y))
    }

    fn draw(&mut self, points: &[(f64, f64)]) {
        for &(x, y) in points {
            self.click(x, y).unwrap();
        }
    }

    fn finish(&mut self) -> Result<SlabShape> {
        let id = self.sketch.finish(&mut self.doc)?;
        self.doc.slab_shape(id)
    }
}

#[test]
fn lines_close_into_a_boundary() {
    let mut p = plan();
    p.draw(&[
        (8000.0, 0.0),
        (11_000.0, 0.0),
        (11_000.0, 2000.0),
        (8000.0, 2000.0),
        (8010.0, 10.0), // snaps shut
    ]);
    assert_eq!(p.sketch.lines().len(), 4);
    assert!(
        p.sketch.prompt().contains("start"),
        "closing it ends the chain"
    );
    let floor = p.finish().unwrap();
    assert_eq!(floor.area(), 6_000_000.0);
    assert_eq!(p.doc.undo_names().collect::<Vec<_>>(), ["Floor"]);
}

#[test]
fn rectangles_make_outlines_and_holes() {
    let mut p = plan();
    p.sketch.set_mode(SketchMode::Draw(Shape::Rectangle));
    p.draw(&[(8000.0, 0.0), (12_000.0, 3000.0)]);
    p.draw(&[(9000.0, 1000.0), (10_000.0, 2000.0)]);
    let floor = p.finish().unwrap();
    assert_eq!(floor.area(), 12e6 - 1e6);
}

#[test]
fn picked_walls_meet_at_their_corners() {
    for (inside, area) in [(false, 5200.0 * 4200.0), (true, 4800.0 * 3800.0)] {
        let mut p = plan();
        p.sketch.set_mode(SketchMode::PickWalls);
        let d = if inside { -80.0 } else { 80.0 };
        p.draw(&[
            (2000.0, -d),
            (5000.0 + d, 2000.0),
            (2000.0, 4000.0 + d),
            (-d, 2000.0),
        ]);
        assert!((p.finish().unwrap().area() - area).abs() < 1.0, "{inside}");
    }
}

#[test]
fn what_is_picked_from_walls_follows_them() {
    let mut p = plan();
    p.sketch.set_mode(SketchMode::PickWalls);
    p.draw(&[
        (2000.0, -80.0),
        (5080.0, 2000.0),
        (2000.0, 4080.0),
        (-80.0, 2000.0),
    ]);
    let id = p.sketch.finish(&mut p.doc).unwrap();
    let follows = p.doc.slab_walls(id).unwrap();
    let walls: std::collections::BTreeSet<_> = follows[0].iter().map(|w| w.unwrap()).collect();
    assert_eq!(walls.len(), 4);
    let line = |doc: &Document, w| doc.wall_geometry(w).unwrap().location_line;
    let top = |w: &&ElementId| line(&p.doc, **w).start.y + line(&p.doc, **w).end.y > 7000.0;
    let back = *walls.iter().find(top).unwrap();
    let up = |p: &mut Plan, by| {
        p.doc
            .transact("Move", |t| t.move_joined(&[back].into(), 0.0, by))
            .unwrap();
        p.doc.slab_shape(id).unwrap().area()
    };
    let grown = 5200.0 * 5200.0;
    assert!((up(&mut p, 1000.0) - grown).abs() < 1.0);

    // It still does after being sketched again.
    p.sketch = Sketch::edit(&p.doc, id).unwrap();
    p.sketch.finish(&mut p.doc).unwrap();
    assert_eq!(p.doc.slab_walls(id).unwrap(), follows);
    assert!((up(&mut p, -1000.0) - 5200.0 * 4200.0).abs() < 1.0);
}

#[test]
fn an_open_boundary_is_explained_and_can_be_trimmed_shut() {
    let mut p = plan();
    // Two long lines crossing two others, like a hash.
    for points in [
        [(8000.0, 1000.0), (12_000.0, 1000.0)],
        [(8000.0, 3000.0), (12_000.0, 3000.0)],
        [(9000.0, 200.0), (9000.0, 3800.0)],
        [(11_000.0, 200.0), (11_000.0, 3800.0)],
    ] {
        p.draw(&points);
        p.sketch.escape();
        p.sketch.set_mode(SketchMode::Draw(Shape::Line));
    }
    assert!(p.finish().is_err());
    assert!((0..4).all(|i| p.sketch.is_fault(i)));
    assert!(p.doc.undo_names().next().is_none());

    p.sketch.set_mode(SketchMode::Trim);
    let (s, n, w, e) = (
        (10_000.0, 1000.0),
        (10_000.0, 3000.0),
        (9000.0, 2000.0),
        (11_000.0, 2000.0),
    );
    p.draw(&[s, w, w, n, n, e, e, s]);
    assert_eq!(p.finish().unwrap().area(), 4e6);
}

#[test]
fn crossing_boundaries_are_refused_and_the_sketch_survives() {
    let mut p = plan();
    p.sketch.set_mode(SketchMode::Draw(Shape::Rectangle));
    p.draw(&[(8000.0, 0.0), (12_000.0, 3000.0)]);
    p.draw(&[(10_000.0, 1000.0), (14_000.0, 2000.0)]);
    assert!(p.finish().is_err());
    assert_eq!(p.sketch.lines().len(), 8);
    p.sketch.undo();
    assert_eq!(p.sketch.lines().len(), 4);
    p.sketch.redo();
    p.sketch.undo();
    assert!(p.finish().is_ok());
}

#[test]
fn typed_lengths_and_deleting_lines() {
    let mut p = plan();
    p.click(8000.0, 0.0).unwrap();
    let walls = p.shown();
    p.sketch.pointer(&p.doc, p.level, &walls, at(9000.0, 20.0));
    assert!("1.25m".chars().all(|c| p.sketch.type_char(c)));
    p.sketch.enter().unwrap();
    assert_eq!(p.sketch.lines()[0].end, Point2::new(9250.0, 0.0));
    p.sketch.escape();
    p.sketch.escape();
    assert_eq!(p.sketch.mode(), SketchMode::Select);
    p.click(8500.0, 10.0).unwrap();
    assert!(p.sketch.is_selected(0));
    p.sketch.delete_selected();
    assert!(p.sketch.lines().is_empty());
    assert!(p.finish().is_err());
}

#[test]
fn a_finished_boundary_can_be_edited() {
    let mut p = plan();
    p.sketch.set_mode(SketchMode::Draw(Shape::Rectangle));
    p.draw(&[(8000.0, 0.0), (12_000.0, 3000.0)]);
    let id = p.sketch.finish(&mut p.doc).unwrap();
    p.sketch = Sketch::edit(&p.doc, id).unwrap();
    assert_eq!(p.sketch.lines().len(), 4);
    p.sketch.set_mode(SketchMode::Draw(Shape::Rectangle));
    p.draw(&[(9000.0, 1000.0), (10_000.0, 2000.0)]);
    p.sketch.settings.offset = -50.0;
    assert_eq!(p.sketch.finish(&mut p.doc), Ok(id));
    let floor = p.doc.slab_shape(id).unwrap();
    assert_eq!((floor.area(), floor.top), (11e6, -50.0));
    assert_eq!(p.doc.undo_names().next(), Some("Edit Boundary"));
}

#[test]
fn plans_show_floors_and_tab_reaches_them() {
    let mut p = plan();
    p.sketch.set_mode(SketchMode::PickWalls);
    p.draw(&[
        (2000.0, -80.0),
        (5080.0, 2000.0),
        (2000.0, 4080.0),
        (-80.0, 2000.0),
    ]);
    let id = p.sketch.finish(&mut p.doc).unwrap();
    let model = BuildingModel::new(&p.doc);
    let slabs = slabs_on(&p.doc, &model, p.level, CUT_HEIGHT).unwrap();
    let walls = p.shown();
    let found = pick_all(&walls, &slabs, &[], Point2::new(2000.0, -90.0), 50.0);
    assert_eq!(found.len(), 2);
    assert_eq!(found[1], id, "the wall comes first");
    let caught = |d: f64, crossing| {
        let (a, b) = (Point2::new(-d, -d), Point2::new(5000.0 + d, 4000.0 + d));
        elements_in(&walls, &slabs, &[], a, b, crossing).contains(&id)
    };
    assert!(caught(200.0, false) && !caught(50.0, false) && !caught(-200.0, true));
}

#[test]
fn roofs_take_slopes_from_their_lines() {
    let mut p = plan();
    let type_id = p.doc.types_in(Category::Roofs)[0];
    let mut settings = SketchSettings::new(Category::Roofs, type_id);
    settings.offset = 3000.0;
    settings.slope = Some(std::f64::consts::FRAC_PI_4);
    settings.overhang = 400.0;
    p.sketch = Sketch::new(Category::Roofs, settings);
    p.sketch.set_mode(SketchMode::PickWalls);
    p.draw(&[
        (2000.0, -80.0),
        (5080.0, 2000.0),
        (2000.0, 4080.0),
        (-80.0, 2000.0),
    ]);
    // 5.2 × 4.2 m to the outside of the walls, and 400 mm more all round.
    let id = p.sketch.finish(&mut p.doc).unwrap();
    let roof = p.doc.slab_shape(id).unwrap();
    assert_eq!(roof.faces.len(), 4);
    let highest = roof.underside(Point2::new(2500.0, 2000.0)).unwrap();
    assert!((highest - 3000.0 - 2500.0).abs() < 1.0, "{highest}");

    // Make the two ends gables.
    p.sketch = Sketch::edit(&p.doc, id).unwrap();
    for x in [5500.0, -500.0] {
        p.click(x, 1000.0).unwrap();
        assert!(p.sketch.current_slope().is_some());
        p.sketch.set_slope(None);
        assert_eq!(p.sketch.current_slope(), None);
    }
    p.sketch.finish(&mut p.doc).unwrap();
    assert_eq!(p.doc.slab_shape(id).unwrap().faces.len(), 2);
    let model = BuildingModel::new(&p.doc);
    let shown = slabs_on(&p.doc, &model, p.level, CUT_HEIGHT).unwrap();
    assert!(shown.is_empty(), "it is above this plan");
    assert!(!model.slabs()[&id].ridges().is_empty());

    // And all four, which leaves it flat.
    p.sketch = Sketch::edit(&p.doc, id).unwrap();
    for y in [-500.0, 4500.0] {
        p.click(2000.0, y).unwrap();
        p.sketch.set_slope(None);
    }
    p.sketch.finish(&mut p.doc).unwrap();
    assert!(p.doc.slab_shape(id).unwrap().faces.is_empty());
}

#[test]
fn corners_of_a_boundary_are_rounded_as_it_is_drawn() {
    let lost = |r: f64| (4.0 - std::f64::consts::PI) * r * r;
    let mut p = plan();
    (p.sketch.settings.rounds, p.sketch.settings.radius) = (true, 500.0);
    // Whichever way round it is drawn.
    for corners in [
        [
            (8e3, 0.0),
            (11e3, 0.0),
            (11e3, 2e3),
            (8e3, 2e3),
            (8010.0, 10.0),
        ],
        [
            (8e3, 4e3),
            (8e3, 6e3),
            (11e3, 6e3),
            (11e3, 4e3),
            (8010.0, 4010.0),
        ],
    ] {
        p.draw(&corners);
    }
    assert_eq!(p.sketch.lines().len(), 16);
    p.sketch.undo();
    assert_eq!(p.sketch.lines().len(), 13, "one step back opens it again");
    p.sketch.redo();
    let floor = p.finish().unwrap();
    assert!(
        (floor.area() - 2.0 * (6e6 - lost(500.0))).abs() < 5e3,
        "{}",
        floor.area()
    );

    let mut p = plan();
    (p.sketch.settings.rounds, p.sketch.settings.radius) = (true, 500.0);
    p.sketch.set_mode(SketchMode::Draw(Shape::Rectangle));
    p.draw(&[(8e3, 0.0), (11e3, 2e3)]);
    assert_eq!(p.sketch.lines().len(), 8);
    let floor = p.finish().unwrap();
    assert!(
        (floor.area() - (6e6 - lost(500.0))).abs() < 5e3,
        "{}",
        floor.area()
    );
}

#[test]
fn an_arrow_takes_over_from_the_slopes_of_edges() {
    let mut p = plan();
    let type_id = p.doc.types_in(Category::Roofs)[0];
    p.sketch = Sketch::new(
        Category::Roofs,
        SketchSettings::new(Category::Roofs, type_id),
    );
    p.sketch.set_mode(SketchMode::Draw(Shape::Rectangle));
    p.draw(&[(0.0, 0.0), (5000.0, 4000.0)]);
    assert!(p.sketch.slope(0).is_some());
    p.sketch.set_mode(SketchMode::Arrow);
    p.draw(&[(2500.0, 1000.0), (2500.0, 3000.0)]);
    assert!(p.sketch.slope(0).is_none() && p.sketch.is_arrow_selected());
    p.sketch.undo();
    assert!(p.sketch.slope(0).is_some() && p.sketch.arrow().is_none());
    p.sketch.redo();
    p.sketch.set_arrow_rise(0.0, 500.0);
    let roof = p.finish().unwrap();
    assert_eq!(roof.faces.len(), 1);
    assert!((roof.underside(Point2::new(2500.0, 3000.0)).unwrap() - 500.0).abs() < 0.01);

    // It is there again when the roof is edited, can be picked, and taken away.
    p.sketch = Sketch::edit(&p.doc, roof.id).unwrap();
    assert_eq!(p.sketch.arrow().unwrap().head, 500.0);
    p.click(2500.0, 2000.0).unwrap();
    assert!(p.sketch.is_arrow_selected());
    p.sketch.delete_selected();
    assert!(p.finish().unwrap().faces.is_empty());
}
