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
fn stairs_go_on_up_to_other_levels() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let one = h.parts(stair).len();
    let (l3, l4) = h.edit(|t| Ok((t.create_level(None, 6000.0)?, t.create_level(None, 9600.0)?)));
    assert_eq!(h.p.doc.levels_over_stair(stair), [l3, l4]);
    h.edit(|t| t.continue_stair(stair, Some(l3)));
    assert_eq!(h.parts(stair).len(), one * 2);
    assert!(h.p.doc.stair_warning(stair).is_none());
    // The last storey is taller, so the same steps are too.
    h.edit(|t| t.continue_stair(stair, Some(l4)));
    assert_eq!(h.parts(stair).len(), one * 3);
    let tops = h.parts(stair).iter().filter(|p| p.color != Color::GLASS);
    assert!(tops.map(|p| p.extent().1).fold(0.0, f64::max) > 9600.0);
    let warning = h.p.doc.stair_warning(stair).unwrap();
    assert!(
        warning.contains("needs 20") && warning.contains("200 mm"),
        "{warning}"
    );
    // A railing on the next floor up goes by the storey it is on.
    let l2 = h.p.l2;
    let path = vec![Point2::new(-400.0, 0.0), Point2::new(-400.0, 2000.0)];
    let rail = h.edit(|t| {
        let made = t.create_railing(l2, path)?;
        t.host_railing(made, Some(stair))?;
        Ok(made)
    });
    let (low, high) = h.model.components()[&rail].extent();
    assert!(low > 3000.0 && high < 6000.0, "{low} {high}");
    // Without its last level, it goes as far as the one below.
    h.edit(|t| t.delete(l4));
    assert_eq!(h.p.doc.stair_goes_on_to(stair), Ok(Some(l3)));
    let l1 = h.p.l1;
    let below = |t: &mut Transaction<'_>| t.continue_stair(stair, Some(l1));
    assert!(h.p.doc.transact("Below", below).is_err());
    h.edit(|t| t.continue_stair(stair, None));
    assert_eq!(h.parts(stair).len(), one);
}

#[test]
fn stairs_are_flipped_and_drawn_again() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let first = h.parts(stair)[0].outline.clone();
    h.edit(|t| t.flip_stair(stair));
    // It now starts where it ended, beside where it did.
    let x = |outline: &[Point2]| outline.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    assert!((x(&h.parts(stair)[0].outline) - x(&first) - 1200.0).abs() < 1e-6);
    h.edit(|t| t.flip_stair(stair));
    assert!((x(&h.parts(stair)[0].outline) - x(&first)).abs() < 1e-6);
    let straight = [line(0.0, 0.0, 270.0 * 17.0, 0.0)];
    let drawn = h.stair(Category::Stairs, &straight);
    h.edit(|t| t.redraw_stair(stair, drawn));
    assert!(h.p.doc.category(drawn).is_err());
    let alike = h.stair(Category::Stairs, &straight);
    assert_eq!(h.parts(stair), h.parts(alike));
    // A spiral ends up at the same places the other way round.
    let kind = h.p.doc.types_in(Category::Stairs)[0];
    let (l1, l2) = (h.p.l1, h.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let ends = [Point2::new(2000.0, 0.0), Point2::new(0.0, 0.0)];
    let spiral = h.edit(|t| t.create_spiral_stair(kind, l1, top, 900.0, ends, false));
    let before = h.p.doc.stair_drawn(spiral).unwrap();
    h.edit(|t| t.flip_stair(spiral));
    let after = h.p.doc.stair_drawn(spiral).unwrap();
    assert!(after.clockwise && !before.clockwise);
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

    // Its type says how far apart its posts are, how wide, and how many rails
    // go under the handrail.
    let kind = h.p.doc.type_of(rail).unwrap();
    assert_eq!(h.p.doc.railing_make(kind), RailingMake::default());
    let count = |h: &Tower| h.model.components()[&rail].prisms.len();
    // Five posts, at the ends, the corner and halfway along each length, and
    // two rails on each length.
    let was = count(&h);
    assert_eq!(was, 5 + 2 * 2);
    h.edit(|t| t.set_parameter(kind, BuiltIn::PostSpacing, Value::Length(500.0)));
    assert_eq!(count(&h), was + 2 + 1);
    h.edit(|t| t.set_parameter(kind, BuiltIn::LowerRails, Value::Integer(3)));
    assert_eq!(count(&h), was + 3 + 2 * 2, "two more rails on each length");
    h.edit(|t| t.set_parameter(kind, BuiltIn::PostWidth, Value::Length(60.0)));
    let post = &h.model.components()[&rail].prisms[0];
    let xs = post.outline.iter().map(|p| p.x);
    let wide = xs.clone().fold(f64::MIN, f64::max) - xs.fold(f64::MAX, f64::min);
    assert!((wide - 60.0).abs() < 0.01, "{wide}");
    // And how far apart balusters are between the posts, none being usual.
    let was = count(&h);
    h.edit(|t| t.set_parameter(kind, BuiltIn::BalusterSpacing, Value::Length(100.0)));
    let parts = &h.model.components()[&rail].prisms;
    let size = |p: &&Prism| {
        let span = |of: fn(&Point2) -> f64| {
            let all = p.outline.iter().map(of);
            all.clone().fold(f64::MIN, f64::max) - all.fold(f64::MAX, f64::min)
        };
        span(|q| q.x).max(span(|q| q.y))
    };
    let balusters: Vec<_> = parts.iter().filter(|p| size(p) < 21.0).collect();
    assert_eq!(parts.len(), was + balusters.len());
    // Four in each half metre between posts, and as near to that as goes
    // between the ends and the posts nearest them.
    assert_eq!(balusters.len(), 4 * 4 + 4 * 3);
    assert!(
        balusters.iter().all(|b| b.high - b.low == 860.0),
        "up to the handrail"
    );
    let mut refused = |v: f64| {
        h.p.doc
            .transact("Bad", |t| {
                t.set_parameter(kind, BuiltIn::BalusterSpacing, Value::Length(v))
            })
            .is_err()
    };
    assert!(refused(10.0) && refused(-100.0) && !refused(0.0));
    h.edit(|t| t.set_parameter(kind, BuiltIn::BalusterSpacing, Value::Length(100.0)));
    // Its type says what it is made of.
    let oak = h.edit(|t| t.add_material("Oak"));
    let coat = h.p.doc.material(oak).unwrap().coat;
    h.edit(|t| t.set_parameter(kind, BuiltIn::RailMaterial, Value::Material(Some(oak))));
    let parts = &h.model.components()[&rail].prisms;
    assert!(
        parts
            .iter()
            .all(|p| (p.color, p.texture) == (coat.color, coat.texture))
    );
    let refused = h.p.doc.transact("Too many", |t| {
        t.set_parameter(kind, BuiltIn::LowerRails, Value::Integer(20))
    });
    assert!(refused.is_err());
    // Or panes of glass between the posts, which stay glass.
    let before = h.model.components()[&rail].prisms.len();
    h.edit(|t| t.set_parameter(kind, BuiltIn::GlassPanels, Value::YesNo(true)));
    let parts = &h.model.components()[&rail].prisms;
    let panes: Vec<_> = parts.iter().filter(|p| p.color == Color::GLASS).collect();
    // One between each two posts, as there are spaces between balusters.
    assert_eq!(panes.len(), parts.len() - before);
    assert!(panes.len() >= 4, "{}", panes.len());
    assert!(panes.iter().all(|p| p.high - p.low == 900.0 - 40.0 - 200.0));
    assert_eq!(h.p.value(kind, BuiltIn::GlassPanels), Value::YesNo(true));
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(
        again.parameter(kind, BuiltIn::GlassPanels).unwrap().value,
        Some(Value::YesNo(true))
    );
}

