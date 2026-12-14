//! Elevations from a mark in a plan.

use std::collections::BTreeSet;

use paramaxis_core::{
    BuildingModel, Document, ElementId, Line2, Point2, Side, Transform, WallExtent, WallPlacement,
    starter,
};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// A room 6 m by 4 m to the middles of its walls, with its levels 3 m apart.
fn room() -> (Document, ElementId) {
    let mut doc = starter::empty().unwrap();
    let levels = doc.levels();
    doc.transact("Room", |t| {
        let corners = [
            p(0.0, 0.0),
            p(0.0, 4000.0),
            p(6000.0, 4000.0),
            p(6000.0, 0.0),
        ];
        for i in 0..4 {
            let line = Line2::new(corners[i], corners[(i + 1) % 4]);
            let kind = t.default_wall_type();
            t.create_wall(&WallPlacement::new(
                kind,
                levels[0],
                line,
                WallExtent::Up(3000.0),
            ))?;
        }
        Ok(())
    })
    .unwrap();
    (doc, levels[0])
}

#[test]
fn elevations_in_a_room_show_its_walls() {
    let (mut doc, level) = room();
    let at = p(2000.0, 3000.0);
    let up = doc
        .transact("Elevation", |t| t.create_elevation(level, at, None))
        .unwrap();
    assert_eq!(doc.name(up), Ok("Elevation 1 - a"));
    let (mark, (x, y)) = doc.elevation_mark(up).unwrap();
    assert!(mark == at && x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6);
    let model = BuildingModel::new(&doc);
    let wall = &model.walls().values().next().unwrap().geometry;
    let middle = wall.exterior_face.at(2000.0);
    let thick = Line2::new(middle, wall.interior_face.nearest(middle)).length();
    // From one side of the room to the other, and past the whole wall.
    let (line, depth) = doc.section_cut(up).unwrap();
    assert!((line.start.x - thick / 2.0).abs() < 1e-6 && (line.start.y - 3000.0).abs() < 1e-6);
    assert!((line.length() - (6000.0 - thick)).abs() < 1e-6);
    assert!(
        (depth - (1000.0 - thick / 2.0 + 500.0)).abs() < 1e-6,
        "{depth}"
    );
    let crop = doc.upright(Some(Side::Section(up))).crop.unwrap();
    assert_eq!((crop.low, crop.high[1]), ([0.0, 0.0], 3000.0));

    // The other ways from the same mark.
    doc.transact("More", |t| {
        (1..4).try_for_each(|quarter| t.set_elevation_beside(up, quarter, true))
    })
    .unwrap();
    let all = doc.elevations_with(up);
    let names: Vec<_> = all.iter().map(|id| doc.name(*id).unwrap()).collect();
    assert_eq!(
        names,
        [
            "Elevation 1 - a",
            "Elevation 1 - b",
            "Elevation 1 - c",
            "Elevation 1 - d"
        ]
    );
    let right = doc.elevation_beside(up, 1).unwrap();
    let (_, (x, y)) = doc.elevation_mark(right).unwrap();
    assert!((x - 1.0).abs() < 1e-6 && y.abs() < 1e-6);
    let (line, _) = doc.section_cut(right).unwrap();
    assert!((line.length() - (4000.0 - thick)).abs() < 1e-6);

    // They move together, and copies have a number of their own.
    let by = Transform::translation(500.0, -500.0);
    let one = BTreeSet::from([right]);
    doc.transact("Move", |t| t.transform(&one, &by)).unwrap();
    assert_eq!(doc.elevations_with(right), all);
    assert_eq!(doc.elevation_mark(up).unwrap().0, p(2500.0, 2500.0));
    let copies = doc.transact("Copy", |t| t.copy(&one, &by)).unwrap();
    assert_eq!(doc.name(copies[0]), Ok("Elevation 2 - a"));
    let crop = |id| doc.upright(Some(Side::Section(id))).crop;
    assert!(crop(copies[0]).is_some() && crop(copies[0]) == crop(right));

    // Sections count by themselves, and one way can be taken off again.
    doc.transact("Off", |t| {
        let section = t.create_section(Line2::new(p(0.0, 0.0), p(900.0, 0.0)), 900.0)?;
        assert_eq!(t.name(section), Ok("Section 1"));
        t.set_elevation_beside(up, 1, false)
    })
    .unwrap();
    assert!(doc.name(right).is_err() && doc.elevations_with(up).len() == 3);
}

#[test]
fn elevations_outside_show_the_building() {
    let (mut doc, level) = room();
    let (south, away) = doc
        .transact("Elevations", |t| {
            let south = t.create_elevation(level, p(3000.0, -5000.0), None)?;
            let away = t.create_elevation(level, p(3000.0, -5000.0), Some(p(3000.0, -9000.0)))?;
            assert!(
                t.create_elevation(level, p(0.0, 0.0), Some(p(0.0, 0.0)))
                    .is_err()
            );
            Ok((south, away))
        })
        .unwrap();
    assert_eq!(doc.elevation_beside(south, 2), Some(away));
    let (line, depth) = doc.section_cut(south).unwrap();
    assert!(line.start.x < -1000.0 && line.end.x > 7000.0 && depth > 10_000.0);
    assert!(doc.upright(Some(Side::Section(south))).crop.is_none());
    assert_eq!(doc.section_cut(away).unwrap().1, 5000.0);
}
