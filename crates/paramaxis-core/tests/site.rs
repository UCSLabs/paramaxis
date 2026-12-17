mod common;

use std::collections::BTreeSet;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn square(x: f64, y: f64, size: f64) -> Loop {
    vec![
        at(x, y),
        at(x + size, y),
        at(x + size, y + size),
        at(x, y + size),
    ]
}

/// Ground 20 m square that rises evenly from 0 in the west to `rise` in the east.
fn slope(p: &mut Project, rise: f64) -> ElementId {
    let (level, outline) = (p.l1, square(0.0, 0.0, 20_000.0));
    let spots = outline.iter().map(|c| (*c, c.x / 20_000.0 * rise));
    // Along the edges too, which are otherwise only guessed.
    let sides = (1..20).flat_map(|i| {
        let x = f64::from(i) * 1000.0;
        [0.0, 20_000.0].map(|y| (at(x, y), x / 20_000.0 * rise))
    });
    let ends = (1..20).flat_map(|i| {
        let y = f64::from(i) * 1000.0;
        [(at(0.0, y), 0.0), (at(20_000.0, y), rise)]
    });
    let spots = spots.chain(sides).chain(ends).collect();
    p.doc
        .transact("Ground", |t| t.create_terrain(level, outline, spots))
        .unwrap()
}

fn wall(p: &mut Project, from: Point2, to: Point2) -> ElementId {
    let mut placement = p.placement(WallExtent::Up(3000.0));
    placement.line = Line2::new(from, to);
    p.wall(&placement)
}

#[test]
fn ground_follows_its_heights() {
    let mut p = project();
    let ground = slope(&mut p, 2000.0);
    for (x, y) in [(5000.0, 7000.0), (12_345.0, 3210.0), (19_000.0, 19_000.0)] {
        let height = p.doc.ground_at(ground, at(x, y)).unwrap();
        assert!((height - x / 10.0).abs() < 1.0, "{height} at {x}");
    }
    assert_eq!(p.doc.ground_at(ground, at(-1.0, 0.0)), None);
    let model = BuildingModel::new(&p.doc);
    let shape = &model.components()[&ground];
    // Every triangle is a slope with the same top as its neighbours.
    for prism in &shape.prisms {
        for corner in &prism.outline {
            let top = prism.high + prism.rise_at(*corner);
            assert!((top - corner.x / 10.0).abs() < 1e-3, "{top} {corner:?}");
        }
    }
    // Contours each half metre run north to south, 5 m apart.
    let lines = &shape.symbol;
    assert!(!lines.is_empty());
    for line in lines {
        assert!((line.start.x - line.end.x).abs() < 1.0, "{line:?}");
        let across = line.start.x / 5000.0;
        assert!((across - across.round()).abs() < 1e-3, "{line:?}");
    }
    let total: f64 = lines.iter().map(|l| l.length()).sum();
    assert!(total >= 60_000.0 - 1.0, "{total}");
}

#[test]
fn raising_ground_takes_filling() {
    let mut p = project();
    let old = slope(&mut p, 0.0);
    let new = slope(&mut p, 1000.0);
    let cubic = 1e9;
    let (cut, fill) = p.doc.cut_and_fill(old, new).unwrap();
    assert!(
        cut.abs() < 1e-3 && (fill / cubic - 200.0).abs() < 1.0,
        "{fill}"
    );
    let (cut, fill) = p.doc.cut_and_fill(new, old).unwrap();
    assert!(
        fill.abs() < 1e-3 && (cut / cubic - 200.0).abs() < 1.0,
        "{cut}"
    );
    let l1 = p.l1;
    assert!(p.doc.cut_and_fill(old, l1).is_err());
}

#[test]
fn spots_replace_each_other_and_move_with_the_ground() {
    let mut p = project();
    let ground = slope(&mut p, 0.0);
    let spot = at(10_000.0, 10_000.0);
    for height in [500.0, 800.0] {
        p.doc
            .transact("Spot", |t| t.set_spot(ground, spot, height))
            .unwrap();
        assert!((p.doc.ground_at(ground, spot).unwrap() - height).abs() < 1e-6);
    }
    let ids = BTreeSet::from([ground]);
    p.doc
        .transact("Move", |t| {
            t.transform(&ids, &Transform::translation(5000.0, 0.0))
        })
        .unwrap();
    let height = p.doc.ground_at(ground, at(15_000.0, 10_000.0)).unwrap();
    assert!((height - 800.0).abs() < 1e-6);
    p.doc
        .transact("Offset", |t| {
            t.set_parameter(ground, BuiltIn::HeightOffset, Value::Length(-300.0))
        })
        .unwrap();
    let height = p.doc.ground_at(ground, at(15_000.0, 10_000.0)).unwrap();
    assert!((height - 500.0).abs() < 1e-6);
    assert_eq!(p.value(ground, BuiltIn::Area), Value::Area(4e8));
    let bad = p.doc.transact("Bad", |t| {
        t.set_parameter(ground, BuiltIn::ContourInterval, Value::Length(0.0))
    });
    assert!(bad.is_err());
}

