//! Angles, radii, coordinates and slopes on elevations and sections.

mod common;

use common::{Project, line, project};
use paramaxis_core::*;

const SOUTH: Side = Side::Facing(Facing::South);

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// A roof 8 m by 6 m whose ridge runs north, with a pitch each side.
fn gable(p: &mut Project, pitch: f64) -> (ElementId, Boundary) {
    let boundary = pitched(pitch);
    let (l2, kind) = (p.l2, p.doc.types_in(Category::Roofs)[0]);
    let made = p
        .doc
        .transact("Roof", |t| t.create_slab(kind, l2, 0.0, boundary.clone()));
    (made.unwrap(), boundary)
}

fn pitched(pitch: f64) -> Boundary {
    let pitch = Some(pitch.to_radians());
    Boundary {
        loops: vec![vec![
            at(0.0, 0.0),
            at(8000.0, 0.0),
            at(8000.0, 6000.0),
            at(0.0, 6000.0),
        ]],
        slopes: vec![vec![None, pitch, None, pitch]],
        ..Boundary::default()
    }
}

/// The edge nearest to a place.
fn pick(p: &Project, side: Side, id: ElementId, place: Point2) -> NearEdge {
    let model = BuildingModel::new(&p.doc);
    let near = p.doc.edges_near(side, &[id], (place, 60.0), &model);
    *near
        .first()
        .unwrap_or_else(|| panic!("no edge at {place:?}"))
}

fn add(p: &mut Project, side: Side, draft: Draft) -> ElementId {
    let made = p.doc.transact("Write", |t| t.create_draft_on(side, draft));
    made.unwrap()
}

fn drawn(p: &Project, side: Side, id: ElementId) -> Option<Drawn> {
    let model = BuildingModel::new(&p.doc);
    let mut all = p.doc.written_on(side, 100.0, &model).into_iter();
    all.find_map(|(other, a)| match a {
        Annotation::Drawn(_, drawn) if other == id => Some(drawn),
        _ => None,
    })
}

fn says(p: &Project, side: Side, id: ElementId) -> String {
    drawn(p, side, id).unwrap().label.unwrap().1
}

/// A place on the top of the slope to the left of a roof made above.
fn on_slope(p: &Project, roof: ElementId, x: f64) -> Point2 {
    let model = BuildingModel::new(&p.doc);
    let slab = &model.slabs()[&roof];
    let spot = at(x, 3000.0);
    let face = slab.faces.iter().find(|f| f.covers(spot)).unwrap();
    at(x, slab.bottom + slab.thickness + face.height_at(spot))
}

#[test]
fn angles_follow_the_pitch_of_a_roof() {
    let mut p = project();
    let (roof, _) = gable(&mut p, 30.0);
    let section = p.doc.transact("Section", |t| {
        t.create_section(line(-2000.0, 3000.0, 10_000.0, 3000.0), 9000.0)
    });
    let cut = Side::Section(section.unwrap());
    let l2 = p.l2;
    let mut made = vec![];
    for (side, across) in [(SOUTH, 0.0), (cut, 2000.0)] {
        let place = on_slope(&p, roof, 2000.0);
        let slope = pick(&p, side, roof, at(place.x + across, place.y));
        let level = pick(&p, side, l2, at(500.0, p.doc.elevation(l2).unwrap()));
        assert!(level.seen.depths.is_none() && slope.seen.depths.is_some());
        let angle = Draft::SideAngle {
            edges: [level.of, slope.of],
            at: at(across + 4000.0, p.doc.elevation(l2).unwrap() + 800.0),
        };
        let id = add(&mut p, side, angle);
        assert_eq!(says(&p, side, id), "30°");
        made.push((side, id));
    }
    let to = pitched(42.5);
    p.doc
        .transact("Pitch", |t| t.set_slab_boundary(roof, to))
        .unwrap();
    for (side, id) in &made {
        assert_eq!(says(&p, *side, *id), "42.5°");
    }
    // They are kept in files, and go with what they are about.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert!(again.same_contents(&p.doc));
    p.doc.transact("Delete", |t| t.delete(roof)).unwrap();
    for (_, id) in made {
        assert!(p.doc.draft(id).is_none());
    }
}

