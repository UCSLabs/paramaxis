//! Stairs, ramps, railings and curtain walls.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

struct Tower {
    p: Project,
    model: BuildingModel,
}

impl Tower {
    /// Levels 3 m apart.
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
        assert_eq!(
            self.model.components(),
            BuildingModel::new(&self.p.doc).components()
        );
        made
    }

    fn stair(&mut self, category: Category, runs: &[Line2]) -> ElementId {
        let kind = self.p.doc.types_in(category)[0];
        let (l1, l2) = (self.p.l1, self.p.l2);
        let top = TopConstraint::Level {
            level: l2,
            offset: 0.0,
        };
        self.edit(|t| t.create_stair(kind, l1, top, 1000.0, runs.to_vec()))
    }

    fn parts(&self, id: ElementId) -> &[Prism] {
        &self.model.components()[&id].prisms
    }
}

/// Eight treads up, a landing, and eight back down the other side: 18 risers.
fn dogleg() -> [Line2; 2] {
    let length = 270.0 * 8.0;
    [
        line(0.0, 0.0, 0.0, length),
        line(1200.0, length, 1200.0, 0.0),
    ]
}

#[test]
fn stairs_climb_evenly_and_turn_on_a_landing() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    assert_eq!(h.p.value(stair, BuiltIn::RiserCount), Value::Integer(18));
    let Value::Length(riser) = h.p.value(stair, BuiltIn::RiserHeight) else {
        panic!("not a length");
    };
    assert!((riser - 3000.0 / 18.0).abs() < 1e-9);
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasRailings, Value::YesNo(false)));
    let parts = h.parts(stair);
    assert_eq!(parts.len(), 8 + 1 + 8);
    let tops: Vec<_> = parts
        .iter()
        .map(|p| (p.high / riser).round() as i32)
        .collect();
    let expected: Vec<_> = (1..=8).chain([9]).chain(10..=17).collect();
    assert_eq!(tops, expected);
    // The landing spans both runs, and is as deep as they are wide.
    let x = || parts[8].outline.iter().map(|p| p.x);
    let y = || parts[8].outline.iter().map(|p| p.y);
    let range = |v: &mut dyn Iterator<Item = f64>| {
        v.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    assert_eq!(range(&mut x()), (-500.0, 1700.0));
    assert_eq!(range(&mut y()), (2160.0, 3160.0));
}

#[test]
fn stairs_follow_their_levels() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let l2 = h.p.l2;
    h.edit(|t| t.move_level(l2, 2700.0));
    let Value::Length(riser) = h.p.value(stair, BuiltIn::RiserHeight) else {
        panic!("not a length");
    };
    assert!((riser - 150.0).abs() < 1e-9);
    h.edit(|t| t.delete(l2));
    assert_eq!(
        h.p.value(stair, BuiltIn::UnconnectedHeight),
        Value::Length(2700.0)
    );
    let shift = Transform::translation(500.0, 0.0);
    h.edit(|t| t.transform(&BTreeSet::from([stair]), &shift));
    assert_eq!(h.p.doc.plan_extent(stair)[0], Point2::new(500.0, 0.0));
    let l1 = h.p.l1;
    h.p.doc
        .transact("Level", |t| t.create_level(None, 9000.0))
        .unwrap();
    h.edit(|t| t.delete(l1));
    assert!(h.model.components().is_empty());
}

#[test]
fn ramps_slope_and_rest() {
    let mut h = Tower::new();
    let runs = [
        line(0.0, 0.0, 18_000.0, 0.0),
        line(19_500.0, 0.0, 37_500.0, 0.0),
    ];
    let ramp = h.stair(Category::Ramps, &runs);
    h.edit(|t| t.set_parameter(ramp, BuiltIn::HasRailings, Value::YesNo(false)));
    let parts = h.parts(ramp);
    assert_eq!(parts.len(), 3);
    assert!((parts[0].rise_at(Point2::new(18_000.0, 0.0)) - 1500.0).abs() < 1e-6);
    assert_eq!((parts[1].tilt, parts[1].high), ((0.0, 0.0), 1500.0));
    let (_, top) = h.model.components()[&ramp].extent();
    assert!((top - 3000.0).abs() < 1e-6);
}