#[test]
fn land_is_drawn_from_its_deeds() {
    let sides = read_bearings("30 @ 90\n20, 180°; 30 270\n20 0", 1000.0).unwrap();
    let (outline, gap) = boundary_from_bearings(at(0.0, 0.0), &sides).unwrap();
    assert!(gap < 1e-6 && outline.len() == 4, "{gap} {outline:?}");
    let mut p = project();
    let level = p.l1;
    let line = p
        .doc
        .transact("Land", |t| t.create_property_line(level, outline))
        .unwrap();
    match p.value(line, BuiltIn::Area) {
        Value::Area(area) => assert!((area - 6e8).abs() < 1.0),
        other => panic!("{other:?}"),
    }
    assert_eq!(p.doc.site_lines(level).len(), 4);
    // One side short: the rest is closed, and the gap is known.
    let sides = read_bearings("30 90; 20 180; 30 270", 1000.0).unwrap();
    let (outline, gap) = boundary_from_bearings(at(0.0, 0.0), &sides).unwrap();
    assert!((gap - 20_000.0).abs() < 1e-6 && outline.len() == 4);
    assert!(read_bearings("thirty 90", 1.0).is_err());
    assert!(read_bearings("30", 1.0).is_err());
}

#[test]
fn land_from_a_table_of_its_sides_can_be_opened_in_it_again() {
    use std::f64::consts::{FRAC_PI_2, PI};
    let mut p = project();
    let level = p.l1;
    // A plot 30 m by 20 m whose north side bows out as an arc of 25 m radius.
    let arc = Course {
        arc: Some(Bend {
            radius: 25_000.0,
            left: true,
        }),
        ..Course::line(30_000.0, 3.0 * FRAC_PI_2)
    };
    let sides = vec![
        Course::line(30_000.0, FRAC_PI_2),
        Course::line(20_000.0, 0.0),
        arc,
    ];
    let (line, gap) = p
        .doc
        .transact("Land", |t| {
            t.create_property_line_from(level, at(0.0, 0.0), sides.clone())
        })
        .unwrap();
    // The last side is closed for it.
    assert!((gap - 20_000.0).abs() < 1e-6, "{gap}");
    assert_eq!(p.doc.property_sides(line).unwrap(), sides);
    // Going west and turning left, it bows out to the north: more than 30 by 20.
    let area = match p.value(line, BuiltIn::Area) {
        Value::Area(area) => area,
        other => panic!("{other:?}"),
    };
    assert!(area > 6.5e8 && area < 7.5e8, "{area}");
    let lines = p.doc.site_lines(level);
    let north = lines
        .iter()
        .map(|(_, _, l)| l.start.y.max(l.end.y))
        .fold(0.0, f64::max);
    assert!((north - 24_967.0).abs() < 50.0, "{north}");

    // Changed in the table, it keeps its start.
    let square = vec![
        Course::line(10_000.0, FRAC_PI_2),
        Course::line(10_000.0, 0.0),
        Course::line(10_000.0, 3.0 * FRAC_PI_2),
        Course::line(10_000.0, PI),
    ];
    let gap = p
        .doc
        .transact("Table", |t| t.set_property_sides(line, square.clone()))
        .unwrap();
    assert!(gap < 1e-6);
    assert_eq!(p.doc.property_sides(line).unwrap(), square);
    // An arc too tight for its ends is refused.
    let tight = Course {
        arc: Some(Bend {
            radius: 1000.0,
            left: false,
        }),
        ..Course::line(10_000.0, 0.0)
    };
    let refused = p
        .doc
        .transact("Tight", |t| t.set_property_sides(line, vec![tight]));
    assert!(refused.is_err());

    // Turned a quarter, the table follows what is there, a side at a time.
    let ids = BTreeSet::from([line]);
    let turn = Transform::rotation(at(0.0, 0.0), FRAC_PI_2);
    p.doc
        .transact("Turn", |t| t.transform(&ids, &turn))
        .unwrap();
    let turned = p.doc.property_sides(line).unwrap();
    assert_eq!(turned.len(), 4);
    assert!((turned[0].length - 10_000.0).abs() < 1e-6);
    // East turned anticlockwise is north.
    assert!(turned[0].bearing.abs() < 1e-9 || (turned[0].bearing - 2.0 * PI).abs() < 1e-9);
    // Not a property line.
    assert!(p.doc.property_sides(level).is_err());
}