#[test]
fn curves_are_measured_where_they_are_seen() {
    let mut p = project();
    let (l2, kind) = (p.l2, p.doc.types_in(Category::Roofs)[0]);
    let z = p.doc.elevation(l2).unwrap();
    // A quarter of a circle 5 m in radius, each side of the middle.
    let half = 5000.0 * std::f64::consts::FRAC_1_SQRT_2;
    let shape = [at(-half, 0.0), at(0.0, 5000.0 - half), at(half, 0.0)];
    let across = line(0.0, 0.0, 1000.0, 0.0);
    let made = p.doc.transact("Vault", |t| {
        t.create_extruded_roof(kind, l2, across, &shape, 6000.0, true)
    });
    let vault = made.unwrap();
    let edge = pick(&p, SOUTH, vault, at(0.0, z + 5000.0 - half));
    let curve = edge.curve.expect("part of a curve");
    assert!((curve.radius - 5000.0).abs() < 1.0, "{curve:?}");
    assert!((curve.sweep.to_degrees() - 90.0).abs() < 0.1, "{curve:?}");
    let radius = |says| Draft::SideRadius {
        edge: edge.of,
        at: at(2500.0, z + 7000.0),
        says,
    };
    let id = add(&mut p, SOUTH, radius(CurveSays::Radius));
    assert_eq!(says(&p, SOUTH, id), "R 5000");
    for (what, text) in [
        (CurveSays::Diameter, "Ø 10000"),
        (CurveSays::Length, "7854"),
    ] {
        p.doc
            .transact("Says", |t| t.set_curve_says(id, what))
            .unwrap();
        assert_eq!(says(&p, SOUTH, id), text);
    }
    // What is straight, or only has corners, is no curve.
    let (roof, _) = gable(&mut p, 30.0);
    let ridge = pick(&p, SOUTH, roof, on_slope(&p, roof, 2000.0));
    assert_eq!(ridge.curve, None);
}

#[test]
fn arches_in_walls_are_curves() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let outline = [
        (0.0, 0.0),
        (1000.0, 0.0),
        (3000.0, 0.0),
        (5000.0, 0.0),
        (5000.0, 3000.0),
        (0.0, 3000.0),
    ];
    let mut outline: Boundary = vec![outline.map(|(x, y)| at(x, y)).to_vec()].into();
    outline.bulges = vec![vec![0.0, -1.0, 0.0, 0.0, 0.0, 0.0]];
    p.doc
        .transact("Arch", |t| t.set_wall_profile(wall, Some(outline)))
        .unwrap();
    let curve = pick(&p, SOUTH, wall, at(2000.0, 1000.0)).curve.unwrap();
    assert!((curve.radius - 1000.0).abs() < 1.0, "{curve:?}");
    assert!((curve.centre.x - 2000.0).abs() < 1.0 && curve.centre.y.abs() < 1.0);
    assert!((curve.sweep.to_degrees() - 180.0).abs() < 1.0, "{curve:?}");
}

#[test]
fn places_on_edges_follow_them() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let model = BuildingModel::new(&p.doc);
    let outline = model.walls()[&wall].outline();
    let right = outline.iter().map(|q| q.x).fold(f64::MIN, f64::max);
    let front = outline.iter().map(|q| q.y).fold(f64::MAX, f64::min);
    let corner = pick(&p, SOUTH, wall, at(right, 1200.0));
    assert!(corner.seen.is_upright());
    let to = corner.seen.place(corner.seen.share(at(right, 1200.0)));
    let spot = |edge: &NearEdge, to: Point2, says| Draft::SideSpot {
        edge: edge.of,
        share: edge.seen.share(to),
        to,
        at: at(to.x + 1000.0, to.y + 220.0),
        says,
    };
    let id = add(&mut p, SOUTH, spot(&corner, to, SpotSays::Coordinates));
    let text = |x: f64, y: f64| format!("E {:.3}  N {:.3}", x / 1000.0, y / 1000.0);
    assert_eq!(says(&p, SOUTH, id), text(right, front));
    let by = Transform::translation(-1500.0, 400.0);
    p.doc
        .transact("Move", |t| t.transform(&[wall].into(), &by))
        .unwrap();
    assert_eq!(says(&p, SOUTH, id), text(right - 1500.0, front + 400.0));
    let place = drawn(&p, SOUTH, id).unwrap().label.unwrap().0;
    assert!((place.x - (right - 500.0)).abs() < 1e-6, "{place:?}");
    // An upright edge has no slope, and a level is at no one place.
    let refused = |p: &mut Project, draft| {
        let made = p.doc.transact("No", |t| t.create_draft_on(SOUTH, draft));
        assert!(made.is_err());
    };
    refused(&mut p, spot(&corner, to, SpotSays::Slope));
    let level = pick(&p, SOUTH, p.l1, at(0.0, 0.0));
    refused(&mut p, spot(&level, at(0.0, 0.0), SpotSays::Coordinates));
}

