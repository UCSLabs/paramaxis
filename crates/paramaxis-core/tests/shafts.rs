//! Shafts through floors, roofs and ceilings, and the views that show them.

mod common;
use common::*;
use paramaxis_core::*;

fn square(x: f64, y: f64, size: f64) -> Loop {
    let corners = [(x, y), (x + size, y), (x + size, y + size), (x, y + size)];
    corners.map(|(x, y)| Point2::new(x, y)).to_vec()
}

struct Tower {
    p: Project,
    floors: [ElementId; 2],
    model: BuildingModel,
}

/// A 10 m square floor on each of two levels.
fn tower() -> Tower {
    let mut p = project();
    let kind = p.doc.types_in(Category::Floors)[0];
    let floors = [p.l1, p.l2].map(|level| {
        let outline = vec![square(0.0, 0.0, 10_000.0)];
        let made = p
            .doc
            .transact("Floor", |t| t.create_slab(kind, level, 0.0, outline));
        made.unwrap()
    });
    let model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    Tower { p, floors, model }
}

impl Tower {
    fn edit<T>(&mut self, edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> T {
        let made = self.p.doc.transact("Edit", edit).unwrap();
        let changes = self.p.doc.take_changes();
        self.model.update(&self.p.doc, Some(&changes));
        assert_eq!(self.model.slabs(), BuildingModel::new(&self.p.doc).slabs());
        for (id, slab) in self.model.slabs() {
            assert_eq!(&self.p.doc.slab_shape(*id).unwrap(), slab);
        }
        made
    }

    /// Areas of both floors, in square metres.
    fn areas(&self) -> [f64; 2] {
        self.floors
            .map(|f| (self.model.slabs()[&f].area() / 1e4).round() / 100.0)
    }
}

#[test]
fn shafts_cut_what_they_pass_through() {
    let mut h = tower();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let up = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let shaft = h.edit(|t| t.create_shaft(l1, 0.0, up, vec![square(1000.0, 1000.0, 2000.0)]));
    assert_eq!(
        h.areas(),
        [100.0, 96.0],
        "it starts on top of the lower floor"
    );
    h.edit(|t| t.set_parameter(shaft, BuiltIn::BaseOffset, Value::Length(-500.0)));
    assert_eq!(h.areas(), [96.0, 96.0]);
    assert_eq!(h.p.value(shaft, BuiltIn::UnconnectedHeight), {
        let heights = [l2, l1].map(|l| h.p.doc.elevation(l).unwrap());
        Value::Length(heights[0] - heights[1] + 500.0)
    });
    // Over the edge, and then over the first one.
    h.edit(|t| t.set_shaft_boundary(shaft, vec![square(9000.0, 9000.0, 2000.0)]));
    assert_eq!(h.areas(), [99.0, 99.0]);
    h.edit(|t| t.create_shaft(l1, -500.0, up, vec![square(8500.0, 8500.0, 1000.0)]));
    assert_eq!(h.areas(), [98.25, 98.25]);
    h.edit(|t| t.delete(l2));
    let top = h.p.doc.wall_top(shaft);
    assert!(
        matches!(top, Ok(TopConstraint::Unconnected { .. })),
        "{top:?}"
    );
}

#[test]
fn sloping_roofs_keep_their_slopes_round_a_shaft() {
    let mut h = tower();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let kind = h.p.doc.types_in(Category::Roofs)[0];
    let pitch = 30f64.to_radians();
    let roof = h.edit(|t| {
        let boundary = Boundary {
            profile: None,
            bulges: vec![],
            loops: vec![square(0.0, 0.0, 10_000.0)],
            slopes: vec![vec![Some(pitch); 4]],
        };
        t.create_slab(kind, l2, 3000.0, boundary)
    });
    let whole = h.model.slabs()[&roof].clone();
    assert_eq!(whole.ridges().len(), 8);
    let up = TopConstraint::Unconnected { height: 20_000.0 };
    // In the middle of one face, where it leaves a hole.
    h.edit(|t| t.create_shaft(l1, 0.0, up, vec![square(4500.0, 1000.0, 1000.0)]));
    let cut = &h.model.slabs()[&roof];
    let lost = whole.area() - cut.area();
    assert!((lost - 1e6 / pitch.cos()).abs() < 10.0, "{lost}");
    assert_eq!(cut.ridges().len(), 8, "no line where the face is divided");
    let at = Point2::new(2000.0, 500.0);
    let (a, b) = (whole.underside(at).unwrap(), cut.underside(at).unwrap());
    assert!((a - b).abs() < 1e-3);
    assert_eq!(cut.underside(Point2::new(5000.0, 1500.0)), None);
}

#[test]
fn levels_come_with_plans() {
    let mut h = tower();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let kinds: Vec<_> = h.p.doc.views().into_iter().map(|(_, k)| k).collect();
    let plans = |level| {
        [
            ViewKind::FloorPlan { level },
            ViewKind::CeilingPlan { level },
        ]
    };
    assert_eq!(kinds, [plans(l1), plans(l2)].concat());
    let view =
        h.p.doc
            .view_of(ViewKind::CeilingPlan { level: l2 })
            .unwrap();
    assert_eq!(h.p.doc.name(view), h.p.doc.name(l2));
    h.edit(|t| t.delete(l2));
    assert!(h.p.doc.name(view).is_err());
}

#[test]
fn shafts_are_lines_in_3d() {
    let mut h = tower();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let up = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let shaft = h.edit(|t| t.create_shaft(l1, 0.0, up, vec![square(1000.0, 1000.0, 2000.0)]));
    let shape = h
        .model
        .components()
        .get(&shaft)
        .cloned()
        .expect("it is in the model");
    // Four sides at the bottom and the top, and four corners up.
    assert_eq!(shape.strokes.len(), 12);
    let heights: Vec<f64> = shape.strokes.iter().flatten().map(|(_, z)| *z).collect();
    let (low, high) = (
        h.p.doc.elevation(l1).unwrap(),
        h.p.doc.elevation(l2).unwrap(),
    );
    assert!(
        heights.iter().all(|z| *z == low || *z == high),
        "{heights:?}"
    );
    assert!(heights.contains(&low) && heights.contains(&high));
    // Taller, and so are its lines.
    h.edit(|t| t.set_parameter(shaft, BuiltIn::TopOffset, Value::Length(500.0)));
    let shape = &h.model.components()[&shaft];
    let top = shape
        .strokes
        .iter()
        .flatten()
        .map(|(_, z)| *z)
        .fold(f64::MIN, f64::max);
    assert_eq!(top, high + 500.0);
}
