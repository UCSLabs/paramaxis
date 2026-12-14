mod common;

use std::collections::BTreeSet;
use std::f64::consts::FRAC_PI_2;

use common::{Project, line, project};
use paramaxis_core::*;

const PATH: &str = "frame.paramaxis";

/// Another project, with a wall along x from its origin, and a grid.
fn other() -> (Project, ElementId) {
    let mut other = project();
    other.wall(&other.placement(WallExtent::Up(2500.0)));
    let grid = other
        .doc
        .transact("Grid", |t| {
            t.create_grid(Some("A"), line(0.0, -1000.0, 0.0, 5000.0))
        })
        .unwrap();
    (other, grid)
}

fn linked(p: &mut Project, other: &Project, at: Point2) -> ElementId {
    let level = p.l1;
    let link = p
        .doc
        .transact("Link", |t| t.create_link(level, at, PATH))
        .unwrap();
    p.doc.set_linked(PATH, Some(Linked::new(&other.doc)));
    link
}

/// Least and most x, y and z.
fn bounds(shape: &ComponentShape) -> [f64; 6] {
    let points = || shape.prisms.iter().flat_map(|p| &p.outline);
    let x = points().map(|p| p.x);
    let y = points().map(|p| p.y);
    let least = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::MAX, f64::min);
    let most = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::MIN, f64::max);
    let (low, high) = shape.extent();
    [
        least(&mut x.clone()),
        most(&mut x.clone()),
        least(&mut y.clone()),
        most(&mut y.clone()),
        low,
        high,
    ]
    .map(f64::round)
}

#[test]
fn a_link_shows_the_other_project_in_its_place() {
    let (mut p, (other, _)) = (project(), other());
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let link = linked(&mut p, &other, Point2::new(10_000.0, 2000.0));
    let changes = p.doc.take_changes();
    assert!(model.update(&p.doc, Some(&changes)).contains(&link));
    let found = |m: &BuildingModel| bounds(&m.components()[&link]);
    assert_eq!(
        found(&model),
        [10_000.0, 15_000.0, 1900.0, 2100.0, 0.0, 2500.0]
    );
    p.set(link, BuiltIn::HeightOffset, Value::Length(300.0))
        .unwrap();
    p.set(link, BuiltIn::Rotation, Value::Angle(FRAC_PI_2))
        .unwrap();
    let turned = BuildingModel::new(&p.doc);
    assert_eq!(
        found(&turned),
        [9900.0, 10_100.0, 2000.0, 7000.0, 300.0, 2800.0]
    );
    // It is no part of this project's own walls, and clashes with them.
    assert!(turned.walls().is_empty());
    let mut across = p.placement(WallExtent::Up(3000.0));
    across.line = line(8000.0, 4000.0, 12_000.0, 4000.0);
    p.wall(&across);
    let model = BuildingModel::new(&p.doc);
    let sides = [Category::Walls, Category::Links].map(|c| BTreeSet::from([c]));
    assert_eq!(model.clashes(&p.doc, &sides[0], &sides[1]).len(), 1);

    // What was read is not saved, but the link is.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.links(), [(link, PATH)]);
    assert!(!again.is_linked(link));
    assert!(!BuildingModel::new(&again).components().contains_key(&link));
    p.doc.set_linked(PATH, None);
    assert!(!p.doc.is_linked(link));
}

