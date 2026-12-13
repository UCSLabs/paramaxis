//! Curved walls and curved edges.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;
use std::f64::consts::PI;

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

struct Plan {
    p: Project,
    model: BuildingModel,
}

impl Plan {
    fn new() -> Self {
        let mut p = project();
        let model = BuildingModel::new(&p.doc);
        p.doc.take_changes();
        Self { p, model }
    }

    fn edit<T>(&mut self, edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> T {
        let made = self.p.doc.transact("Edit", edit).unwrap();
        let changes = self.p.doc.take_changes();
        self.model.update(&self.p.doc, Some(&changes));
        let fresh = BuildingModel::new(&self.p.doc);
        assert_eq!(self.model.walls(), fresh.walls());
        assert_eq!(self.model.rooms(), fresh.rooms());
        for (id, shape) in self.model.walls() {
            assert_eq!(&self.p.doc.wall_shape(*id).unwrap(), shape);
        }
        made
    }

    fn wall(&mut self, line: Line2) -> ElementId {
        let mut placement = self.p.placement(WallExtent::Up(3000.0));
        placement.line = line;
        self.edit(|t| t.create_wall(&placement))
    }

    /// A round room 10 m across to the middle of its walls.
    fn rotunda(&mut self) -> [ElementId; 2] {
        let (west, east) = (p(-5000.0, 0.0), p(5000.0, 0.0));
        [Line2::arc(west, east, 1.0), Line2::arc(east, west, 1.0)].map(|l| self.wall(l))
    }
}

/// Within a part in a thousand, as arcs are built from straight parts.
fn about(a: f64, b: f64) {
    assert!((a - b).abs() <= b.abs() * 1e-3, "{a} is not about {b}");
}

#[test]
fn curved_walls_measure_along_the_curve() {
    let mut h = Plan::new();
    let [a, _] = h.rotunda();
    assert_eq!(h.p.value(a, BuiltIn::Length), Value::Length(5000.0 * PI));
    let shape = &h.model.walls()[&a];
    assert_eq!(shape.joined(), [true, true]);
    about(shape.area(), 5000.0 * PI * 3000.0);
    let (out, inside) = (shape.exterior_face(), shape.interior_face());
    let radii = [out, inside].map(|f| f.circle().unwrap().1.round());
    assert!(
        radii == [4900.0, 5100.0] || radii == [5100.0, 4900.0],
        "{radii:?}"
    );
}

#[test]
fn rooms_fill_round_walls() {
    let mut h = Plan::new();
    h.rotunda();
    let level = h.p.l1;
    let room = h.edit(|t| t.create_room(level, p(3000.0, 100.0)));
    about(h.model.rooms()[&room].area(), PI * 4900.0 * 4900.0);
    // A straight wall across divides it in two.
    h.wall(Line2::new(p(0.0, -5000.0), p(0.0, 5000.0)));
    let half = h.model.rooms()[&room].area();
    about(half, PI * 4900.0 * 4900.0 / 2.0 - 100.0 * 9800.0);
}

#[test]
fn straight_walls_stop_at_the_side_of_a_curved_one() {
    let mut h = Plan::new();
    h.rotunda();
    let spoke = h.wall(Line2::new(p(0.0, 0.0), p(3000.0, 4000.0)));
    let shape = &h.model.walls()[&spoke];
    assert_eq!(shape.joined(), [false, true]);
    let end = shape.exterior_face().end;
    about(end.x.hypot(end.y), 4901.0);
}

#[test]
fn doors_stay_put_when_a_curved_wall_grows() {
    let mut h = Plan::new();
    let arc = Line2::around(p(0.0, 0.0), p(5000.0, 0.0), p(0.0, 1.0), true);
    let wall = h.wall(arc);
    let level = h.p.l1;
    let middle = arc.length() / 2.0;
    let hole = h.edit(|t| t.create_wall_opening(wall, level, middle, 0.0, [1000.0, 2100.0]));
    let place = |h: &Plan| {
        let shape = &h.model.walls()[&wall];
        let o = shape.openings()[0];
        shape.geometry.location_line.at((o.from + o.to) / 2.0)
    };
    let before = place(&h);
    let about_area = arc.length() * 3000.0 - 1000.0 * 2100.0;
    about(h.model.walls()[&wall].area(), about_area);
    let longer = Line2::around(p(0.0, 0.0), p(4000.0, -3000.0), arc.end, true);
    h.edit(|t| t.set_wall_line(wall, longer));
    let after = place(&h);
    assert!((before.x - after.x).hypot(before.y - after.y) < 1e-6);
    assert!(h.p.doc.name(hole).is_err() || h.p.doc.category(hole).is_ok());
    let outlines = h.model.walls()[&wall].outlines_at(1000.0);
    assert_eq!(outlines.len(), 2);
}

#[test]
fn curved_walls_split_mirror_and_follow() {
    let mut h = Plan::new();
    let arc = Line2::around(p(0.0, 0.0), p(5000.0, 0.0), p(0.0, 1.0), true);
    let wall = h.wall(arc);
    let rest = h.edit(|t| t.split_wall(wall, p(3000.0, 3000.0)));
    let lengths = [wall, rest].map(|w| h.p.doc.wall_geometry(w).unwrap().length());
    about(lengths[0], arc.length() / 2.0);
    about(lengths[0] + lengths[1], arc.length());

    let axis = Line2::new(p(0.0, 0.0), p(0.0, 1.0));
    let mirror = Transform::mirror(axis).unwrap();
    h.edit(|t| t.transform(&BTreeSet::from([wall]), &mirror));
    let line = h.p.doc.wall_geometry(wall).unwrap().location_line;
    assert!(line.bulge < 0.0);
    let (centre, radius) = line.circle().unwrap();
    assert!(centre.x.hypot(centre.y) < 1e-6 && (radius - 5000.0).abs() < 1e-6);
    h.p.doc.undo(2);
    let changes = h.p.doc.take_changes();
    h.model.update(&h.p.doc, Some(&changes));

    // A wall from its end moves, and it stretches round to meet it.
    let top = h.wall(Line2::new(p(0.0, 5000.0), p(0.0, 9000.0)));
    h.edit(|t| t.move_joined(&BTreeSet::from([top]), -3000.0, 0.0));
    let line = h.p.doc.wall_geometry(wall).unwrap().location_line;
    assert!((line.end.x + 3000.0).abs() < 1e-6 && (line.end.y - 4000.0).abs() < 1e-6);
    assert!((line.circle().unwrap().1 - 5000.0).abs() < 1e-6);
}

#[test]
fn impossible_curves_are_refused() {
    let mut h = Plan::new();
    let mut placement = h.p.placement(WallExtent::Up(3000.0));
    placement.line = Line2::arc(p(0.0, 0.0), p(150.0, 0.0), 1.0);
    let tight = h.p.doc.transact("Tight", |t| t.create_wall(&placement));
    assert!(tight.is_err(), "tighter than half its thickness");
    placement.line = Line2::arc(p(0.0, 0.0), p(150.0, 0.0), f64::NAN);
    assert!(
        h.p.doc
            .transact("NaN", |t| t.create_wall(&placement))
            .is_err()
    );
    let arc = Line2::arc(p(0.0, 0.0), p(5000.0, 0.0), 0.5);
    assert!(
        h.p.doc
            .transact("Plane", |t| t.create_reference_plane(None, arc))
            .is_err()
    );
}

#[test]
fn floors_can_have_curved_edges() {
    let mut h = Plan::new();
    let level = h.p.l1;
    let kind = h.p.doc.types_in(Category::Floors)[0];
    let disc = Boundary {
        profile: None,
        loops: vec![vec![
            p(0.0, 0.0),
            p(2000.0, 0.0),
            p(2000.0, 2000.0),
            p(0.0, 2000.0),
        ]],
        bulges: vec![vec![0.0, 1.0, 0.0, 0.0]],
        slopes: vec![],
    };
    let floor = h.edit(|t| t.create_slab(kind, level, 0.0, disc.clone()));
    about(h.model.slabs()[&floor].area(), 4e6 + PI * 1e6 / 2.0);
    assert_eq!(h.p.doc.slab_boundary(floor), Ok(disc.clone()));
    let roof = h.p.doc.types_in(Category::Roofs)[0];
    let sloping = Boundary {
        profile: None,
        slopes: vec![vec![Some(0.5); 4]],
        ..disc.clone()
    };
    assert!(
        h.p.doc
            .transact("Roof", |t| t.create_slab(roof, level, 0.0, sloping))
            .is_err()
    );
    // A curve that crosses another edge.
    let crossed = Boundary {
        profile: None,
        bulges: vec![vec![-1.5, 0.0, 0.0, 0.0]],
        ..disc
    };
    assert!(
        h.p.doc
            .transact("Bad", |t| t.create_slab(kind, level, 0.0, crossed))
            .is_err()
    );
}

#[test]
fn curved_walls_rise_to_a_roof() {
    let mut h = Plan::new();
    let [wall, _] = h.rotunda();
    let level = h.p.l1;
    let kind = h.p.doc.types_in(Category::Roofs)[0];
    let pitch: f64 = 0.4;
    let square = [(-7e3, -7e3), (7e3, -7e3), (7e3, 7e3), (-7e3, 7e3)];
    let gable = Boundary {
        profile: None,
        loops: vec![square.map(|(x, y)| p(x, y)).to_vec()],
        slopes: vec![vec![Some(pitch), None, Some(pitch), None]],
        bulges: vec![],
    };
    let roof = h.edit(|t| {
        let roof = t.create_slab(kind, level, 3000.0, gable)?;
        t.attach_top(wall, Some(roof)).map(|()| roof)
    });
    let shape = &h.model.walls()[&wall];
    // Lowest at the far side of the circle, and highest under the ridge.
    let height = |y: f64| 3000.0 + (7000.0 - y) * pitch.tan();
    about(shape.top_at(shape.geometry.length() / 2.0), height(5000.0));
    about(shape.highest(), height(0.0));
    assert!(h.model.slabs().contains_key(&roof));
}