#[test]
fn slopes_are_written_along_edges() {
    let mut p = project();
    let (roof, _) = gable(&mut p, 30.0);
    let to = on_slope(&p, roof, 2000.0);
    let edge = pick(&p, SOUTH, roof, to);
    let slope = Draft::SideSpot {
        edge: edge.of,
        share: edge.seen.share(to),
        to,
        at: edge.seen.over(to, 100.0),
        says: SpotSays::Slope,
    };
    let id = add(&mut p, SOUTH, slope);
    let arrow = drawn(&p, SOUTH, id).unwrap();
    assert_eq!(arrow.label.unwrap().1, "30°");
    // It points down, which is to the left, and is over the edge.
    let (from, to_) = (arrow.lines[0].0[0], arrow.lines[0].0[1]);
    assert!(to_.x < from.x && to_.y < from.y);
    let middle = at((from.x + to_.x) / 2.0, (from.y + to_.y) / 2.0);
    assert!((edge.seen.gap(middle) - 300.0).abs() < 1e-6 && middle.y > to.y);
    let set = |p: &mut Project, says| {
        p.doc
            .transact("Says", |t| t.set_spot_says(id, says))
            .unwrap();
    };
    set(&mut p, SpotSays::Triangle);
    let triangle = drawn(&p, SOUTH, id).unwrap();
    let numbers: Vec<_> = triangle.numbers.iter().map(|n| n.1.as_str()).collect();
    assert_eq!(numbers, ["100", "58"]);
    // Or how high it is there, part of the way up.
    set(&mut p, SpotSays::Height);
    assert_eq!(says(&p, SOUTH, id), format!("{:+.3}", to.y / 1000.0));
    // A gentler one is said as a fall.
    let gentle = pitched((0.1_f64).atan().to_degrees());
    p.doc
        .transact("Pitch", |t| t.set_slab_boundary(roof, gentle))
        .unwrap();
    set(&mut p, SpotSays::Slope);
    assert_eq!(says(&p, SOUTH, id), "1:10");
    // Plans have no triangles.
    let view = p.doc.views()[0].0;
    let plan = Draft::Spot {
        at: at(0.0, 0.0),
        says: SpotSays::Height,
    };
    let on_plan = p.doc.transact("Spot", |t| t.create_draft(view, plan));
    let on_plan = on_plan.unwrap();
    let refused = p
        .doc
        .transact("No", |t| t.set_spot_says(on_plan, SpotSays::Triangle));
    assert!(refused.is_err());
}

#[test]
fn sections_leave_out_edges_in_front_of_them() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let model = BuildingModel::new(&p.doc);
    let outline = model.walls()[&wall].outline();
    let back = outline.iter().map(|q| q.y).fold(f64::MIN, f64::max);
    let section = p.doc.transact("Section", |t| {
        let y = back + 500.0;
        t.create_section(line(-2000.0, y, 9000.0, y), 5000.0)
    });
    let beyond = Side::Section(section.unwrap());
    let edges = |side| p.doc.side_edges(side, &[wall], at(0.0, 0.0), &model);
    assert_eq!(edges(beyond).len(), 0);
    // A plain wall is a box: four edges are seen from the front, and no more
    // behind them.
    assert_eq!(edges(SOUTH)[0].all.len(), 4, "{:#?}", edges(SOUTH)[0].all);
}