/// The highest that a railing goes near a place, above what is under it.
fn rail_top(h: &Tower, rail: ElementId, p: Point2) -> f64 {
    let over = h.parts(rail).iter().filter(|s| is_inside(&s.outline, p));
    over.map(|s| s.high + s.rise_at(p)).fold(f64::MIN, f64::max)
}

#[test]
fn railings_go_up_and_down_with_what_is_under_them() {
    let mut h = Tower::new();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let at = |x, y| Point2::new(x, y);
    let stair = h.stair(Category::Stairs, &dogleg());
    // Up the first run, round the landing, and down beside the second.
    let path = vec![at(-400.0, 0.0), at(-400.0, 3000.0)];
    let rail = h.edit(|t| t.create_railing(l1, path));
    assert_eq!(h.p.doc.hosts_under(rail), [stair]);
    h.edit(|t| t.host_railing(rail, Some(stair)));
    let rise = 3000.0 / 18.0;
    let close = |a: f64, b: f64| assert!((a - b).abs() < 8.0, "{a} {b}");
    // The line of the nosings starts a riser up, and the landing is at half way.
    close(
        rail_top(&h, rail, at(-400.0, 500.0)),
        rise + 1100.0 + (1500.0 - rise) * 500.0 / 2160.0,
    );
    close(rail_top(&h, rail, at(-400.0, 2700.0)), 1500.0 + 1100.0);
    // It follows when the stair does, and is left level without it.
    h.edit(|t| t.set_parameter(stair, BuiltIn::BaseOffset, Value::Length(200.0)));
    close(
        rail_top(&h, rail, at(-400.0, 2700.0)),
        200.0 + 1400.0 + 1100.0,
    );
    let both = [stair, rail].into();
    let copies = h.edit(|t| t.copy(&both, &Transform::translation(9000.0, 0.0)));
    let hosts = copies
        .iter()
        .filter_map(|id| h.p.doc.railing_host(*id).ok());
    let hosts: Vec<_> = hosts.flatten().collect();
    assert!(hosts.len() == 1 && hosts[0] != stair && copies.contains(&hosts[0]));
    h.edit(|t| t.delete(stair));
    assert_eq!(h.p.doc.railing_host(rail), Ok(None));
    assert_eq!(h.model.components()[&rail].extent(), (0.0, 1100.0));

    // A ramp has no nosings.
    let ramp = h.stair(Category::Ramps, &[line(20_000.0, 0.0, 56_000.0, 0.0)]);
    let beside = h.edit(|t| {
        let made = t.create_railing(l1, vec![at(20_000.0, 450.0), at(56_000.0, 450.0)])?;
        t.host_railing(made, Some(ramp))?;
        Ok(made)
    });
    close(rail_top(&h, beside, at(38_000.0, 450.0)), 1500.0 + 1100.0);

    // A floor is as high at its edge as on it, whatever the level.
    let kind = h.p.doc.types_in(Category::Floors)[0];
    let corners = [(0.0, 20e3), (5e3, 20e3), (5e3, 25e3), (0.0, 25e3)];
    let outline = Boundary {
        loops: vec![corners.map(|(x, y)| at(x, y)).to_vec()],
        slopes: vec![],
        bulges: vec![],
        profile: None,
    };
    let floor = h.edit(|t| t.create_slab(kind, l2, -250.0, outline));
    let edge = h.edit(|t| t.create_railing(l1, vec![at(0.0, 20e3), at(5e3, 20e3)]));
    assert_eq!(h.p.doc.hosts_under(edge), [floor]);
    h.edit(|t| t.host_railing(edge, Some(floor)));
    let (low, high) = h.model.components()[&edge].extent();
    assert!(
        (low - 2750.0).abs() < 1e-6 && (high - 3850.0).abs() < 1e-6,
        "{low} {high}"
    );

    // Ground goes up and down as it likes.
    let ground = h.edit(|t| {
        let corners = [(0.0, 40e3), (20e3, 40e3), (20e3, 60e3), (0.0, 60e3)];
        let corners = corners.map(|(x, y)| at(x, y)).to_vec();
        let spots = vec![
            (at(0.0, 50e3), 0.0),
            (at(10e3, 50e3), 2000.0),
            (at(20e3, 50e3), 500.0),
        ];
        t.create_terrain(l1, corners, spots)
    });
    let over = h.edit(|t| {
        let made = t.create_railing(l1, vec![at(2e3, 50e3), at(18e3, 50e3)])?;
        t.host_railing(made, Some(ground))?;
        Ok(made)
    });
    let height = |x| h.p.doc.ground_at(ground, at(x, 50e3)).unwrap();
    assert!(height(10e3) > height(4e3) + 500.0 && height(10e3) > height(17e3) + 500.0);
    for x in [4e3, 9e3, 12e3, 17e3] {
        let z = height(x);
        close(rail_top(&h, over, at(x, 50e3)), z + 1100.0);
    }
    let wall = h.p.wall_to_l2();
    let refused = h.p.doc.transact("On", |t| t.host_railing(over, Some(wall)));
    assert!(refused.is_err());
}

