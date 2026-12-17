mod common;

use std::f64::consts::{PI, TAU};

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

fn made(p: &Project) -> (EnergySettings, EnergyModel) {
    let settings = p.doc.energy();
    let model = p.doc.energy_model(&BuildingModel::new(&p.doc), &settings);
    (settings, model)
}

/// What encloses a space, with everything between it and others.
fn volume_of(model: &EnergyModel, room: ElementId) -> f64 {
    // By the divergence theorem, which only works if there are no gaps.
    let mut total = 0.0;
    for s in &model.surfaces {
        let way = match s.beyond {
            _ if s.space == room => 1.0,
            Beyond::Space(other) if other == room => -1.0,
            _ => continue,
        };
        let c = &s.corners;
        for i in 1..c.len() - 1 {
            let [a, b, d] = [c[0], c[i], c[i + 1]].map(|p| p.map(|v| v / 1000.0));
            let cross = [
                b[1] * d[2] - b[2] * d[1],
                b[2] * d[0] - b[0] * d[2],
                b[0] * d[1] - b[1] * d[0],
            ];
            total += way * (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0;
        }
    }
    total
}

#[test]
fn spaces_meet_in_the_middles_of_walls() {
    let (p, [lower, upper], window) = building();
    let (_, model) = made(&p);
    assert_eq!(model.spaces.len(), 2);
    assert!(near(model.spaces[0].area, 50.0) && near(model.spaces[0].volume, 150.0));
    // Four walls each, a ground floor, a roof and one floor between them.
    assert_eq!(model.surfaces.len(), 11);
    let of = |kind, beyond| {
        let all = model.surfaces.iter();
        all.filter(move |s| s.kind == kind && s.beyond == beyond)
    };
    let walls: f64 = of(SurfaceKind::Wall, Beyond::Outside).map(|s| s.area).sum();
    // 10.2 m by 5.2 m between the middles.
    assert!(near(walls, 2.0 * 30.8 * 3.0), "{walls}");
    let between: Vec<_> = of(SurfaceKind::Ceiling, Beyond::Space(upper)).collect();
    assert!(between.len() == 1 && between[0].space == lower);
    assert!(near(between[0].area, 10.2 * 5.2));
    assert_eq!(of(SurfaceKind::Floor, Beyond::Ground).count(), 1);
    assert_eq!(of(SurfaceKind::Ceiling, Beyond::Outside).count(), 1);
    for room in [lower, upper] {
        assert!(near(volume_of(&model, room), 10.2 * 5.2 * 3.0));
    }
    let south = model.surfaces.iter().find(|s| !s.openings.is_empty());
    let south = south.unwrap();
    assert!((south.azimuth - 180.0).abs() < 1e-6, "{}", south.azimuth);
    let hole = &south.openings[0];
    assert!(hole.element == window && near(hole.area, 2.0) && !hole.is_door);
    let middle = hole.corners.iter().map(|c| c[0]).sum::<f64>() / 4.0;
    assert!((middle - 5000.0).abs() < 1.0 && hole.corners[0][2] == 900.0);
}

#[test]
fn rooms_side_by_side_share_a_wall() {
    let (mut p, [left, upper], _) = building();
    let (kind, level) = (p.doc.default_wall_type(), p.l1);
    let across = line(6000.0, -100.0, 6000.0, 5100.0);
    p.wall(&WallPlacement::new(
        kind,
        level,
        across,
        WallExtent::Up(3000.0),
    ));
    let right = p.doc.transact("Room", |t| {
        let room = t.create_space(level, None, Point2::new(8000.0, 2500.0))?;
        t.set_parameter(room, BuiltIn::LimitOffset, Value::Length(3000.0))?;
        Ok(room)
    });
    let right = right.unwrap();
    let (_, model) = made(&p);
    let between = model.surfaces.iter();
    let between: Vec<_> = between
        .filter(|s| s.kind == SurfaceKind::Wall && matches!(s.beyond, Beyond::Space(_)))
        .collect();
    assert_eq!(between.len(), 1, "{between:?}");
    assert!(near(between[0].area, 5.2 * 3.0));
    assert!(
        between[0]
            .corners
            .iter()
            .all(|c| (c[0] - 6000.0).abs() < 1.0)
    );
    // The floor above is cut in two where they meet, and nothing leaks.
    assert!(near(volume_of(&model, left), 6.1 * 5.2 * 3.0));
    assert!(near(volume_of(&model, right), 4.1 * 5.2 * 3.0));
    assert!(near(volume_of(&model, upper), 10.2 * 5.2 * 3.0));
}

/// The closed form of the beam ratio for an upright surface facing south, from
/// Duffie and Beckman, rather than adding it up through the day.
#[test]
fn sun_on_a_south_wall_matches_the_formula() {
    let latitude = 51.5_f64;
    for (month, day, level) in [(0, 17.0, 0.7), (2, 75.0, 2.4), (5, 162.0, 5.2)] {
        let tilt = (23.45 * (TAU * (284.0 + day) / 365.0).sin()).to_radians();
        let phi = latitude.to_radians();
        let sunset = (-phi.tan() * tilt.tan()).acos();
        let turned = phi - PI / 2.0;
        let faced = sunset.min((-turned.tan() * tilt.tan()).acos());
        let up = phi.cos() * tilt.cos() * sunset.sin() + sunset * phi.sin() * tilt.sin();
        let on = turned.cos() * tilt.cos() * faced.sin() + faced * turned.sin() * tilt.sin();
        let above: f64 = 24.0 / PI * 1.367 * (1.0 + 0.033 * (TAU * day / 365.0).cos()) * up;
        let k = (level / above).clamp(0.3, 0.8);
        let share = match sunset.to_degrees() <= 81.4 {
            true => 1.391 - 3.560 * k + 4.189 * k * k - 2.137 * k * k * k,
            false => 1.311 - 3.022 * k + 3.427 * k * k - 1.821 * k * k * k,
        };
        let sky = level * share;
        let expected = (level - sky) * on / up + sky / 2.0 + level * 0.1;
        let found = upright_sun(latitude, month, level, 180.0);
        assert!(near(found, expected), "{month}: {found} {expected}");
    }
    // Morning and evening are alike, and north sees least.
    let facing = |a| upright_sun(latitude, 5, 5.2, a);
    assert!(near(facing(90.0), facing(270.0)));
    assert!(facing(0.0) < facing(90.0) && facing(0.0) < facing(180.0));
    // Turned over south of the equator.
    let south = upright_sun(-latitude, 11, 5.2, 0.0);
    assert!(south > upright_sun(-latitude, 11, 5.2, 180.0));
}

#[test]
fn a_year_matches_sums_done_by_hand() {
    let (mut p, [lower, _], _) = building();
    let mut settings = p.doc.energy();
    // Nothing but losses, at one temperature all year.
    settings.climate.gains = 0.0;
    settings.climate.solar_share = 0.0;
    settings.climate.winter_inside = 20.0;
    settings.temperatures = [10.0; 12];
    settings.hours = 168.0;
    p.doc
        .transact("Energy", |t| t.set_energy(settings))
        .unwrap();
    let (settings, model) = made(&p);
    let year = model.year(&settings);
    let walls = (30.8 * 3.0 - 2.0) * 0.26 + 2.0 * 1.6;
    let per_degree = walls + 53.04 * 0.18 + 0.33 * 150.0;
    let expected = per_degree * 10.0 * 8760.0 / 1000.0;
    let (_, heating, cooling) = *year.spaces.iter().find(|s| s.0 == lower).unwrap();
    assert!(near(heating, expected), "{heating} {expected}");
    assert_eq!(cooling, 0.0);

    // With as much gained as lost, the share used is a / (a + 1).
    let mut even = settings;
    even.climate.gains = per_degree * 10.0 / 50.0;
    let year = model.year(&even);
    let (_, heating, _) = *year.spaces.iter().find(|s| s.0 == lower).unwrap();
    let a = 1.0 + 165.0 * 50.0 / 3.6 / per_degree / 15.0;
    let left = expected * (1.0 - a / (a + 1.0));
    assert!((heating - left).abs() < expected * 0.01, "{heating} {left}");
}

#[test]
fn settings_are_saved_and_checked() {
    let (mut p, ..) = building();
    let settings = EnergySettings {
        created: true,
        latitude: -33.9,
        ..EnergySettings::default()
    };
    p.doc
        .transact("Energy", |t| t.set_energy(settings))
        .unwrap();
    let opened = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(opened.energy(), settings);
    for wrong in [
        EnergySettings {
            latitude: 91.0,
            ..settings
        },
        EnergySettings {
            hours: 169.0,
            ..settings
        },
        EnergySettings {
            storage: 0.0,
            ..settings
        },
        EnergySettings {
            north: f64::NAN,
            ..settings
        },
    ] {
        assert!(p.doc.transact("Energy", |t| t.set_energy(wrong)).is_err());
    }
    p.doc.undo(1);
    assert!(!p.doc.energy().created);
}

#[test]
fn only_the_glass_of_curtain_walls_lets_heat_and_sun_through() {
    let (mut p, [lower, _], _) = building();
    let grid = CurtainGrid {
        width: 1500.0,
        height: 1500.0,
        mullion: 50.0,
    };
    // The north wall of the lower storey is glazed.
    let built = BuildingModel::new(&p.doc);
    let walls = built.walls().iter();
    let mut walls = walls.filter(|(_, w)| {
        let g = &w.geometry;
        g.base_elevation < 1.0 && (g.centerline.start.y - 5100.0).abs() < 1.0
    });
    let north = *walls.next().expect("the north wall").0;
    p.doc
        .transact("Curtain", |t| {
            let kind = t.duplicate_type(t.default_wall_type(), "Curtain")?;
            t.set_curtain_grid(kind, Some(grid))?;
            t.change_type(north, kind)
        })
        .unwrap();
    let glass = |p: &Project| {
        let (_, model) = made(p);
        let all = model.surfaces.iter().filter(|s| s.space == lower);
        let all = all.flat_map(|s| &s.openings).filter(|o| o.element == north);
        all.map(|o| o.area).sum::<f64>()
    };
    let all = glass(&p);
    // Less the mullions, which are 50 mm wide.
    assert!(all > 10.2 * 3.0 * 0.9 && all < 10.2 * 3.0 * 0.98, "{all}");
    // A solid panel is wall.
    p.doc
        .transact("Solid", |t| {
            t.edit_glazing(north, |g, size| {
                let at = Point2::new(size.x / 2.0, 750.0);
                g.set_panel(size, at, Panel::Solid)
            })
        })
        .unwrap();
    let less = glass(&p);
    assert!(
        less < all - 1.4 * 1.4 && less > all - 1.6 * 1.6,
        "{all} {less}"
    );
}