#[test]
fn mirrored_links_keep_their_slopes() {
    let mut other = project();
    let (roof, l1) = (other.doc.types_in(Category::Roofs)[0], other.l1);
    let outline = [(0.0, 0.0), (6000.0, 0.0), (6000.0, 4000.0), (0.0, 4000.0)];
    let outline = outline.map(|(x, y)| Point2::new(x, y)).to_vec();
    let boundary = Boundary {
        profile: None,
        loops: vec![outline],
        // A single slope, up from the west.
        slopes: vec![vec![None, None, None, Some(0.5)]],
        bulges: vec![],
    };
    other
        .doc
        .transact("Roof", |t| t.create_slab(roof, l1, 0.0, boundary))
        .unwrap();
    let mut p = project();
    let link = linked(&mut p, &other, Point2::new(0.0, 0.0));
    let axis = line(0.0, 0.0, 0.0, 1000.0);
    p.doc
        .transact("Mirror", |t| {
            t.transform(&BTreeSet::from([link]), &Transform::mirror(axis)?)
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let shape = &model.components()[&link];
    assert_eq!(bounds(shape)[..4], [-6000.0, 0.0, 0.0, 4000.0]);
    for prism in &shape.prisms {
        for corner in &prism.outline {
            // Still low on the side that was the west, at the mirror.
            let bottom = prism.low + prism.rise_at(*corner);
            assert!(
                (bottom - -corner.x * 0.5_f64.tan()).abs() < 1.0,
                "{bottom} {corner:?}"
            );
        }
    }
}

#[test]
fn copies_are_watched_for_changes() {
    let (mut p, (mut other, grid)) = (project(), other());
    let roof = other
        .doc
        .transact("Level", |t| t.create_level(Some("Roof"), 6000.0))
        .unwrap();
    let link = linked(&mut p, &other, Point2::new(1000.0, 0.0));
    let watch = |p: &mut Project| {
        p.doc
            .transact("Copy", |t| t.copy_and_monitor(link))
            .unwrap()
    };
    // Two levels are here already, so only the roof and the grid are made.
    assert_eq!(watch(&mut p), 4);
    assert_eq!((p.doc.levels().len(), p.doc.grids().len()), (3, 1));
    assert_eq!(p.doc.grids()[0].1.start.x, 1000.0);
    assert_eq!(watch(&mut p), 0);
    assert_eq!(p.doc.drifts(), vec![]);

    other
        .doc
        .transact("Change", |t| {
            t.move_level(roof, 6500.0)?;
            t.delete(grid)
        })
        .unwrap();
    assert_eq!(p.doc.drifts(), vec![], "not until it is read again");
    p.doc.set_linked(PATH, Some(Linked::new(&other.doc)));
    let drifts = p.doc.drifts();
    assert_eq!(drifts.len(), 2, "{drifts:?}");
    assert!(drifts.iter().any(|d| d.change.contains("+500 mm")));
    assert!(drifts.iter().any(|d| d.change.contains("deleted")));
    p.doc
        .transact("Accept", |t| {
            drifts.iter().try_for_each(|d| t.accept_drift(d.monitor))
        })
        .unwrap();
    assert_eq!(p.doc.drifts(), vec![]);
    let top = *p.doc.levels().last().unwrap();
    assert_eq!(p.doc.elevation(top), Ok(6500.0));
    assert!(p.doc.grids().is_empty());
    // Deleting the link leaves the copies, with nothing to watch.
    p.doc.transact("Unlink", |t| t.delete(link)).unwrap();
    assert!(p.doc.monitors().is_empty());
    assert_eq!(p.doc.levels().len(), 3);
}

#[test]
fn curved_grids_are_copied_from_links_as_they_are() {
    let (mut p, (mut other, _)) = (project(), other());
    let at = Point2::new;
    let round = Line2::around(at(0.0, 0.0), at(4000.0, 0.0), at(0.0, 4000.0), true);
    other
        .doc
        .transact("Round", |t| {
            t.create_grid(Some("R"), round)?;
            let turned = [
                line(0.0, -900.0, 50.0, -900.0),
                line(50.0, -900.0, 50.0, -500.0),
            ];
            t.create_jointed_grid(Some("T"), &turned)
        })
        .unwrap();
    let link = linked(&mut p, &other, at(10_000.0, 2000.0));
    let axis = line(10_000.0, 0.0, 10_000.0, 1000.0);
    p.doc
        .transact("Mirror", |t| {
            t.transform(&[link].into(), &Transform::mirror(axis)?)
        })
        .unwrap();
    p.doc
        .transact("Copy", |t| t.copy_and_monitor(link))
        .unwrap();
    let copy = p.doc.grids().into_iter().find(|g| g.1.is_arc()).unwrap();
    let (centre, radius) = copy.1.circle().unwrap();
    assert!((centre.x - 10_000.0).hypot(centre.y - 2000.0) < 1e-6);
    assert!((radius - 4000.0).abs() < 1e-6);
    // Halfway round is up and, in the mirror, to the left.
    let middle = copy.1.at(copy.1.length() / 2.0);
    assert!(middle.x < 10_000.0 && middle.y > 2000.0, "{middle:?}");
    assert!(p.doc.drifts().is_empty());
    let grids: Vec<_> = p.doc.grids();
    let turned = grids.iter().find(|g| p.doc.name(g.0) == Ok("T")).unwrap().0;
    let parts = p.doc.grid_parts(turned).unwrap();
    assert_eq!(parts.len(), 2);
    assert!((parts[1].end.x - 9950.0).abs() < 1e-6 && (parts[1].end.y - 1500.0).abs() < 1e-6);
    let away = Transform::translation(0.0, 30.0);
    p.doc
        .transact("Move", |t| t.transform(&[turned].into(), &away))
        .unwrap();
    let drifts = p.doc.drifts();
    assert!(
        drifts.len() == 1 && drifts[0].change.contains("30 mm"),
        "{drifts:?}"
    );
    p.doc
        .transact("Accept", |t| t.accept_drift(drifts[0].monitor))
        .unwrap();
    assert_eq!(p.doc.grid_parts(turned), Ok(parts));
}

#[test]
fn links_go_where_their_coordinates_say() {
    let (mut p, (mut other, _)) = (project(), other());
    let survey = |at: (f64, f64), east, north, height| SurveyPoint {
        at: Point2::new(at.0, at.1),
        east,
        north,
        height,
        grid: "Site".into(),
    };
    let link = linked(&mut p, &other, Point2::new(500.0, 0.0));
    let place = |p: &mut Project| p.doc.transact("Place", |t| t.place_by_survey(link));
    assert!(place(&mut p).is_err(), "neither has been surveyed");
    let theirs = survey((2000.0, 1000.0), 530_000.0, 180_000.0, 12_000.0);
    other
        .doc
        .transact("Survey", |t| {
            t.set_true_north(20.0)?;
            t.set_survey_point(Some(theirs))
        })
        .unwrap();
    p.doc.set_linked(PATH, Some(Linked::new(&other.doc)));
    assert!(place(&mut p).is_err() && !p.doc.shares_coordinates(link));
    let ours = survey((0.0, 0.0), 500_000.0, 170_000.0, 10_000.0);
    p.doc
        .transact("Survey", |t| {
            t.set_true_north(-40.0)?;
            t.set_survey_point(Some(ours))
        })
        .unwrap();
    assert!(p.doc.shares_coordinates(link));
    place(&mut p).unwrap();

    // The same place in both has the same numbers, as the shape of it shows.
    let shown = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        bounds(&model.components()[&link])
    };
    let (there, here) = (other.doc.survey(), p.doc.survey());
    let model = BuildingModel::new(&other.doc);
    let wall = model.walls().values().next().unwrap().outline();
    let same = wall.iter().map(|q| here.place(there.of(*q)));
    let low = same.map(|q| q.x).fold(f64::MAX, f64::min);
    let now = shown(&p);
    assert!((now[0] - low).abs() < 1.0, "{now:?} {low}");
    assert_eq!(now[4], 2000.0, "two metres higher up the survey");

    // Taking them from it as it stands gives back the same.
    p.doc
        .transact("Forget", |t| {
            t.set_true_north(0.0)?;
            t.set_survey_point(None)
        })
        .unwrap();
    p.doc.transact("Take", |t| t.take_survey(link)).unwrap();
    let taken = p.doc.survey();
    let q = Point2::new(7000.0, -3000.0);
    let (a, b) = (taken.of(q), here.of(q));
    assert!((a.x - b.x).hypot(a.y - b.y) < 1e-3, "{a:?} {b:?}");
    assert!((taken.turn - here.turn).abs() < 1e-6);
    assert!((taken.height(0.0) - here.height(0.0)).abs() < 1e-6);
    place(&mut p).unwrap();
    assert_eq!(shown(&p), now);
    // Nowhere on Earth is so far off.
    let far = survey((0.0, 0.0), 1e12, 0.0, 0.0);
    let far = p.doc.transact("Far", |t| t.set_survey_point(Some(far)));
    assert!(far.is_err());
}