#[test]
fn railings_wind_up_a_spiral() {
    let mut h = Tower::new();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let kind = h.p.doc.types_in(Category::Stairs)[0];
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let ends = [Point2::new(2000.0, 0.0), Point2::new(0.0, 0.0)];
    let stair = h.edit(|t| t.create_spiral_stair(kind, l1, top, 900.0, ends, false));
    let round = (0..=4).map(|i| {
        let (sin, cos) = (f64::from(i) * 0.3 + 0.1).sin_cos();
        Point2::new(cos * 2000.0, sin * 2000.0)
    });
    let path: Vec<_> = round.collect();
    let rail = h.edit(|t| {
        let made = t.create_railing(l1, path.clone())?;
        t.host_railing(made, Some(stair))?;
        Ok(made)
    });
    let tops = path.windows(2).map(|p| {
        let line = Line2::new(p[0], p[1]);
        rail_top(&h, rail, line.at(line.length() * 0.45))
    });
    let tops: Vec<_> = tops.collect();
    assert!(tops.windows(2).all(|t| t[1] - t[0] > 200.0), "{tops:?}");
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
    // Its frame is of what its type says.
    let bronze = h.edit(|t| t.add_material("Bronze"));
    let coat = h.p.doc.material(bronze).unwrap().coat;
    let framed = |h: &Tower| {
        h.parts(wall)
            .iter()
            .filter(|p| p.color == coat.color)
            .count()
    };
    assert_eq!(framed(&h), 0);
    h.edit(|t| t.set_parameter(kind, BuiltIn::FrameMaterial, Value::Material(Some(bronze))));
    assert!(framed(&h) > 6, "{}", framed(&h));
    assert!(
        h.parts(wall)
            .iter()
            .filter(|p| p.color == coat.color)
            .all(|p| p.texture == coat.texture)
    );
    assert_eq!(glass(&h), 6 * 2, "the glass stays as it is");
    // Panels go round a hole, less a sliver at each side.
    let l1 = h.p.l1;
    h.edit(|t| t.create_wall_opening(wall, l1, 500.0, 0.0, [900.0, 2100.0]));
    assert_eq!(glass(&h), 5 * 2 + 1);
    let thin = Value::Length(40.0);
    assert!(h.p.set(kind, BuiltIn::PanelWidth, thin).is_err());
    h.edit(|t| t.set_curtain_grid(kind, None));
    assert!(h.model.components().is_empty());
}

#[test]
fn curtain_walls_are_changed_by_hand() {
    let mut h = Tower::new();
    let grid = CurtainGrid {
        width: 1500.0,
        height: 1500.0,
        mullion: 50.0,
    };
    let mut placement = h.p.placement(WallExtent::Up(3000.0));
    placement.line = line(0.0, 0.0, 6000.0, 0.0);
    let wall = h.edit(|t| {
        let kind = t.duplicate_type(t.default_wall_type(), "Curtain")?;
        t.set_curtain_grid(kind, Some(grid))?;
        placement.wall_type = kind;
        t.create_wall(&placement)
    });
    // Where what is of some colour is, along the wall and up.
    let of = |h: &Tower, wall, glass: bool| {
        let parts = h.parts(wall).iter();
        let parts = parts.filter(|p| (p.color == Color::GLASS) == glass);
        let mut all: Vec<_> = parts
            .map(|p| {
                let x = p.outline.iter().map(|p| p.x);
                let (a, b) = (
                    x.clone().fold(f64::MAX, f64::min),
                    x.fold(f64::MIN, f64::max),
                );
                [a, b, p.low, p.high].map(|v| v.round() as i32)
            })
            .collect();
        all.sort();
        all
    };
    let at = |x, y| Point2::new(x, y);
    assert_eq!(of(&h, wall, true).len(), 8);
    assert!(!h.p.doc.has_own_grid(wall));
    let (up, flat) = (Way::Upright, Way::Level);
    h.edit(|t| t.edit_glazing(wall, |g, size| g.slide(size, up, 1500.0, 1000.0)));
    assert!(h.p.doc.has_own_grid(wall));
    let panes = of(&h, wall, true);
    assert_eq!(panes[0], [25, 975, 50, 1475]);
    assert_eq!(panes[2], [1025, 2975, 50, 1475]);
    // Too near another, or over the edge.
    for to in [2950.0, 50.0, 4000.0, f64::NAN] {
        let close =
            |t: &mut Transaction<'_>| t.edit_glazing(wall, |g, size| g.slide(size, up, 1000.0, to));
        assert!(h.p.doc.transact("Slide", close).is_err());
    }
    // Part of a line, below the level one only.
    h.edit(|t| t.edit_glazing(wall, |g, size| g.add(size, up, 500.0, Some(700.0))));
    let panes = of(&h, wall, true);
    assert_eq!(panes.len(), 9);
    assert!(panes.contains(&[25, 475, 50, 1475]) && panes.contains(&[25, 975, 1525, 2950]));
    // Two panels made one, and then not glass.
    h.edit(|t| {
        t.edit_glazing(wall, |g, size| {
            g.set_bar(size, (flat, 1500.0), Some(2000.0), Bar::Gone)
        })
    });
    assert!(of(&h, wall, true).contains(&[1025, 2975, 50, 2950]));
    h.edit(|t| {
        t.edit_glazing(wall, |g, size| {
            g.set_panel(size, at(2000.0, 2500.0), Panel::Solid)
        })
    });
    assert!(of(&h, wall, false).contains(&[1025, 2975, 50, 2950]));
    // They stay so when a line beside them moves.
    h.edit(|t| t.edit_glazing(wall, |g, size| g.slide(size, up, 3000.0, 2000.0)));
    assert!(of(&h, wall, false).contains(&[1025, 1975, 50, 2950]));
    let glazing = h.p.doc.glazing(wall).unwrap();
    let found = glazing
        .panel_at(at(6000.0, 3000.0), at(1100.0, 100.0))
        .unwrap();
    assert_eq!((found.0, found.1.len()), (Panel::Solid, 2));
    // No mullion, so that panes nearly touch.
    h.edit(|t| {
        t.edit_glazing(wall, |g, size| {
            g.set_bar(size, (up, 4500.0), None, Bar::Joint)
        })
    });
    assert!(of(&h, wall, true).contains(&[2025, 4495, 50, 1475]));
    h.edit(|t| {
        t.edit_glazing(wall, |g, _| {
            g.fill_bars();
            Ok(())
        })
    });
    assert!(of(&h, wall, true).contains(&[2025, 4475, 50, 1475]));
    // The edges have mullions too, which can come off, as where two meet.
    let first = |h: &Tower| of(h, wall, true)[0];
    let frames = |h: &Tower| of(h, wall, false).len();
    let (was, count) = (first(&h), frames(&h));
    assert_eq!([was[0], was[2]], [25, 50]);
    h.edit(|t| {
        t.edit_glazing(wall, |g, _| {
            g.set_bare(Rim::Start, true);
            g.set_bare(Rim::Foot, true);
            Ok(())
        })
    });
    assert_eq!([first(&h)[0], first(&h)[2]], [5, 5]);
    assert!(frames(&h) < count);
    assert!(h.p.doc.glazing(wall).unwrap().is_bare(Rim::Start));
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert!(again.glazing(wall).unwrap().is_bare(Rim::Foot));
    assert_eq!(
        Glazing::nearest_rim(Point2::new(6000.0, 3000.0), at(5990.0, 1500.0)).0,
        Rim::End
    );
    h.edit(|t| {
        t.edit_glazing(wall, |g, _| {
            g.set_bare(Rim::Start, false);
            g.set_bare(Rim::Foot, false);
            Ok(())
        })
    });
    assert_eq!((first(&h), frames(&h)), (was, count));

    // It stays where it is as the wall grows at its start, and is split.
    let before = of(&h, wall, true);
    h.edit(|t| t.set_wall_line(wall, line(-400.0, 0.0, 6000.0, 0.0)));
    assert!(before[2..].iter().all(|p| of(&h, wall, true).contains(p)));
    let rest = h.edit(|t| t.split_wall(wall, at(3000.0, 0.0)));
    assert!(of(&h, wall, true).contains(&[2025, 2975, 50, 1475]));
    assert!(of(&h, rest, true).contains(&[4525, 5975, 50, 1475]));
    h.edit(|t| t.reset_glazing(wall));
    assert!(!h.p.doc.has_own_grid(wall));
    let plain = h.p.wall_to_l2();
    let none = |t: &mut Transaction<'_>| t.edit_glazing(plain, |g, _| g.remove(up, 10.0));
    assert!(h.p.doc.transact("None", none).is_err());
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
    // Too far apart to turn back, and neither beside the other nor round a corner.
    let apart = [runs[0], line(2100.0, 1620.0, 2100.0, 0.0)];
    let slanted = [runs[0], line(1200.0, 1620.0, 1900.0, 0.0)];
    for runs in [apart, slanted] {
        let back = h.stair(Category::Stairs, &runs);
        let before = h.p.value(back, BuiltIn::RiserCount);
        h.edit(|t| t.set_parameter(back, BuiltIn::HasWinders, Value::YesNo(true)));
        assert_eq!(h.p.value(back, BuiltIn::RiserCount), before);
    }
}

