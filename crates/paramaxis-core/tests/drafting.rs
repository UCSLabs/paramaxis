mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn view(p: &Project) -> ElementId {
    p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap()
}

fn draw(p: &mut Project, draft: Draft) -> Result<ElementId> {
    let view = view(p);
    p.doc.transact("Draw", |t| t.create_draft(view, draft))
}

fn shown(p: &Project, id: ElementId) -> Option<Drawn> {
    let model = BuildingModel::new(&p.doc);
    let all = p.doc.annotations(view(p), &model).into_iter();
    let mut found = all.filter(|(other, _)| *other == id);
    found.next().map(|(_, a)| match a {
        Annotation::Drawn(_, drawn) => drawn,
        other => panic!("{other:?}"),
    })
}

fn says(p: &Project, id: ElementId) -> String {
    shown(p, id).unwrap().label.unwrap().1
}

fn centre(element: ElementId) -> Reference {
    Reference {
        element,
        part: Part::Centre,
    }
}

#[test]
fn angles_are_of_the_corner_they_are_in() {
    let mut p = project();
    let (a, b) = p
        .doc
        .transact("Grids", |t| {
            let a = t.create_grid(None, line(0.0, 0.0, 8000.0, 0.0))?;
            let b = t.create_grid(None, line(0.0, 0.0, 4000.0, 4000.0))?;
            Ok((a, b))
        })
        .unwrap();
    let references = [centre(a), centre(b)];
    let mut angle = |x, y| {
        let at = at(x, y);
        draw(&mut p, Draft::Angle { references, at }).unwrap()
    };
    let ids = [
        angle(3000.0, 1000.0),
        angle(0.0, 3000.0),
        angle(-3000.0, -1000.0),
        angle(3000.0, -1000.0),
    ];
    let all = ids.map(|id| says(&p, id));
    assert_eq!(all, ["45°", "135°", "45°", "135°"]);
    // It follows what it measures, and goes when that does.
    p.doc
        .transact("Turn", |t| {
            let turn = Transform::rotation(at(0.0, 0.0), 0.261_799_4);
            t.transform(&BTreeSet::from([b]), &turn)
        })
        .unwrap();
    assert_eq!(says(&p, ids[0]), "60°");
    p.doc.transact("Delete", |t| t.delete(b)).unwrap();
    assert!(p.doc.category(ids[0]).is_err());
}

#[test]
fn radii_follow_curved_walls() {
    let mut p = project();
    let mut placement = p.placement(WallExtent::Up(3000.0));
    placement.line = Line2::arc(
        at(2500.0, 0.0),
        at(0.0, 2500.0),
        (0.25 * std::f64::consts::FRAC_PI_2).tan(),
    );
    let wall = p.wall(&placement);
    let place = at(3000.0, 3000.0);
    let id = draw(&mut p, Draft::Radius { wall, at: place }).unwrap();
    assert_eq!(says(&p, id), "R 2500");
    let drawn = shown(&p, id).unwrap();
    assert!(
        drawn.lines[0].0[0].x.abs() < 1e-6,
        "it starts at the centre"
    );
    p.doc
        .transact("Straighten", |t| {
            t.set_wall_line(wall, line(0.0, 0.0, 5000.0, 0.0))
        })
        .unwrap();
    assert_eq!(shown(&p, id), None);
}

#[test]
fn spot_heights_say_how_high_the_floor_is() {
    let mut p = project();
    let (l1, floor) = (p.l1, p.doc.types_in(Category::Floors)[0]);
    let square = |x: f64, size: f64| {
        vec![
            at(x, 0.0),
            at(x + size, 0.0),
            at(x + size, size),
            at(x, size),
        ]
    };
    let spots = square(0.0, 20_000.0)
        .into_iter()
        .map(|p| (p, -450.0))
        .collect();
    p.doc
        .transact("Site", |t| {
            t.create_terrain(l1, square(0.0, 20_000.0), spots)?;
            t.create_slab(floor, l1, 150.0, vec![square(0.0, 5000.0)])
        })
        .unwrap();
    let mut spot = |x, y| draw(&mut p, Draft::Spot { at: at(x, y) }).unwrap();
    let ids = [
        spot(1000.0, 1000.0),
        spot(9000.0, 9000.0),
        spot(-9000.0, 0.0),
    ];
    assert_eq!(ids.map(|id| says(&p, id)), ["+0.150", "-0.450", "?"]);
}