#[test]
fn railings_run_along_a_path() {
    let mut h = Tower::new();
    let l1 = h.p.l1;
    let path = [(0.0, 0.0), (2000.0, 0.0), (2000.0, 1500.0)];
    let path = path.map(|(x, y)| Point2::new(x, y)).to_vec();
    let rail = h.edit(|t| t.create_railing(l1, path));
    assert_eq!(h.model.components()[&rail].extent(), (0.0, 1100.0));
    h.edit(|t| t.set_parameter(rail, BuiltIn::RailHeight, Value::Length(900.0)));
    assert_eq!(h.model.components()[&rail].extent(), (0.0, 900.0));
    let same = vec![Point2::new(1.0, 1.0); 2];
    assert!(
        h.p.doc
            .transact("None", |t| t.create_railing(l1, same))
            .is_err()
    );
}

#[test]
fn curtain_walls_are_panels_and_mullions() {
    let mut h = Tower::new();
    let grid = CurtainGrid {
        width: 1500.0,
        height: 1500.0,
        mullion: 50.0,
    };
    let mut placement = h.p.placement(WallExtent::Up(3000.0));
    placement.line = line(0.0, 0.0, 6000.0, 0.0);
    let (kind, wall) = h.edit(|t| {
        let kind = t.duplicate_type(t.default_wall_type(), "Curtain")?;
        t.set_curtain_grid(kind, Some(grid))?;
        placement.wall_type = kind;
        Ok((kind, t.create_wall(&placement)?))
    });
    let glass = |h: &Tower| {
        let panes = h.parts(wall).iter();
        // Only glass is thinner than the wall.
        let panes = panes.filter(|p| {
            let y = p.outline.iter().map(|p| p.y.abs()).fold(0.0, f64::max);
            y < 50.0
        });
        panes.count()
    };
    assert_eq!(glass(&h), 4 * 2);
    h.edit(|t| t.set_parameter(kind, BuiltIn::PanelWidth, Value::Length(1000.0)));
    assert_eq!(glass(&h), 6 * 2);
    // A hole takes out the panels it meets.
    let l1 = h.p.l1;
    h.edit(|t| t.create_wall_opening(wall, l1, 500.0, 0.0, [900.0, 2100.0]));
    assert_eq!(glass(&h), 5 * 2);
    let thin = Value::Length(40.0);
    assert!(h.p.set(kind, BuiltIn::PanelWidth, thin).is_err());
    h.edit(|t| t.set_curtain_grid(kind, None));
    assert!(h.model.components().is_empty());
}

#[test]
fn spirals_wind_up_to_the_top() {
    let mut t = Tower::new();
    let kind = t.p.doc.types_in(Category::Stairs)[0];
    let (l1, l2) = (t.p.l1, t.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let (foot, centre) = (Point2::new(700.0, 0.0), Point2::new(0.0, 0.0));
    let wind = |t: &mut Transaction<'_>, clockwise| {
        t.create_spiral_stair(kind, l1, top, 1000.0, [foot, centre], clockwise)
    };
    let id = t.edit(|t| wind(t, false));
    // 3 m in risers of at most 180 takes 17, so 16 treads.
    assert_eq!(t.p.value(id, BuiltIn::RiserCount), Value::Integer(17));
    let treads = |t: &Tower, id| -> Vec<Prism> {
        let all = t.parts(id).iter();
        all.filter(|p| p.outline.len() == 7).cloned().collect()
    };
    let found = treads(&t, id);
    assert_eq!(found.len(), 16);
    let rise = 3000.0 / 17.0;
    for (i, tread) in found.iter().enumerate() {
        assert!((tread.high - rise * (i as f64 + 1.0)).abs() < 1e-6);
        for q in &tread.outline {
            let r = q.x.hypot(q.y);
            assert!((r - 200.0).abs() < 1e-6 || (r - 1200.0).abs() < 1e-6, "{r}");
        }
    }
    // 270 mm a tread at 700 mm from the centre, going anticlockwise.
    let angle = |p: &Prism| {
        p.outline
            .iter()
            .map(|q| q.y.atan2(q.x))
            .fold(f64::MIN, f64::max)
    };
    assert!((angle(&found[0]) - 270.0 / 700.0).abs() < 1e-6);

    // A mirror image winds the other way.
    let axis = Line2::new(Point2::new(0.0, 0.0), Point2::new(1000.0, 0.0));
    let other = t.edit(|t| wind(t, true));
    let clockwise = t.parts(other).to_vec();
    t.edit(|t| t.transform(&BTreeSet::from([other]), &Transform::mirror(axis)?));
    let heights = |p: &[Prism]| p.iter().map(|p| p.high.round()).collect::<Vec<_>>();
    assert_eq!(heights(t.parts(other)), heights(t.parts(id)));
    assert_ne!(clockwise[0].outline, t.parts(id)[0].outline);
    let first = treads(&t, other);
    assert!((angle(&first[0]) - 270.0 / 700.0).abs() < 1e-6);

    let tight = t.p.doc.transact("No", |t| {
        t.create_spiral_stair(kind, l1, top, 1600.0, [foot, centre], false)
    });
    assert!(tight.is_err());
    let ramp = t.p.doc.types_in(Category::Ramps)[0];
    let ramp = t.p.doc.transact("No", |t| {
        t.create_spiral_stair(ramp, l1, top, 1000.0, [foot, centre], false)
    });
    assert!(ramp.is_err());
}