#[test]
fn winders_turn_right_back() {
    let area = |l: &[Point2]| {
        let pairs = l.iter().zip(l.iter().cycle().skip(1));
        pairs.map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f64>() / 2.0
    };
    let mut h = Tower::new();
    h.edit(|t| t.add_stair_types());
    let run = dogleg();
    let mirrored = run.map(|r| line(-r.start.x, r.start.y, -r.end.x, r.end.y));
    for (runs, side) in [(run, 1.0), (mirrored, -1.0)] {
        let stair = h.stair(Category::Stairs, &runs);
        h.edit(|t| t.set_parameter(stair, BuiltIn::HasRailings, Value::YesNo(false)));
        let landing = area(&h.parts(stair)[8].outline);
        h.edit(|t| t.set_parameter(stair, BuiltIn::HasWinders, Value::YesNo(true)));
        // Six steps in place of the landing.
        assert_eq!(h.p.value(stair, BuiltIn::RiserCount), Value::Integer(23));
        let parts = h.parts(stair);
        assert_eq!(parts.len(), 8 + 6 + 8);
        let rise = 3000.0 / 23.0;
        for (i, part) in parts.iter().enumerate() {
            assert!((part.high - rise * (i + 1) as f64).abs() < 1e-6);
        }
        let steps = &parts[8..14];
        let sum: f64 = steps.iter().map(|p| area(&p.outline)).sum();
        assert!((sum - landing).abs() < 1.0, "{sum} is not {landing}");
        // All of them reach the middle of the gap, and are the same both ways.
        for (a, b) in steps.iter().zip(steps.iter().rev()) {
            let mut off = a
                .outline
                .iter()
                .map(|p| (p.x - 600.0 * side).hypot(p.y - 2160.0));
            assert!(area(&a.outline) > 0.0 && off.any(|o| o < 1e-6));
            assert!((area(&a.outline) - area(&b.outline)).abs() < 1.0);
        }
        // The line up the stair goes round with them.
        let symbol = &h.model.components()[&stair].symbol;
        assert!(
            symbol
                .iter()
                .any(|l| (l.start.y - 2660.0).abs() < 1e-6 && (l.end.y - 2660.0).abs() < 1e-6)
        );
    }
    // On strings, three more go round the outside, from one run to the next.
    let strings = h.p.doc.types_in(Category::Stairs)[1];
    let (l1, l2) = (h.p.l1, h.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let stair = h.edit(|t| t.create_stair(strings, l1, top, 1000.0, run.to_vec()));
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasRailings, Value::YesNo(false)));
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasWinders, Value::YesNo(true)));
    let parts = h.parts(stair);
    assert!(lowest(parts).abs() < 1e-6);
    assert!(parts.iter().all(|p| p.high > p.low && p.outline.len() > 2));
    let around = parts.iter().filter(|p| {
        let (low, high) = p
            .outline
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.y), b.max(q.y)));
        p.tilt != (0.0, 0.0) && (low + high) / 2.0 > 2160.0
    });
    assert_eq!(around.count(), 3);
}

#[test]
fn rails_of_stairs_go_on_over_landings() {
    let at = Point2::new;
    let near = |a: f64, b: f64| assert!((a - b).abs() < 3.0, "{a} is not {b}");
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let riser = 3000.0 / 18.0;
    let level = 1500.0 + 900.0;
    // Out along the landing, across the back of it, and in again.
    for p in [
        at(-460.0, 2160.0 + 500.0),
        at(400.0, 2160.0 + 960.0),
        at(1660.0, 2160.0 + 500.0),
        at(1660.0, 2160.0 + 271.0),
    ] {
        near(rail_top(&h, stair, p), level);
    }
    // Then up at the slope of the stair, before its first step.
    near(
        rail_top(&h, stair, at(1660.0, 2160.0 + 135.0)),
        level + riser / 2.0,
    );
    // Straight across on the inside.
    near(rail_top(&h, stair, at(600.0, 2160.0)), level + riser / 2.0);

    // Round a corner with steps in it they climb, and a ramp's stay level.
    let bend = [
        line(0.0, 10e3, 0.0, 12_160.0),
        line(500.0, 12_660.0, 2660.0, 12_660.0),
    ];
    let wound = h.stair(Category::Stairs, &bend);
    h.edit(|t| t.set_parameter(wound, BuiltIn::HasWinders, Value::YesNo(true)));
    let corner = rail_top(&h, wound, at(-460.0, 13_120.0));
    let (before, after) = (
        rail_top(&h, wound, at(-460.0, 12_500.0)),
        rail_top(&h, wound, at(200.0, 13_120.0)),
    );
    assert!(before + 50.0 < corner && corner + 50.0 < after);
    let ramp = [
        line(20e3, 0.0, 38e3, 0.0),
        line(38_500.0, 500.0, 38_500.0, 18_500.0),
    ];
    let ramp = h.stair(Category::Ramps, &ramp);
    near(rail_top(&h, ramp, at(38_960.0, -460.0)), level);
}

#[test]
fn rails_meet_at_corners() {
    let at = Point2::new;
    let mut h = Tower::new();
    let l1 = h.p.l1;
    let path = [(0.0, 0.0), (3e3, 0.0), (3e3, 2e3), (0.0, 2e3), (0.0, 0.0)];
    let path: Vec<_> = path.into_iter().map(|(x, y)| at(x, y)).collect();
    let rail = h.edit(|t| t.create_railing(l1, path));
    // Right out to the corner of each, where square ends would leave a notch.
    for p in [
        at(-23.0, -15.0),
        at(3023.0, -15.0),
        at(3023.0, 2015.0),
        at(-23.0, 2015.0),
    ] {
        assert_eq!(rail_top(&h, rail, p), 1100.0);
    }
    // One post at each corner, two more along the long sides and one along the
    // others, with two rails for each side.
    assert_eq!(h.parts(rail).len(), 4 + 6 + 8);
}

