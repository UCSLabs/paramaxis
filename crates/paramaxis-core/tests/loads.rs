mod common;

use common::{Project, line, project};
use paramaxis_core::*;

/// A building 10 m by 5 m inside, of two storeys of one room each, with its
/// long sides to the north and south and a window in the south on L1.
fn building() -> (Project, [ElementId; 2], ElementId) {
    let mut p = project();
    let (kind, levels) = (p.doc.default_wall_type(), [p.l1, p.l2]);
    let mut south = None;
    let mut rooms = vec![];
    for level in levels {
        p.doc
            .transact("Walls", |t| {
                for (i, l) in [
                    line(10_100.0, -100.0, -100.0, -100.0),
                    line(-100.0, -100.0, -100.0, 5100.0),
                    line(-100.0, 5100.0, 10_100.0, 5100.0),
                    line(10_100.0, 5100.0, 10_100.0, -100.0),
                ]
                .into_iter()
                .enumerate()
                {
                    let wall = WallPlacement::new(kind, level, l, WallExtent::Up(3000.0));
                    let made = t.create_wall(&wall)?;
                    if i == 0 && south.is_none() {
                        south = Some(made);
                    }
                }
                Ok(())
            })
            .unwrap();
        let room = p.doc.transact("Room", |t| {
            let room = t.create_space(level, None, Point2::new(5000.0, 2500.0))?;
            t.set_parameter(room, BuiltIn::LimitOffset, Value::Length(3000.0))?;
            Ok(room)
        });
        rooms.push(room.unwrap());
    }
    let window = p
        .doc
        .transact("Window", |t| {
            starter::load_families(t, Category::Windows)?;
            let kind = t.types_in(Category::Windows)[0];
            t.set_parameter(kind, BuiltIn::Width, Value::Length(2000.0))?;
            t.set_parameter(kind, BuiltIn::Height, Value::Length(1000.0))?;
            t.place_opening(&OpeningPlacement {
                type_id: kind,
                host: south.unwrap(),
                level: levels[0],
                along: 5100.0,
                sill: 900.0,
                opens_out: true,
                hinge_far: false,
            })
        })
        .unwrap();
    (p, [rooms[0], rooms[1]], window)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= b.abs() * 0.01 + 1e-9
}

#[test]
fn loads_match_sums_done_by_hand() {
    let (p, [lower, upper], _) = building();
    let model = BuildingModel::new(&p.doc);
    let climate = Climate::default();
    let loads = p.doc.room_loads(&model, &climate);
    let of = |room| loads.iter().find(|l| l.room == Some(room)).unwrap();
    let (a, b) = (of(lower), of(upper));
    // 30 m round by 3 m, less the window.
    assert!(near(a.walls, 88.0) && near(a.windows, 2.0), "{a:?}");
    assert!(near(b.walls, 90.0) && b.windows == 0.0, "{b:?}");
    assert!(a.roof == 0.0 && near(a.floor, 50.0));
    assert!(near(b.roof, 50.0) && b.floor == 0.0);
    // 24 degrees of difference.
    let fabric = (88.0 * 0.26 + 2.0 * 1.6 + 50.0 * 0.18) * 24.0;
    assert!(near(a.fabric, fabric), "{} {fabric}", a.fabric);
    assert!(near(a.air, 0.33 * 150.0 * 24.0));
    // Six degrees in summer, with the sun from the south.
    let warm = (88.0 * 0.26 + 2.0 * 1.6) * 6.0;
    let cooling = warm + 0.33 * 150.0 * 6.0 + 2.0 * 420.0 * 0.5 + 50.0 * 25.0;
    assert!(near(a.cooling(), cooling), "{} {cooling}", a.cooling());
}

#[test]
fn types_can_have_their_own_u_values_and_neighbours_do_not_count() {
    let (mut p, [lower, _], window) = building();
    let kind = p.doc.type_of(window).unwrap();
    let before = p
        .doc
        .room_loads(&BuildingModel::new(&p.doc), &Climate::default());
    p.doc
        .transact("U", |t| {
            let def = NewParameter::new("U-Value", DataType::Number, ParameterScope::Type);
            let u = t.add_project_parameter(def, &[Category::Windows])?;
            t.set_parameter(kind, u, Value::Number(0.8))
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let after = p.doc.room_loads(&model, &Climate::default());
    assert!(near(before[0].fabric - after[0].fabric, 2.0 * 0.8 * 24.0));

    // A wall across the middle leaves each side with its own outside.
    let (wall, level) = (p.doc.default_wall_type(), p.l1);
    let across = line(6000.0, -100.0, 6000.0, 5100.0);
    let across = WallPlacement::new(wall, level, across, WallExtent::Up(3000.0));
    p.wall(&across);
    let model = BuildingModel::new(&p.doc);
    let loads = p.doc.room_loads(&model, &Climate::default());
    let half = loads.iter().find(|l| l.room == Some(lower)).unwrap();
    // 5.9 m, 5 m and 5.9 m of it, by 3 m.
    assert!(near(half.walls + half.windows, 50.4), "{half:?}");
}

#[test]
fn senseless_climates_are_refused() {
    assert_eq!(Climate::default().problem(), None);
    let backwards = Climate {
        winter_inside: -10.0,
        ..Climate::default()
    };
    assert!(backwards.problem().is_some());
    let negative = Climate {
        wall: -1.0,
        ..Climate::default()
    };
    assert!(negative.problem().is_some());
}

#[test]
fn only_the_glass_of_curtain_walls_counts_as_windows() {
    let (mut p, [lower, _], _) = building();
    let built = BuildingModel::new(&p.doc);
    let walls = built.walls().iter();
    let mut walls = walls.filter(|(_, w)| {
        let g = &w.geometry;
        g.base_elevation < 1.0 && (g.centerline.start.y - 5100.0).abs() < 1.0
    });
    let north = *walls.next().expect("the north wall").0;
    let grid = CurtainGrid {
        width: 1500.0,
        height: 1500.0,
        mullion: 50.0,
    };
    p.doc
        .transact("Curtain", |t| {
            let kind = t.duplicate_type(t.default_wall_type(), "Curtain")?;
            t.set_curtain_grid(kind, Some(grid))?;
            t.change_type(north, kind)
        })
        .unwrap();
    let load = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        let loads = p.doc.room_loads(&model, &Climate::default());
        loads.into_iter().find(|l| l.room == Some(lower)).unwrap()
    };
    let glazed = load(&p);
    // The window in the south wall, and the north wall less its mullions.
    let north_glass = glazed.windows - 2.0;
    assert!(
        north_glass > 30.0 * 0.9 && north_glass < 30.0 * 0.98,
        "{glazed:?}"
    );
    assert!(near(glazed.walls + glazed.windows, 90.0), "{glazed:?}");
    p.doc
        .transact("Solid", |t| {
            t.edit_glazing(north, |g, size| {
                let at = Point2::new(size.x / 2.0, 750.0);
                g.set_panel(size, at, Panel::Solid)
            })
        })
        .unwrap();
    let solid = load(&p);
    let less = glazed.windows - solid.windows;
    assert!(less > 1.4 * 1.4 && less < 1.6 * 1.6, "{less}");
}