#[test]
fn winders_climb_round_the_corner() {
    let mut h = Tower::new();
    // Up to the north, then left to the west, each 1 m wide.
    let runs = [
        line(0.0, 0.0, 0.0, 270.0 * 6.0),
        line(-500.0, 2120.0, -500.0 - 270.0 * 8.0, 2120.0),
    ];
    let stair = h.stair(Category::Stairs, &runs);
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasRailings, Value::YesNo(false)));
    assert_eq!(h.parts(stair).len(), 6 + 1 + 8);
    assert_eq!(h.p.value(stair, BuiltIn::RiserCount), Value::Integer(16));
    let landing = h.parts(stair)[6].outline.clone();
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasWinders, Value::YesNo(true)));
    // The landing becomes three steps, so two more risers.
    assert_eq!(h.p.value(stair, BuiltIn::RiserCount), Value::Integer(18));
    let rise = 3000.0 / 18.0;
    let parts = h.parts(stair);
    let tops: Vec<_> = parts.iter().map(|p| p.high / rise).collect();
    assert_eq!(tops.len(), 6 + 3 + 8);
    for (i, top) in tops.iter().enumerate() {
        assert!((top - (i + 1) as f64).abs() < 1e-9, "{tops:?}");
    }
    let area = |l: &[Point2]| {
        let pairs = l.iter().zip(l.iter().cycle().skip(1));
        pairs.map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f64>() / 2.0
    };
    let steps = &parts[6..9];
    let sum: f64 = steps.iter().map(|p| area(&p.outline)).sum();
    assert!((sum - area(&landing)).abs() < 1.0, "{sum}");
    // All of them reach the inner corner, and the middle one the outer.
    for step in steps {
        assert!(area(&step.outline) > 0.0);
        let inner = step.outline.iter();
        let mut inner = inner.map(|p| (p.x + 500.0).hypot(p.y - 1620.0));
        assert!(inner.any(|off| off < 1e-6), "{:?}", step.outline);
    }
    let mut middle = steps[1].outline.iter();
    assert!(middle.any(|p| (p.x - 500.0).hypot(p.y - 2620.0) < 1e-6));

    // The other way round is the mirror image.
    let mirrored = runs.map(|r| line(-r.start.x, r.start.y, -r.end.x, r.end.y));
    let right = h.stair(Category::Stairs, &mirrored);
    h.edit(|t| t.set_parameter(right, BuiltIn::HasWinders, Value::YesNo(true)));
    for (a, b) in h.parts(stair)[6..9].iter().zip(&h.parts(right)[6..9]) {
        assert!((area(&a.outline) - area(&b.outline)).abs() < 1.0);
    }
    // Turning back on itself still needs a landing.
    let back = h.stair(Category::Stairs, &dogleg());
    h.edit(|t| t.set_parameter(back, BuiltIn::HasWinders, Value::YesNo(true)));
    assert_eq!(h.p.value(back, BuiltIn::RiserCount), Value::Integer(18));
}