/// The volume of something under its sloping top, as far as a check needs it.
fn lowest(parts: &[Prism]) -> f64 {
    parts.iter().map(|p| p.extent().0).fold(f64::MAX, f64::min)
}

#[test]
fn stairs_are_made_of_treads_on_strings_and_beams() {
    let mut h = Tower::new();
    h.edit(|t| t.add_stair_types());
    h.edit(|t| t.add_stair_types());
    let types = h.p.doc.types_in(Category::Stairs);
    assert_eq!(types.len(), 3, "once each");
    let [solid, timber, open] = types[..] else {
        unreachable!()
    };
    let kind = |h: &Tower, id| {
        h.p.doc
            .parameter(id, BuiltIn::StairSupport)
            .unwrap()
            .value
            .unwrap()
    };
    assert_eq!(kind(&h, solid), Value::Choice("Solid".into()));
    assert_eq!(
        kind(&h, timber),
        Value::Choice("Strings at the Sides".into())
    );

    let stair = h.stair(Category::Stairs, &dogleg());
    let set = |h: &mut Tower, id: ElementId, b: BuiltIn, value: Value| {
        h.edit(|t| t.set_parameter(id, b, value));
    };
    set(&mut h, stair, BuiltIn::HasRailings, Value::YesNo(false));
    let rise = 3000.0 / 18.0;
    // Tops of the treads, whatever holds them up.
    let treads = |h: &Tower, thick: f64| {
        let parts = h.parts(stair).iter();
        let flat = parts.filter(|p| p.in_plan && (p.high - p.low - thick).abs() < 1e-6);
        let mut tops: Vec<_> = flat.map(|p| (p.high / rise).round() as u32).collect();
        tops.sort();
        tops
    };
    h.edit(|t| t.change_type(stair, timber));
    let all: Vec<u32> = (1..18).collect();
    assert_eq!(treads(&h, 32.0), all);
    let boards = |h: &Tower| {
        let is_board = |p: &&Prism| {
            let high = p.high + 32.0;
            !p.in_plan && ((high / rise).round() * rise - high).abs() < 1e-6
        };
        h.parts(stair).iter().filter(is_board).count()
    };
    assert!(boards(&h) >= 18);
    // Nothing goes through the floor, and strings stand over the nosings.
    assert!(lowest(h.parts(stair)).abs() < 1e-6);
    let strings: Vec<_> = h
        .parts(stair)
        .iter()
        .filter(|p| p.tilt != (0.0, 0.0))
        .collect();
    assert_eq!(strings.len(), 4);
    let top = strings.iter().map(|p| p.extent().1).fold(0.0, f64::max);
    assert!((top - 3040.0).abs() < 1.0, "{top}");

    // Open ones have nothing between the treads.
    h.edit(|t| t.change_type(stair, open));
    assert_eq!(treads(&h, 32.0), all);
    assert!(lowest(h.parts(stair)).abs() < 1e-6);
    let beams = h.parts(stair).iter().filter(|p| p.tilt != (0.0, 0.0));
    assert!(beams.clone().all(|p| !p.in_plan) && beams.count() == 4);
    let one = Value::Choice("One Beam Underneath".into());
    set(&mut h, open, BuiltIn::StairSupport, one);
    let beams = h.parts(stair).iter().filter(|p| p.tilt != (0.0, 0.0));
    assert_eq!(beams.count(), 2);
    let wrong = h.p.doc.transact("Wrong", |t| {
        t.set_parameter(open, BuiltIn::StairSupport, Value::Choice("String".into()))
    });
    assert!(wrong.is_err());
    let flat = h.p.doc.transact("Wrong", |t| {
        t.set_parameter(open, BuiltIn::TreadThickness, Value::Length(0.0))
    });
    assert!(flat.is_err());
}

#[test]
fn materials_of_stairs_are_seen_and_can_be_deleted() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let solid = h.p.doc.types_in(Category::Stairs)[0];
    let was = h.parts(stair)[0].color;
    let stone = h.edit(|t| t.add_material("Slate"));
    h.edit(|t| t.set_parameter(solid, BuiltIn::TreadMaterial, Value::Material(Some(stone))));
    let slate = h.p.doc.material(stone).unwrap().coat.color;
    assert_eq!(h.parts(stair)[0].color, slate);
    assert_ne!(was, slate);
    h.edit(|t| t.delete(stone));
    assert_eq!(h.parts(stair)[0].color, was);
}