#[test]
fn the_way_goes_through_the_door() {
    let mut p = project();
    let l1 = p.l1;
    wall(&mut p, at(0.0, 0.0), at(10_000.0, 0.0));
    wall(&mut p, at(10_000.0, 0.0), at(10_000.0, 8000.0));
    wall(&mut p, at(10_000.0, 8000.0), at(0.0, 8000.0));
    wall(&mut p, at(0.0, 8000.0), at(0.0, 0.0));
    let middle = wall(&mut p, at(5000.0, 0.0), at(5000.0, 8000.0));
    let ends = [at(2000.0, 1000.0), at(8000.0, 1000.0)];
    let model = BuildingModel::new(&p.doc);
    assert_eq!(p.doc.way_between(&model, l1, ends), None);

    p.doc
        .transact("Door", |t| {
            starter::load_families(t, Category::Doors)?;
            let kind = t.types_in(Category::Doors)[0];
            let placement = OpeningPlacement {
                type_id: kind,
                host: middle,
                level: l1,
                along: 6000.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            };
            t.place_opening(&placement)
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let way = p.doc.way_between(&model, l1, ends).unwrap();
    assert_eq!((way[0], way[way.len() - 1]), (ends[0], ends[1]));
    let length: f64 = way
        .windows(2)
        .map(|w| Line2::new(w[0], w[1]).length())
        .sum();
    // To the door and back, as the crow flies, is 11.66 m.
    assert!((11_600.0..12_700.0).contains(&length), "{length} {way:?}");
    let path = p
        .doc
        .transact("Path", |t| t.create_travel(l1, way))
        .unwrap();
    match p.value(path, BuiltIn::WalkingTime) {
        Value::Number(seconds) => assert!((8.5..9.5).contains(&seconds), "{seconds}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn clashes_are_found_once_and_joins_are_not_clashes() {
    let mut p = project();
    let l1 = p.l1;
    let a = wall(&mut p, at(0.0, 0.0), at(6000.0, 0.0));
    wall(&mut p, at(6000.0, 0.0), at(6000.0, 6000.0));
    let duct = |p: &mut Project, y: [f64; 2], z: [f64; 2]| {
        let kind = p.doc.types_in(Category::Ducts)[0];
        let system = p.doc.systems()[0];
        let ends = [(at(3000.0, y[0]), z[0]), (at(3000.0, y[1]), z[1])];
        p.doc
            .transact("Duct", |t| {
                t.create_run(kind, l1, system, ends, [400.0, 250.0])
            })
            .unwrap()
    };
    let through = duct(&mut p, [-2000.0, 2000.0], [2000.0, 2000.0]);
    // Over the top of the wall, and up to its face.
    duct(&mut p, [-2000.0, 2000.0], [3500.0, 3500.0]);
    duct(&mut p, [100.0, 2000.0], [1000.0, 1000.0]);
    let walls = BTreeSet::from([Category::Walls]);
    let ducts = BTreeSet::from([Category::Ducts, Category::Walls]);
    let model = BuildingModel::new(&p.doc);
    let found = model.clashes(&p.doc, &walls, &ducts);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].pair, [a, through]);
    // 400 by 250 through a wall 200 thick.
    assert!((found[0].volume - 400.0 * 250.0 * 200.0).abs() < 1.0);
    assert!((found[0].elevation - 2000.0).abs() < 1.0);
    // One that slopes over the wall passes through only where it is.
    let mut p = project();
    wall(&mut p, at(0.0, 0.0), at(6000.0, 0.0));
    let l1 = p.l1;
    let kind = p.doc.types_in(Category::Ducts)[0];
    let system = p.doc.systems()[0];
    let ends = [(at(3000.0, -100.0), 3300.0), (at(3000.0, 9000.0), 300.0)];
    p.doc
        .transact("Duct", |t| {
            t.create_run(kind, l1, system, ends, [200.0, 200.0])
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    assert_eq!(model.clashes(&p.doc, &walls, &ducts), vec![]);
}

#[test]
fn runs_that_lead_nowhere_are_faults() {
    let mut p = project();
    let l1 = p.l1;
    let kind = p.doc.types_in(Category::Ducts)[0];
    let system = p.doc.systems()[0];
    let mut run = |a: (f64, f64), b: (f64, f64)| {
        let ends = [(at(a.0, a.1), 2700.0), (at(b.0, b.1), 2700.0)];
        p.doc
            .transact("Duct", |t| {
                t.create_run(kind, l1, system, ends, [400.0, 250.0])
            })
            .unwrap()
    };
    let first = run((0.0, 0.0), (4000.0, 0.0));
    let second = run((4000.0, 0.0), (4000.0, 4000.0));
    let alone = run((0.0, 9000.0), (4000.0, 9000.0));
    let model = BuildingModel::new(&p.doc);
    let faults = p.doc.faults(&model);
    let of = |id| faults.iter().find(|f| f.element == id).unwrap();
    assert_eq!(faults.len(), 3, "{faults:?}");
    assert!(of(first).problem.starts_with("one end"));
    assert!(of(second).problem.starts_with("one end"));
    assert!(of(alone).problem.starts_with("neither"));
}

fn volume(p: &Project, id: ElementId, b: BuiltIn) -> f64 {
    match p.value(id, b) {
        Value::Volume(v) => v / 1e9,
        other => panic!("{other:?}"),
    }
}

/// The height of the top of some ground as built, or `None` where there is none.
fn top_at(model: &BuildingModel, ground: ElementId, at: Point2) -> Option<f64> {
    let inside = |outline: &[Point2]| {
        let next = outline.iter().cycle().skip(1);
        let mut sides = outline.iter().zip(next);
        sides.all(|(a, b)| (b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x) >= 0.0)
    };
    let prisms = model.components()[&ground].prisms.iter();
    let mut here = prisms.filter(|p| inside(&p.outline));
    here.next().map(|p| p.high + p.rise_at(at))
}

#[test]
fn basements_are_dug_out() {
    let mut p = project();
    // From nothing in the west to 2 m up in the east.
    let ground = slope(&mut p, 2000.0);
    let (l1, kind) = (p.l1, p.doc.types_in(Category::Floors)[0]);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    assert_eq!(volume(&p, ground, BuiltIn::Excavation), 0.0);
    // Its underside is level with L1, so half of the slope is over it.
    let floor = p
        .doc
        .transact("Floor", |t| {
            t.create_slab(kind, l1, 200.0, vec![square(5000.0, 5000.0, 10_000.0)])
        })
        .unwrap();
    let changes = p.doc.take_changes();
    let touched = model.update(&p.doc, Some(&changes));
    assert!(touched.contains(&ground));
    // 10 m by 10 m, from half a metre to the whole metre that the ground is deep.
    let dug = volume(&p, ground, BuiltIn::Excavation);
    assert!((dug - 87.5).abs() < 0.01, "{dug}");
    let top = |at| top_at(&model, ground, at).map(f64::round);
    assert_eq!(top(at(10_100.0, 10_200.0)), None, "deeper than the ground");
    assert_eq!(top(at(6000.0, 10_200.0)), Some(0.0));
    assert_eq!(top(at(2010.0, 10_200.0)), Some(201.0));
    assert_eq!(model.components(), BuildingModel::new(&p.doc).components());
    // Contours stop at its edge: of those at 5, 10, 15 and 20 m, the one through
    // the middle loses 10 of its 20 m, and those at each side may count as in or out.
    let lines = &model.components()[&ground].symbol;
    let along = lines.iter().filter(|l| (l.start.x - 10_000.0).abs() < 1.0);
    let along: f64 = along.map(|l| l.length()).sum();
    assert!((along - 10_000.0).abs() < 1.0, "{along}");

    // A footing under it goes deeper, and a floor up in the air does nothing.
    p.doc
        .transact("Floor", |t| {
            t.create_slab(kind, l1, 5000.0, vec![square(0.0, 0.0, 20_000.0)])
        })
        .unwrap();
    assert!((volume(&p, ground, BuiltIn::Excavation) - dug).abs() < 1e-6);
    p.set(ground, BuiltIn::Excavated, Value::YesNo(false))
        .unwrap();
    assert_eq!(volume(&p, ground, BuiltIn::Excavation), 0.0);
    p.set(ground, BuiltIn::Excavated, Value::YesNo(true))
        .unwrap();
    p.doc.transact("Delete", |t| t.delete(floor)).unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert_eq!(model.dug_from(ground), 0.0);
    assert_eq!(model.components(), BuildingModel::new(&p.doc).components());
}

#[test]
fn overlapping_holes_are_dug_once() {
    let mut p = project();
    let ground = slope(&mut p, 0.0);
    let (l1, kind) = (p.l1, p.doc.types_in(Category::Floors)[0]);
    p.set(ground, BuiltIn::GroundDepth, Value::Length(5000.0))
        .unwrap();
    p.doc
        .transact("Floors", |t| {
            // Undersides 1 m and 2 m down, overlapping by half.
            t.create_slab(kind, l1, -800.0, vec![square(2000.0, 2000.0, 4000.0)])?;
            t.create_slab(kind, l1, -1800.0, vec![square(4000.0, 2000.0, 4000.0)])
        })
        .unwrap();
    let dug = volume(&p, ground, BuiltIn::Excavation);
    assert!((dug - (16.0 * 2.0 + 8.0)).abs() < 0.01, "{dug}");
}

#[test]
fn buildings_are_made_from_masses() {
    let mut p = project();
    let l1 = p.l1;
    let outline = square(0.0, 0.0, 10_000.0);
    let mass = p
        .doc
        .transact("Mass", |t| t.create_mass(l1, outline, 6000.0))
        .unwrap();
    assert_eq!(p.value(mass, BuiltIn::GrossFloorArea), Value::Area(2e8));
    assert_eq!(volume(&p, mass, BuiltIn::Volume), 600.0);
    let of = |p: &Project, c| p.doc.types_in(c)[0];
    let (floor, roof) = (of(&p, Category::Floors), of(&p, Category::Roofs));
    let wall = p.doc.default_wall_type();
    let made = p
        .doc
        .transact("Building", |t| {
            Ok([
                t.slabs_from_mass(mass, floor)?,
                t.slabs_from_mass(mass, roof)?,
                t.walls_from_mass(mass, wall)?,
            ])
        })
        .unwrap();
    assert_eq!(made.each_ref().map(Vec::len), [2, 1, 4]);
    let model = BuildingModel::new(&p.doc);
    assert_eq!(model.slabs()[&made[1][0]].bottom, 6000.0);
    // The outsides of the walls are on the faces of the mass.
    for id in &made[2] {
        let face = model.walls()[id].geometry.exterior_face;
        for q in face.points() {
            let on = |v: f64| v.abs() < 1e-6 || (v - 10_000.0).abs() < 1e-6;
            assert!(on(q.x) || on(q.y), "{q:?}");
        }
        let [a, b] = [face.start, face.end];
        assert!(
            (a.x - b.x).abs() < 1e-6 && on_edge(a.x) || (a.y - b.y).abs() < 1e-6 && on_edge(a.y)
        );
    }
    assert!(model.components().contains_key(&mass));
    p.doc.hide_masses(true);
    assert!(!BuildingModel::new(&p.doc).components().contains_key(&mass));
    assert!(
        p.set(mass, BuiltIn::MassHeight, Value::Length(0.0))
            .is_err()
    );
}

fn on_edge(v: f64) -> bool {
    v.abs() < 1e-6 || (v - 10_000.0).abs() < 1e-6
}

#[test]
fn areas_of_ground_follow_it_and_contours_say_their_heights() {
    let mut p = project();
    let ground = slope(&mut p, 2000.0);
    let brick = p
        .doc
        .transact("Material", |t| t.add_material("Paving"))
        .unwrap();
    let color = p.doc.material(brick).unwrap().coat.color;
    let path = square(3000.0, 3000.0, 6000.0);
    let area = p
        .doc
        .transact("Area", |t| t.create_ground_area(ground, path, Some(brick)))
        .unwrap();
    assert_eq!(
        p.value(area, BuiltIn::GroundMaterial),
        Value::Material(Some(brick))
    );
    assert!(matches!(p.value(area, BuiltIn::Area), Value::Area(a) if (a - 36e6).abs() < 1.0));
    let tops = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        let shape = model.components()[&area].clone();
        let covered: f64 = shape
            .prisms
            .iter()
            .map(|q| {
                let o = &q.outline;
                let sum: f64 = (0..o.len())
                    .map(|i| {
                        let (a, b) = (o[i], o[(i + 1) % o.len()]);
                        a.x * b.y - b.x * a.y
                    })
                    .sum();
                sum / 2.0
            })
            .sum();
        assert!((covered - 36e6).abs() < 1000.0, "{covered}");
        let corners = shape.prisms.iter().flat_map(|q| {
            assert_eq!(q.color, color);
            q.outline.iter().map(move |c| (c.x, q.high + q.rise_at(*c)))
        });
        corners.collect::<Vec<_>>()
    };
    // Just over the ground, wherever it is.
    for (x, top) in tops(&p) {
        assert!((top - (x / 10.0 + 20.0)).abs() < 1e-3, "{top} at {x}");
    }
    p.set(ground, BuiltIn::HeightOffset, Value::Length(500.0))
        .unwrap();
    for (x, top) in tops(&p) {
        assert!((top - (x / 10.0 + 520.0)).abs() < 1e-3, "{top} at {x}");
    }
    p.set(ground, BuiltIn::HeightOffset, Value::Length(0.0))
        .unwrap();

    // Contours each half metre, crossed every 5 m.
    let labels = p
        .doc
        .transact("Labels", |t| {
            t.create_contour_labels(ground, [at(1000.0, 10_000.0), at(19_000.0, 12_000.0)])
        })
        .unwrap();
    let said = p.doc.contour_labels(labels);
    let heights: Vec<_> = said.iter().map(|(_, _, z)| z.round()).collect();
    assert_eq!(heights, [500.0, 1000.0, 1500.0]);
    for (place, angle, z) in &said {
        assert!((place.x - z * 10.0).abs() < 1.0, "{place:?}");
        assert!(
            (angle.abs() - std::f64::consts::FRAC_PI_2).abs() < 1e-6,
            "{angle}"
        );
    }
    let short = p.doc.transact("Labels", |t| {
        t.create_contour_labels(ground, [at(0.0, 0.0), at(0.0, 0.0)])
    });
    assert!(short.is_err());

    // They go with the ground.
    p.doc.transact("Delete", |t| t.delete(ground)).unwrap();
    assert!(p.doc.category(area).is_err() && p.doc.category(labels).is_err());
}

#[test]
fn walls_stand_on_the_ground() {
    let mut p = project();
    let ground = slope(&mut p, 2000.0);
    let along = wall(&mut p, at(2000.0, 10_000.0), at(18_000.0, 10_000.0));
    let across = wall(&mut p, at(10_000.0, 2000.0), at(10_000.0, 18_000.0));
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    assert_eq!(p.doc.ground_under_wall(along), [ground]);
    p.doc
        .transact("Stand", |t| {
            t.attach_base(along, Some(ground))?;
            t.attach_base(across, Some(ground))
        })
        .unwrap();
    // Up the slope, as the ground is under its middle.
    let shape = p.doc.wall_shape(along).unwrap();
    for (x, z) in [(0.0, 200.0), (8000.0, 1000.0), (16_000.0, 1800.0)] {
        assert!(
            (shape.foot_at(x) - z).abs() < 2.0,
            "{} at {x}",
            shape.foot_at(x)
        );
    }
    // Across it, level, and as low as the ground is on its lower side.
    let shape = p.doc.wall_shape(across).unwrap();
    let low = 1000.0 - 100.0 / 10.0;
    for y in [0.0, 8000.0, 16_000.0] {
        assert!(
            (shape.foot_at(y) - low).abs() < 2.0,
            "{} at {y}",
            shape.foot_at(y)
        );
    }
    // It follows the ground when that changes, also when only what changed is
    // looked at.
    let changed = p.doc.take_changes();
    model.update(&p.doc, Some(&changed));
    assert_eq!(model.walls()[&along], p.doc.wall_shape(along).unwrap());
    p.doc
        .transact("Raise", |t| {
            t.set_spot(ground, at(10_000.0, 10_000.0), 3000.0)
        })
        .unwrap();
    let changed = p.doc.take_changes();
    model.update(&p.doc, Some(&changed));
    assert_eq!(model.walls()[&along], p.doc.wall_shape(along).unwrap());
    assert!(model.walls()[&along].foot_at(8000.0) > 2000.0);
    // Saved, and let go of when the ground goes.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.stands_on(along).unwrap(), Some(ground));
    p.doc.transact("Delete", |t| t.delete(ground)).unwrap();
    assert_eq!(p.doc.stands_on(along).unwrap(), None);
    let floor = p.doc.levels()[0];
    let refused = p.doc.transact("No", |t| t.attach_base(along, Some(floor)));
    assert!(refused.is_err());
}
