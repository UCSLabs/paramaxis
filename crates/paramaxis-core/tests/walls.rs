//! Spec 9.1: straight walls.

mod common;
use common::*;
use paramaxis_core::*;

/// 100 mm outside the core, a 200 mm core and 20 mm inside: 320 mm in all.
fn layered() -> WallStructure {
    WallStructure::new(
        vec![
            Layer::new(LayerFunction::Finish, 100.0),
            Layer::new(LayerFunction::Membrane, 0.0),
        ],
        vec![Layer::new(LayerFunction::Structure, 200.0)],
        vec![Layer::new(LayerFunction::Finish, 20.0)],
    )
    .unwrap()
}

fn layered_project() -> Project {
    let mut p = project();
    let ty = p.doc.default_wall_type();
    p.doc
        .transact("Structure", |t| t.set_structure(ty, layered()))
        .unwrap();
    p
}

/// y of the (exterior, interior) faces of a wall drawn along x.
fn faces(p: &Project, wall: ElementId) -> (f64, f64) {
    let g = p.doc.wall_geometry(wall).unwrap();
    (g.exterior_face.start.y, g.interior_face.start.y)
}

#[test]
fn height_and_depth_run_from_the_active_level() {
    let mut p = project();
    for (extent, offset, expected) in [
        (WallExtent::Up(2500.0), 0.0, (0.0, 2500.0)),
        (WallExtent::Up(2500.0), 100.0, (100.0, 2600.0)),
        (WallExtent::Down(2500.0), 0.0, (-2500.0, 0.0)),
        (WallExtent::Down(2500.0), 100.0, (-2400.0, 100.0)),
        (WallExtent::UpToLevel(p.l2), 0.0, (0.0, 3000.0)),
        (WallExtent::UpToLevel(p.l2), 100.0, (100.0, 3000.0)),
    ] {
        let mut placement = p.placement(extent);
        placement.base_offset = offset;
        let wall = p.wall(&placement);
        assert_eq!(p.extent(wall), expected, "{extent:?} {offset}");
    }
    let mut down = p.placement(WallExtent::DownToLevel(p.l1));
    down.level = p.l2;
    down.top_offset = -200.0;
    let wall = p.wall(&down);
    assert_eq!(p.extent(wall), (0.0, 2800.0));
    assert_eq!(
        p.value(wall, BuiltIn::BaseConstraint),
        Value::Element(Some(p.l1))
    );
}

#[test]
fn dimensions_come_from_line_height_and_width() {
    let mut p = layered_project();
    let mut placement = p.placement(WallExtent::Up(2000.0));
    placement.line = line(0.0, 0.0, 3000.0, 4000.0);
    let wall = p.wall(&placement);
    let g = p.doc.wall_geometry(wall).unwrap();
    assert_eq!((g.length(), g.height(), g.width), (5000.0, 2000.0, 320.0));
    assert_eq!(g.area(), 10_000_000.0);
    assert_eq!(g.volume(), 3_200_000_000.0);
}

#[test]
fn the_location_line_places_the_body_around_the_drawn_line() {
    let mut p = layered_project();
    for (location, expected) in [
        (LocationLine::WallCenterline, (160.0, -160.0)),
        (LocationLine::CoreCenterline, (200.0, -120.0)),
        (LocationLine::FinishFaceExterior, (0.0, -320.0)),
        (LocationLine::FinishFaceInterior, (320.0, 0.0)),
        (LocationLine::CoreFaceExterior, (100.0, -220.0)),
        (LocationLine::CoreFaceInterior, (300.0, -20.0)),
    ] {
        let mut placement = p.placement(WallExtent::Up(2500.0));
        placement.location_line = location;
        let wall = p.wall(&placement);
        assert_eq!(faces(&p, wall), expected, "{location:?}");
        // Flipping mirrors the body about the location line.
        p.doc.transact("Flip", |t| t.flip_wall(wall)).unwrap();
        let mirrored = (-expected.0, -expected.1);
        assert_eq!(faces(&p, wall), mirrored, "flipped {location:?}");
    }
}

#[test]
fn the_exterior_is_left_of_the_drawing_direction() {
    let mut p = project();
    let mut placement = p.placement(WallExtent::Up(2500.0));
    placement.line = line(0.0, 0.0, 0.0, 5000.0);
    let wall = p.wall(&placement);
    let g = p.doc.wall_geometry(wall).unwrap();
    assert_eq!(g.exterior_face, line(-100.0, 0.0, -100.0, 5000.0));
    assert_eq!(g.interior_face, line(100.0, 0.0, 100.0, 5000.0));
}