#[test]
fn winders_and_spirals_have_strings() {
    let mut h = Tower::new();
    h.edit(|t| t.add_stair_types());
    let types = h.p.doc.types_in(Category::Stairs);
    let (l1, l2) = (h.p.l1, h.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let bend = [
        line(0.0, 0.0, 2160.0, 0.0),
        line(2660.0, 500.0, 2660.0, 2660.0),
    ];
    for kind in &types[1..] {
        let wound = h.edit(|t| t.create_stair(*kind, l1, top, 1000.0, bend.to_vec()));
        h.edit(|t| t.set_parameter(wound, BuiltIn::HasWinders, Value::YesNo(true)));
        let parts = h.parts(wound);
        assert!(lowest(parts).abs() < 1e-6);
        // Two round the outside, besides two to each run.
        let sloping = parts
            .iter()
            .filter(|p| p.tilt != (0.0, 0.0) && p.texture != Texture::Metal);
        assert!(sloping.count() >= if *kind == types[1] { 6 } else { 0 });
        let sound = |p: &Prism| p.high > p.low && p.outline.len() > 2;
        assert!(parts.iter().all(sound));
        for radius in [700.0, 2000.0] {
            let ends = [(0.0, 0.0), (radius, 0.0)].map(|(x, y)| Point2::new(x, y));
            let round = h.edit(|t| t.create_spiral_stair(*kind, l1, top, 900.0, ends, true));
            let parts = h.parts(round);
            assert!(lowest(parts).abs() < 1e-6 && parts.iter().all(sound));
        }
    }
}

/// The landing of `dogleg`, deeper on one side, and round at the other.
fn odd_landing() -> Boundary {
    let at = |on: f64, over: f64| Point2::new(over, 2160.0 + on);
    Boundary {
        bulges: vec![vec![0.0, 0.0, 0.0, 0.3, 0.0]],
        ..vec![vec![
            at(0.0, -500.0),
            at(0.0, 1700.0),
            at(1000.0, 1700.0),
            at(1800.0, 300.0),
            at(1000.0, -500.0),
        ]]
        .into()
    }
}

#[test]
fn landings_are_given_other_outlines() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let usual = h.p.doc.stair_landings(stair).unwrap();
    assert_eq!((usual.loops.len(), usual.bulges.len()), (1, 0));
    let was = h.parts(stair).to_vec();
    // Those it has already change nothing.
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasRailings, Value::YesNo(false)));
    let bare = h.parts(stair).to_vec();
    h.edit(|t| t.set_stair_landings(stair, Some(usual)));
    assert_eq!(h.parts(stair), bare);
    h.edit(|t| t.set_parameter(stair, BuiltIn::HasRailings, Value::YesNo(true)));

    let odd = odd_landing();
    h.edit(|t| t.set_stair_landings(stair, Some(odd.clone())));
    assert_eq!(h.p.doc.stair_landings(stair), Ok(odd.clone()));
    let widest = |h: &Tower| {
        let parts = h.parts(stair).iter();
        parts.map(|p| p.outline.len()).max().unwrap()
    };
    assert!(widest(&h) > 8, "its curve");
    // Every rail is over the stair or its landing.
    let parts = h.parts(stair);
    let solid: Vec<_> = parts
        .iter()
        .filter(|p| p.texture == Texture::Concrete)
        .collect();
    let rails = parts.iter().filter(|p| p.texture == Texture::Metal);
    for rail in rails.clone() {
        let over = |p: &Point2| solid.iter().any(|s| is_inside(&s.outline, *p));
        let middle = rail.outline.iter().fold((0.0, 0.0), |m, p| {
            let count = rail.outline.len() as f64;
            (m.0 + p.x / count, m.1 + p.y / count)
        });
        assert!(over(&Point2::new(middle.0, middle.1)), "{:?}", rail.outline);
    }
    assert!(rails.count() > 20);

    // It goes with the stair, turned, flipped and mirrored.
    h.edit(|t| t.flip_stair(stair));
    assert_eq!(h.p.doc.stair_landings(stair), Ok(odd.clone()));
    let over = Transform::mirror(line(0.0, 0.0, 0.0, 1000.0)).unwrap();
    let it = BTreeSet::from([stair]);
    h.edit(|t| t.transform(&it, &over));
    let turned = h.p.doc.stair_landings(stair).unwrap();
    assert_eq!(turned.bulges[0][3], -0.3);
    h.edit(|t| t.transform(&it, &over));

    // It has to reach both runs, and there has to be one for each.
    let mut wrong = |to: Boundary| {
        let doc = &mut h.p.doc;
        let tried = doc.transact("Wrong", |t| t.set_stair_landings(stair, Some(to)));
        assert!(tried.is_err());
    };
    let far = vec![vec![
        Point2::new(50_000.0, 0.0),
        Point2::new(51_000.0, 0.0),
        Point2::new(51_000.0, 1000.0),
    ]];
    wrong(far.into());
    wrong([odd.loops.clone(), odd.loops.clone()].concat().into());
    h.edit(|t| t.set_stair_landings(stair, None));
    h.edit(|t| t.flip_stair(stair));
    assert!(h.parts(stair) == was);
    assert!(!h.p.doc.has_sketched_landings(stair));
}

#[test]
fn runs_are_given_sides_that_are_not_straight() {
    let mut h = Tower::new();
    h.edit(|t| t.add_stair_types());
    let stair = h.stair(Category::Stairs, &dogleg());
    let was = h.parts(stair).to_vec();
    let usual = h.p.doc.stair_run(stair, 0).unwrap();
    h.edit(|t| t.set_stair_run(stair, 0, usual));
    assert!(h.parts(stair) == was && !h.p.doc.has_sketched_runs(stair));

    // Flared to the left at its foot, then in a step, and curved to the right.
    let at = |x: f64, y: f64| Point2::new(x, y);
    let flared = Boundary {
        bulges: vec![vec![0.0, 0.2, 0.0, 0.0, 0.0, 0.0]],
        ..vec![vec![
            at(-900.0, 0.0),
            at(500.0, 0.0),
            at(500.0, 2160.0),
            at(-500.0, 2160.0),
            at(-500.0, 1000.0),
            at(-700.0, 1000.0),
        ]]
        .into()
    };
    let risers = |h: &Tower| {
        let found = h.p.doc.parameter(stair, BuiltIn::RiserCount);
        found.unwrap().value.unwrap()
    };
    let before = risers(&h);
    h.edit(|t| t.set_stair_run(stair, 0, flared.clone()));
    assert_eq!(h.p.doc.stair_run(stair, 0), Ok(flared.clone()));
    assert_eq!(risers(&h), before);
    let area = |p: &Prism| {
        let next = p.outline.iter().cycle().skip(1);
        let twice: f64 = p
            .outline
            .iter()
            .zip(next)
            .map(|(a, b)| a.x * b.y - a.y * b.x)
            .sum();
        twice / 2.0
    };
    let lowest_tread = &h.parts(stair)[0];
    assert!(
        area(lowest_tread) > 1380.0 * 270.0,
        "{}",
        area(lowest_tread)
    );
    for kind in h.p.doc.types_in(Category::Stairs) {
        h.edit(|t| t.change_type(stair, kind));
        let parts = h.parts(stair);
        assert!(lowest(parts) >= -1e-6);
        assert!(parts.iter().all(|p| area(p) > 1.0 && p.high > p.low));
        let x = |p: &Prism| p.outline.iter().map(|p| p.x).fold(f64::MAX, f64::min);
        let edge = parts.iter().map(x).fold(f64::MAX, f64::min);
        assert!((edge + 900.0).abs() < 60.0, "{edge}");
    }
    h.edit(|t| t.flip_stair(stair));
    assert_eq!(h.p.doc.stair_run(stair, 1), Ok(flared.clone()));
    h.edit(|t| t.flip_stair(stair));

    // Longer, so it has more treads, and reaches a landing further on.
    let longer = vec![vec![
        at(-500.0, -540.0),
        at(500.0, -540.0),
        at(500.0, 2160.0),
        at(-500.0, 2160.0),
    ]];
    h.edit(|t| t.set_stair_run(stair, 0, longer.into()));
    assert!(!h.p.doc.has_sketched_runs(stair));
    assert_eq!(
        (before, risers(&h)),
        (Value::Integer(18), Value::Integer(20))
    );

    for wrong in [
        // Slanting at its foot, going back on itself, and all to one side.
        vec![
            at(-500.0, 0.0),
            at(500.0, 200.0),
            at(500.0, 2160.0),
            at(-500.0, 2160.0),
        ],
        vec![
            at(-500.0, 0.0),
            at(500.0, 0.0),
            at(500.0, 2160.0),
            at(-500.0, 2160.0),
            at(-600.0, 800.0),
            at(-400.0, 1200.0),
        ],
        vec![
            at(100.0, 0.0),
            at(500.0, 0.0),
            at(500.0, 2160.0),
            at(100.0, 2160.0),
        ],
    ] {
        let doc = &mut h.p.doc;
        let tried = doc.transact("Wrong", |t| t.set_stair_run(stair, 0, vec![wrong].into()));
        assert!(tried.is_err());
    }
    let ramp = h.stair(Category::Ramps, &[line(9000.0, 0.0, 9000.0, 6000.0)]);
    let wide = vec![
        at(8000.0, 0.0),
        at(10_000.0, 0.0),
        at(9500.0, 6000.0),
        at(8500.0, 6000.0),
    ];
    h.edit(|t| t.set_stair_run(ramp, 0, vec![wide].into()));
    assert!((area(&h.parts(ramp)[0]) - 9e6).abs() < 1.0);
    h.edit(|t| t.straighten_stair_runs(ramp));
    assert!((area(&h.parts(ramp)[0]) - 6e6).abs() < 1.0);
}