#[test]
fn regions_are_hatched_inside_only() {
    let mut p = project();
    let outline = vec![at(0.0, 0.0), at(4000.0, 0.0), at(4000.0, 4000.0)];
    let id = draw(&mut p, Draft::Region { outline }).unwrap();
    let drawn = shown(&p, id).unwrap();
    assert!(drawn.lines.len() > 5);
    for (points, _) in &drawn.lines {
        for q in points {
            assert!(
                q.x >= -1e-6 && q.x <= 4000.0 + 1e-6 && q.y <= q.x + 1e-3,
                "{q:?}"
            );
        }
    }
    let bad = Draft::Line {
        points: vec![at(0.0, 0.0)],
        dashed: true,
    };
    assert!(draw(&mut p, bad).is_err());
    // It belongs to one view, and goes along with a copy of that.
    let from = view(&p);
    let copy = p
        .doc
        .transact("Copy", |t| t.duplicate_view(from, "Copy", true))
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    assert_eq!(p.doc.annotations(copy, &model).len(), 1);
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert!(again.same_contents(&p.doc));
}

#[test]
fn elevations_and_sections_can_be_written_on() {
    let mut p = project();
    let section = p
        .doc
        .transact("Section", |t| {
            t.create_section(line(0.0, 0.0, 9000.0, 0.0), 5000.0)
        })
        .unwrap();
    let south = Side::Facing(Facing::South);
    let cut = Side::Section(section);
    let length = Draft::Length {
        from: at(1000.0, 0.0),
        to: at(1000.0, 2700.0),
        at: at(400.0, 1000.0),
    };
    let text = Draft::Text {
        at: at(0.0, 500.0),
        text: "Brick".into(),
    };
    p.doc
        .transact("Write", |t| {
            t.create_draft_on(south, length)?;
            t.create_draft_on(cut, text)
        })
        .unwrap();
    let found = p.doc.drawn_on(south);
    assert_eq!(found.len(), 1);
    let (place, says) = found[0].2.label.clone().unwrap();
    assert_eq!(says, "2700");
    assert!(
        (place.y - 1350.0).abs() < 1e-6 && place.x < 400.0,
        "{place:?}"
    );
    assert_eq!(p.doc.drawn_on(Side::Facing(Facing::North)).len(), 0);
    let model = BuildingModel::new(&p.doc);
    assert!(p.doc.annotations(view(&p), &model).is_empty());
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.drawn_on(cut).len(), 1);
    // What needs a plan is refused, and what is on a section goes with it.
    let spot = Draft::Spot { at: at(0.0, 0.0) };
    let refused = p.doc.transact("No", |t| t.create_draft_on(south, spot));
    assert!(refused.is_err());
    p.doc.transact("Delete", |t| t.delete(section)).unwrap();
    assert_eq!(p.doc.drawn_on(cut).len(), 0);
    assert_eq!(p.doc.drawn_on(south).len(), 1);
}

#[test]
fn clouds_bulge_outwards_either_way_round() {
    let mut p = project();
    let corners = vec![
        at(0.0, 0.0),
        at(6000.0, 0.0),
        at(6000.0, 4000.0),
        at(0.0, 4000.0),
    ];
    for backwards in [false, true] {
        let mut outline = corners.clone();
        if backwards {
            outline.reverse();
        }
        let id = draw(&mut p, Draft::Cloud { outline }).unwrap();
        let drawn = shown(&p, id).unwrap();
        for q in &drawn.lines[0].0 {
            let inside = (1.0..5999.0).contains(&q.x) && (1.0..3999.0).contains(&q.y);
            assert!(!inside, "{q:?} {backwards}");
        }
        let least = drawn.lines[0]
            .0
            .iter()
            .map(|q| q.x)
            .fold(f64::MAX, f64::min);
        assert!(least < -100.0, "{least}");
    }
}

#[test]
fn lists_are_read_as_pairs() {
    let pairs = read_pairs("P1 = First issue; P2=Doors moved ;; P3");
    let pairs: Vec<_> = pairs.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    assert_eq!(
        pairs,
        [("P1", "First issue"), ("P2", "Doors moved"), ("P3", "")]
    );
}