#[test]
fn offset_separates_the_drawn_line_from_the_location_line() {
    let mut p = project();
    let mut placement = p.placement(WallExtent::Up(2500.0));
    placement.offset = 500.0;
    placement.location_line = LocationLine::FinishFaceInterior;
    let wall = p.wall(&placement);
    let g = p.doc.wall_geometry(wall).unwrap();
    assert_eq!(g.location_line, line(0.0, 500.0, 5000.0, 500.0));
    assert_eq!(faces(&p, wall), (700.0, 500.0));
    placement.flipped = true;
    let wall = p.wall(&placement);
    assert_eq!(faces(&p, wall), (-700.0, -500.0));
}

#[test]
fn the_location_line_stays_put_when_the_type_changes() {
    let mut p = project();
    let mut placement = p.placement(WallExtent::Up(2500.0));
    placement.location_line = LocationLine::FinishFaceExterior;
    let wall = p.wall(&placement);
    assert_eq!(faces(&p, wall), (0.0, -200.0));
    let ty = p.doc.default_wall_type();
    p.doc
        .transact("Structure", |t| t.set_structure(ty, layered()))
        .unwrap();
    assert_eq!(faces(&p, wall), (0.0, -320.0));
}

#[test]
fn changing_the_location_line_does_not_move_the_wall() {
    let mut p = layered_project();
    for flipped in [false, true] {
        let mut placement = p.placement(WallExtent::Up(2500.0));
        placement.flipped = flipped;
        let wall = p.wall(&placement);
        let body = faces(&p, wall);
        for to in LocationLine::ALL {
            p.set(wall, BuiltIn::LocationLine, Value::Choice(to.name().into()))
                .unwrap();
            assert_eq!(faces(&p, wall), body, "{to:?}");
        }
    }
    let wall = p.wall_to_l2();
    assert!(matches!(
        p.set(wall, BuiltIn::LocationLine, Value::Choice("Middle".into())),
        Err(Error::InvalidValue(_))
    ));
}

#[test]
fn top_constraint_decides_which_height_parameter_is_editable() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l2 = p.l2;
    let read_only = |p: &Project, b| p.doc.parameter(wall, b).unwrap().read_only;

    assert!(read_only(&p, BuiltIn::UnconnectedHeight));
    assert!(!read_only(&p, BuiltIn::TopOffset));
    p.set(wall, BuiltIn::TopOffset, Value::Length(-500.0))
        .unwrap();
    assert_eq!(p.extent(wall), (0.0, 2500.0));
    assert_eq!(
        p.value(wall, BuiltIn::UnconnectedHeight),
        Value::Length(2500.0)
    );

    // Disconnecting leaves the wall as it is, then frees its height.
    p.set(wall, BuiltIn::TopConstraint, Value::Element(None))
        .unwrap();
    assert_eq!(p.extent(wall), (0.0, 2500.0));
    assert!(!read_only(&p, BuiltIn::UnconnectedHeight));
    assert!(read_only(&p, BuiltIn::TopOffset));
    p.set(wall, BuiltIn::UnconnectedHeight, Value::Length(1800.0))
        .unwrap();
    assert_eq!(p.extent(wall), (0.0, 1800.0));

    p.set(wall, BuiltIn::TopConstraint, Value::Element(Some(l2)))
        .unwrap();
    assert_eq!(p.extent(wall), (0.0, 3000.0));
}

#[test]
fn base_constraint_and_offset_move_the_base() {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(2500.0)));
    let l2 = p.l2;
    p.set(wall, BuiltIn::BaseOffset, Value::Length(-300.0))
        .unwrap();
    assert_eq!(p.extent(wall), (-300.0, 2200.0));
    p.set(wall, BuiltIn::BaseConstraint, Value::Element(Some(l2)))
        .unwrap();
    assert_eq!(p.extent(wall), (2700.0, 5200.0));
    for bad in [None, Some(wall)] {
        assert!(
            p.set(wall, BuiltIn::BaseConstraint, Value::Element(bad))
                .is_err()
        );
    }
}

#[test]
fn room_bounding_and_structural_are_instance_settings() {
    let mut p = project();
    let wall = p.wall_to_l2();
    assert_eq!(p.value(wall, BuiltIn::RoomBounding), Value::YesNo(true));
    assert_eq!(p.value(wall, BuiltIn::Structural), Value::YesNo(false));
    p.set(wall, BuiltIn::RoomBounding, Value::YesNo(false))
        .unwrap();
    p.set(wall, BuiltIn::Structural, Value::YesNo(true))
        .unwrap();
    assert_eq!(p.value(wall, BuiltIn::RoomBounding), Value::YesNo(false));
    assert_eq!(p.value(wall, BuiltIn::Structural), Value::YesNo(true));
}