#[test]
fn curtain_panels_can_be_like_a_wall_type() {
    let mut p = project();
    let at = Point2::new;
    let (plain, curtain, wall) = p
        .doc
        .transact("Curtain", |t| {
            let plain = t.duplicate_type(t.default_wall_type(), "Infill")?;
            let curtain = t.duplicate_type(plain, "Curtain")?;
            let grid = CurtainGrid {
                width: 1000.0,
                height: 3000.0,
                mullion: 50.0,
            };
            t.set_curtain_grid(curtain, Some(grid))?;
            let line = Line2::new(at(0.0, 0.0), at(4000.0, 0.0));
            let placed = WallPlacement::new(curtain, p.l1, line, WallExtent::Up(3000.0));
            let wall = t.create_wall(&placed)?;
            t.edit_glazing(wall, |g, size| {
                g.set_panel(size, at(500.0, 1500.0), Panel::Wall(plain))
            })?;
            Ok((plain, curtain, wall))
        })
        .unwrap();
    let mut model = BuildingModel::new(&p.doc);
    // How deep the deepest part that is neither steel nor glass is.
    let depth = |model: &BuildingModel| {
        let panels = model.components()[&wall].prisms.iter();
        let deep = panels.map(|p| {
            let ys = || p.outline.iter().map(|q| q.y);
            ys().fold(f64::MIN, f64::max) - ys().fold(f64::MAX, f64::min)
        });
        deep.fold(0.0, f64::max)
    };
    let usual = p.doc.structure(plain).unwrap().width();
    assert!((depth(&model) - usual).abs() < 1e-6);
    // It follows its type, even one thicker than the wall it is in.
    let layer = Layer::new(LayerFunction::Structure, usual * 2.0);
    let thick = WallStructure::new(vec![], vec![layer], vec![]).unwrap();
    p.doc
        .transact("Thicker", |t| t.set_structure(plain, thick))
        .unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert!((depth(&model) - usual * 2.0).abs() < 1e-6);
    // It cannot be a curtain wall, and goes back to glass without its type.
    let bad = p.doc.transact("Itself", |t| {
        t.edit_glazing(wall, |g, size| {
            g.set_panel(size, at(1500.0, 1500.0), Panel::Wall(curtain))
        })
    });
    assert!(bad.is_err());
    Document::from_file(&p.doc.to_file()).unwrap();
    p.doc.transact("Delete", |t| t.delete(plain)).unwrap();
    assert!(p.doc.glazing(wall).unwrap().panels().is_empty());
}

#[test]
fn steps_are_numbered_going_up() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let (view, l1) = (h.p.doc.views()[0].0, h.p.l1);
    // To the right of the first run, going up.
    let draft = h.p.doc.steps_under(l1, Point2::new(300.0, 500.0)).unwrap();
    assert!(
        h.p.doc
            .steps_under(l1, Point2::new(3000.0, 500.0))
            .is_none()
    );
    let id = h.edit(|t| t.create_draft(view, draft));
    let numbers = |h: &Tower| {
        let draft = h.p.doc.draft(id)?;
        Some(h.p.doc.drawn(view, draft, Some(&h.model))?.numbers)
    };
    // As far up as the plan shows it.
    let shown: Vec<_> = numbers(&h).unwrap().into_iter().map(|n| n.1).collect();
    assert_eq!(shown, ["1", "2", "3", "4", "5", "6", "7", "8"]);
    let everything = ViewSettings {
        cut_height: Some(3000.0),
        ..ViewSettings::default()
    };
    h.edit(|t| t.set_view_settings(view, everything.clone()));
    let all = numbers(&h).unwrap();
    // Sixteen treads, and a landing between that is not numbered.
    assert_eq!(all.len(), 16);
    let near = |p: Point2, x: f64, y: f64| Line2::new(p, Point2::new(x, y)).length() < 1e-6;
    assert!(near(all[0].0, 300.0, 135.0) && all[0].1 == "1");
    assert!(all[7].0.y < 2160.0 && all[7].1 == "8");
    assert!(all[8].0.x > 600.0 && all[8].1 == "9");
    // Still to the right, which is the other way about coming back.
    assert!(near(all[15].0, 900.0, 135.0) && all[15].1 == "16");

    let set = |h: &mut Tower, what, value| h.edit(|t| t.set_parameter(id, what, value));
    set(&mut h, BuiltIn::NumberRisers, Value::YesNo(true));
    set(&mut h, BuiltIn::FirstNumber, Value::Integer(19));
    let all = numbers(&h).unwrap();
    assert_eq!((all.len(), &*all[0].1, &*all[17].1), (18, "19", "36"));
    assert!(near(all[0].0, 300.0, 0.0) && near(all[17].0, 900.0, 0.0));
    let below = h.p.doc.transact("No", |t| {
        t.set_parameter(id, BuiltIn::FirstNumber, Value::Integer(-1))
    });
    assert!(below.is_err());

    // There are as many as there are steps, round corners too.
    for risers in [true, false] {
        for on in [false, true] {
            set(&mut h, BuiltIn::NumberRisers, Value::YesNo(risers));
            h.edit(|t| t.set_parameter(stair, BuiltIn::HasWinders, Value::YesNo(on)));
            let count = h.p.doc.parameter(stair, BuiltIn::RiserCount).unwrap().value;
            let Some(Value::Integer(count)) = count else {
                panic!("{count:?}");
            };
            // Less the landing, where there is one.
            let landings = usize::from(!risers && !on);
            let treads = count as usize - usize::from(!risers) - landings;
            assert_eq!(numbers(&h).unwrap().len(), treads);
        }
    }
    // The plan above has the storey that starts there, if it goes on.
    let (l2, l3) = (h.p.l2, h.edit(|t| t.create_level(None, 6000.0)));
    h.edit(|t| t.set_view_settings(view, ViewSettings::default()));
    let on_l2 = |h: &Tower| {
        let range = [2400.0, 4200.0];
        let all = h.p.doc.step_numbers(stair, (0.0, false, 1), range);
        all.into_iter().map(|n| n.1).collect::<Vec<_>>()
    };
    // Those just under the floor.
    assert_eq!(on_l2(&h).last().map(String::as_str), Some("22"));
    assert!(on_l2(&h).len() < 8);
    // Up from the storey that it starts in, and down from where it ends.
    let views = h.p.doc.views();
    let above = views.iter().find(|v| v.1.level() == l2).unwrap().0;
    let way = Draft::Way {
        of: stair,
        at: Point2::new(300.0, 500.0),
    };
    let says = |h: &Tower, view| h.p.doc.drawn(view, &way, None).unwrap().label.unwrap().1;
    assert_eq!((&*says(&h, view), &*says(&h, above)), ("UP", "DN"));
    h.edit(|t| t.continue_stair(stair, Some(l3)));
    assert_eq!(says(&h, above), "UP");
    assert_eq!(on_l2(&h)[0], "1");
    assert!(h.p.doc.steps_under(l2, Point2::new(300.0, 500.0)).is_some());
    h.edit(|t| t.delete(stair));
    assert!(h.p.doc.draft(id).is_none());
}

#[test]
fn steps_of_spirals_are_numbered_round_them() {
    let mut h = Tower::new();
    let kind = h.p.doc.types_in(Category::Stairs)[0];
    let (l1, l2) = (h.p.l1, h.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let ends = [Point2::new(1500.0, 0.0), Point2::new(0.0, 0.0)];
    let stair = h.edit(|t| t.create_spiral_stair(kind, l1, top, 1000.0, ends, false));
    // Near the outside, which is to the right going round anticlockwise.
    let place = Point2::new(0.0, 1800.0);
    let Some(Draft::Steps { aside, .. }) = h.p.doc.steps_under(l1, place) else {
        panic!("it is on the stair");
    };
    assert!((aside + 0.6).abs() < 1e-6, "{aside}");
    let all =
        h.p.doc
            .step_numbers(stair, (aside, true, 1), [-600.0, 9000.0]);
    let out = |p: &Point2| p.x.hypot(p.y);
    assert!(all.iter().all(|(p, _)| (out(p) - 1800.0).abs() < 1e-6));
    assert!((all[0].0.x - 1800.0).abs() < 1e-6 && all[1].0.y > 0.0);
}

#[test]
fn numbers_copied_with_their_stair_are_of_the_copy() {
    let mut h = Tower::new();
    let kind = h.p.doc.types_in(Category::Stairs)[0];
    let (l1, l2) = (h.p.l1, h.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let run = Line2::new(Point2::new(0.0, 0.0), Point2::new(0.0, 5000.0));
    let stair = h.edit(|t| t.create_stair(kind, l1, top, 1000.0, vec![run]));
    let view = h.p.doc.views()[0].0;
    let draft = h.p.doc.steps_under(l1, Point2::new(300.0, 500.0)).unwrap();
    let numbers = h.edit(|t| t.create_draft(view, draft));
    let of = |h: &Tower, id| match h.p.doc.draft(id) {
        Some(Draft::Steps { stair, .. }) => Some(*stair),
        _ => None,
    };
    let along = Transform::translation(3000.0, 0.0);
    let made = h.edit(|t| t.copy(&[stair, numbers].into(), &along));
    let copied = made.iter().find_map(|id| of(&h, *id)).unwrap();
    assert!(copied != stair && made.contains(&copied));
    assert_eq!(of(&h, numbers), Some(stair));
}

#[test]
fn stairs_have_rails_of_a_type() {
    let mut h = Tower::new();
    let stair = h.stair(Category::Stairs, &dogleg());
    let usual = h.parts(stair).len();
    let kind = h.p.doc.types_in(Category::Railings)[0];
    let oak = h.edit(|t| {
        let kind = t.duplicate_type(kind, "Oak")?;
        t.set_parameter(kind, BuiltIn::LowerRails, Value::Integer(3))?;
        let oak = t.add_material("Oak")?;
        t.set_parameter(kind, BuiltIn::RailMaterial, Value::Material(Some(oak)))?;
        Ok(kind)
    });
    let coat = {
        let Value::Material(Some(m)) = h.p.value(oak, BuiltIn::RailMaterial) else {
            panic!("no material");
        };
        h.p.doc.material(m).unwrap().coat
    };
    h.edit(|t| t.set_parameter(stair, BuiltIn::StairRailing, Value::Element(Some(oak))));
    assert_eq!(
        h.p.value(stair, BuiltIn::StairRailing),
        Value::Element(Some(oak))
    );
    let parts = h.parts(stair);
    assert!(parts.len() > usual, "more rails under the handrail");
    let oaken = parts.iter().filter(|p| p.color == coat.color).count();
    assert!(oaken > 0 && oaken < parts.len(), "the treads are not oak");
    // Only railings will do, and a type that goes leaves the usual ones.
    let wall = h.p.doc.default_wall_type();
    let wrong =
        h.p.set(stair, BuiltIn::StairRailing, Value::Element(Some(wall)));
    assert!(wrong.is_err());
    h.edit(|t| t.delete(oak));
    assert_eq!(
        h.p.value(stair, BuiltIn::StairRailing),
        Value::Element(None)
    );
    assert_eq!(h.parts(stair).len(), usual);
}

#[test]
fn stairs_can_cut_the_floors_they_go_up_through() {
    let mut h = Tower::new();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let kind = h.p.doc.types_in(Category::Floors)[0];
    let square = |z| {
        let corners = [(-2e3, -2e3), (8e3, -2e3), (8e3, 8e3), (-2e3, 8e3)];
        let outline = Boundary {
            loops: vec![corners.map(|(x, y)| Point2::new(x, y)).to_vec()],
            slopes: vec![],
            bulges: vec![],
            profile: None,
        };
        move |t: &mut Transaction<'_>| t.create_slab(kind, z, 0.0, outline)
    };
    let below = h.edit(square(l1));
    let above = h.edit(square(l2));
    let stair = h.stair(Category::Stairs, &[line(0.0, 0.0, 0.0, 5000.0)]);
    let area = |h: &Tower, id| h.model.slabs()[&id].area();
    let whole = area(&h, above);
    assert_eq!(h.p.value(stair, BuiltIn::CutsFloors), Value::YesNo(false));
    h.edit(|t| t.set_parameter(stair, BuiltIn::CutsFloors, Value::YesNo(true)));
    // As large as the stair seen from above, in the floor above only.
    let hole = whole - area(&h, above);
    assert!((hole - 1000.0 * 5000.0).abs() < 0.05 * 5e6, "{hole}");
    assert_eq!(area(&h, below), whole);
    assert_eq!(h.model.slabs(), BuildingModel::new(&h.p.doc).slabs());
    // It follows the stair, and goes with it.
    let wider = Value::Length(1500.0);
    h.edit(|t| t.set_parameter(stair, BuiltIn::RunWidth, wider));
    assert!(whole - area(&h, above) > hole * 1.3);
    assert_eq!(h.model.slabs(), BuildingModel::new(&h.p.doc).slabs());
    h.edit(|t| t.delete(stair));
    assert_eq!(area(&h, above), whole);
    assert!(h.model.shafts().is_empty());
}