#[test]
fn walls_can_be_redrawn() {
    let mut p = project();
    let wall = p.wall_to_l2();
    p.doc
        .transact("Drag", |t| {
            t.set_wall_line(wall, line(0.0, 0.0, 0.0, 7000.0))
        })
        .unwrap();
    assert_eq!(p.value(wall, BuiltIn::Length), Value::Length(7000.0));
}

#[test]
fn impossible_walls_are_refused() {
    let mut p = project();
    let (l1, l2) = (p.l1, p.l2);
    let good = p.placement(WallExtent::UpToLevel(l2));
    let before = p.doc.clone();
    let cases: [(&str, WallPlacement); 9] = [
        ("no length", {
            let line = line(1.0, 1.0, 1.0, 1.0);
            WallPlacement {
                line,
                ..good.clone()
            }
        }),
        ("not finite", {
            let line = line(0.0, 0.0, f64::NAN, 0.0);
            WallPlacement {
                line,
                ..good.clone()
            }
        }),
        ("negative height", p.placement(WallExtent::Up(-1.0))),
        ("negative depth", p.placement(WallExtent::Down(-1.0))),
        ("top on base level", p.placement(WallExtent::UpToLevel(l1))),
        (
            "top below base",
            WallPlacement {
                base_offset: 3500.0,
                ..good.clone()
            },
        ),
        (
            "level is not a level",
            WallPlacement {
                level: p.doc.wall_family(),
                ..good.clone()
            },
        ),
        (
            "type is not a wall type",
            WallPlacement {
                wall_type: p.doc.type_of(l1).unwrap(),
                ..good.clone()
            },
        ),
        (
            "top offset when unconnected",
            WallPlacement {
                top_offset: 10.0,
                ..p.placement(WallExtent::Up(2500.0))
            },
        ),
    ];
    for (why, placement) in cases {
        assert!(
            p.doc
                .transact("Wall", |t| t.create_wall(&placement))
                .is_err(),
            "{why}"
        );
        assert!(p.doc.same_contents(&before), "{why}");
    }
}

#[test]
fn wall_structures_need_a_core_and_real_layers() {
    let finish = |t| Layer::new(LayerFunction::Finish, t);
    let membrane = |t| Layer::new(LayerFunction::Membrane, t);
    assert!(WallStructure::new(vec![finish(10.0)], vec![], vec![]).is_err());
    assert!(WallStructure::single(0.0).is_err());
    assert!(WallStructure::single(f64::NAN).is_err());
    assert!(WallStructure::new(vec![finish(-1.0)], vec![finish(10.0)], vec![]).is_err());
    assert!(WallStructure::new(vec![membrane(1.0)], vec![finish(10.0)], vec![]).is_err());
    assert_eq!(layered().width(), 320.0);
}

#[test]
fn layers_show_where_they_meet() {
    let mut p = project();
    let kind = p.doc.default_wall_type();
    let finish = |t| Layer::new(LayerFunction::Finish, t);
    let structure = WallStructure::new(
        vec![finish(100.0), Layer::new(LayerFunction::Membrane, 0.0)],
        vec![Layer::new(LayerFunction::Structure, 180.0)],
        vec![finish(20.0)],
    )
    .unwrap();
    let joints = structure.joints();
    assert_eq!(joints.len(), 2);
    p.doc
        .transact("Layers", |t| t.set_structure(kind, structure))
        .unwrap();
    let mut corner = |a: (f64, f64), b: (f64, f64)| {
        let mut placement = p.placement(WallExtent::Up(3000.0));
        placement.line = line(a.0, a.1, b.0, b.1);
        p.wall(&placement)
    };
    // Two sides of a room, with their exteriors outwards.
    let west = corner((0.0, 0.0), (0.0, 4000.0));
    let north = corner((0.0, 4000.0), (6000.0, 4000.0));
    let model = BuildingModel::new(&p.doc);
    let lines = |id| model.walls()[&id].lines_at(1200.0, &joints);
    let (west, north) = (lines(west), lines(north));
    assert_eq!((west.len(), north.len()), (2, 2));
    for (a, b) in west.iter().zip(&north) {
        let off = (a.end.x - b.start.x).hypot(a.end.y - b.start.y);
        assert!(off < 1e-6, "layers meet at the corner: {a:?} {b:?}");
    }
    // 100 mm in from a face that is 150 mm from the middle.
    assert!((west[0].start.x - -50.0).abs() < 1e-6, "{:?}", west[0]);
    assert!((west[1].start.x - 130.0).abs() < 1e-6, "{:?}", west[1]);
    assert!(
        model
            .walls()
            .values()
            .all(|w| w.lines_at(9000.0, &joints).is_empty())
    );
}
