mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn kind(p: &Project, category: Category, name: &str) -> ElementId {
    let types = p.doc.types_in(category).into_iter();
    let mut named = types.filter(|t| p.doc.name(*t).unwrap().starts_with(name));
    named.next().unwrap_or_else(|| panic!("no {name}"))
}

fn shape(p: &Project, id: ElementId) -> ComponentShape {
    BuildingModel::new(&p.doc).components()[&id].clone()
}

fn number(p: &Project, id: ElementId, b: BuiltIn) -> f64 {
    let model = BuildingModel::new(&p.doc);
    let all = p
        .doc
        .common_parameters(&BTreeSet::from([id]), Some(&model))
        .unwrap();
    match all
        .into_iter()
        .find(|q| q.name == b.name())
        .unwrap()
        .value
        .unwrap()
    {
        Value::Length(v) | Value::Number(v) | Value::Volume(v) => v,
        Value::Integer(v) => v as f64,
        other => panic!("{other:?}"),
    }
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

#[test]
fn beams_hang_from_their_line_and_weigh_what_they_should() {
    let mut p = project();
    let ub = kind(&p, Category::StructuralFraming, "UB 305");
    let l2 = p.l2;
    let beam = p.doc.transact("Beam", |t| {
        t.create_beam(ub, l2, line(0.0, 0.0, 6000.0, 0.0), [0.0; 2])
    });
    let beam = beam.unwrap();
    let built = shape(&p, beam);
    assert_eq!(built.prisms.len(), 3, "two flanges and a web");
    let (low, high) = built.extent();
    near(high, 3000.0, 1e-9);
    near(low, 3000.0 - 303.4, 1e-9);
    // Published as 40.3 kg/m, which counts the root radius.
    near(number(&p, beam, BuiltIn::Weight) / 6.0, 39.8, 0.6);

    p.set(
        beam,
        BuiltIn::ZJustification,
        Value::Choice("Center".into()),
    )
    .unwrap();
    near(shape(&p, beam).extent().1, 3000.0 + 151.7, 1e-9);
    assert!(
        p.set(
            beam,
            BuiltIn::ZJustification,
            Value::Choice("Sideways".into())
        )
        .is_err()
    );
    p.set(beam, BuiltIn::StartExtension, Value::Length(-100.0))
        .unwrap();
    near(number(&p, beam, BuiltIn::Length), 5900.0, 1e-9);
    assert!(
        p.set(beam, BuiltIn::EndExtension, Value::Length(-6000.0))
            .is_err()
    );
    // A change to the type reaches it, if it makes sense.
    p.set(ub, BuiltIn::Height, Value::Length(400.0)).unwrap();
    near(shape(&p, beam).extent().1, 3200.0, 1e-9);
    assert!(
        p.set(ub, BuiltIn::WebThickness, Value::Length(500.0))
            .is_err()
    );

    // A brace: 3 m across and 4 m up makes 5.
    let sloped = p.doc.transact("Brace", |t| {
        t.create_beam(ub, p.l1, line(0.0, 0.0, 3000.0, 0.0), [0.0, 4000.0])
    });
    near(number(&p, sloped.unwrap(), BuiltIn::Length), 5000.0, 1e-9);
    // The right way round whichever way it is drawn.
    let arc = Line2::arc(at(0.0, 9000.0), at(6000.0, 9000.0), 0.4);
    let arc = p
        .doc
        .transact("Arc", |t| t.create_beam(ub, l2, arc, [0.0; 2]))
        .unwrap();
    assert!(shape(&p, arc).prisms.len() > 9);
}

#[test]
fn columns_run_between_levels() {
    let mut p = project();
    let round = kind(&p, Category::StructuralColumns, "Concrete 450");
    let top = TopConstraint::Level {
        level: p.l2,
        offset: 0.0,
    };
    let column = p.doc.transact("Column", |t| {
        t.create_post(round, p.l1, top, at(0.0, 0.0), 0.0)
    });
    let column = column.unwrap();
    assert_eq!(shape(&p, column).extent(), (0.0, 3000.0));
    near(number(&p, column, BuiltIn::Volume) / 1e9, 0.4771, 1e-3);
    p.doc
        .transact("Level", |t| t.move_level(p.l2, 3500.0))
        .unwrap();
    assert_eq!(shape(&p, column).extent().1, 3500.0);
    // It keeps its height when the level goes.
    p.doc.transact("Delete", |t| t.delete(p.l2)).unwrap();
    assert_eq!(shape(&p, column).extent().1, 3500.0);
}

#[test]
fn grids_set_out_columns_and_beams() {
    let mut p = project();
    let grids = p.doc.transact("Grids", |t| {
        let mut grids = BTreeSet::new();
        for x in [0.0, 6000.0, 12_000.0] {
            grids.insert(t.create_grid(None, line(x, -1000.0, x, 6000.0))?);
        }
        for y in [0.0, 5000.0] {
            grids.insert(t.create_grid(None, line(-1000.0, y, 13_000.0, y))?);
        }
        Ok(grids)
    });
    let grids = grids.unwrap();
    let uc = kind(&p, Category::StructuralColumns, "UC 203");
    let ub = kind(&p, Category::StructuralFraming, "UB 305");
    let top = TopConstraint::Unconnected { height: 3000.0 };
    let (columns, beams) = p
        .doc
        .transact("Frame", |t| {
            let columns = t.create_posts_at_grids(uc, p.l1, top, &grids)?;
            Ok((columns, t.create_beams_on_grids(ub, p.l2, &grids)?))
        })
        .unwrap();
    assert_eq!((columns.len(), beams.len()), (6, 7));

    // A bay between them can be filled, and its joists are no further apart
    // than they should be.
    let joist = kind(&p, Category::BeamSystems, "Timber");
    let l2 = p.l2;
    let fill = |t: &mut Transaction<'_>, x: f64| {
        t.create_beam_system(joist, l2, at(x, 2500.0), 0.0, 400.0)
    };
    let system = p.doc.transact("System", |t| fill(t, 3000.0)).unwrap();
    // 5 m at 400 is 13 gaps, so 12 joists.
    assert_eq!(number(&p, system, BuiltIn::Quantity), 12.0);
    near(
        number(&p, system, BuiltIn::TotalLength),
        // Each stops at the sides of the beams, 165 mm wide, that hold it.
        12.0 * (6000.0 - 165.0),
        1e-6,
    );
    // A symbol says what they are, beside an arrow along them.
    assert_eq!(p.doc.way_under(l2, at(3000.0, 2500.0)), Some(system));
    let way = Draft::Way {
        of: system,
        at: at(3000.0, 2500.0),
    };
    let shown = p.doc.drawn(p.doc.views()[0].0, &way, None).unwrap();
    let (place, says) = shown.label.unwrap();
    assert!(
        says.starts_with("Timber") && says.ends_with(" at 400"),
        "{says}"
    );
    assert!(place.y > 2600.0 && shown.lines.len() == 1);
    p.set(
        system,
        BuiltIn::Rotation,
        Value::Angle(std::f64::consts::FRAC_PI_2),
    )
    .unwrap();
    assert_eq!(number(&p, system, BuiltIn::Quantity), 14.0);
    near(
        number(&p, system, BuiltIn::TotalLength),
        14.0 * (5000.0 - 165.0),
        1e-3,
    );
    assert!(p.doc.transact("No", |t| fill(t, 20_000.0)).is_err());
}

#[test]
fn trusses_have_chords_and_webs() {
    let mut p = project();
    let pratt = kind(&p, Category::Trusses, "Pratt");
    let warren = kind(&p, Category::Trusses, "Warren");
    let along = line(0.0, 0.0, 12_000.0, 0.0);
    let (a, b) = p
        .doc
        .transact("Truss", |t| {
            Ok((
                t.create_truss(pratt, p.l2, along)?,
                t.create_truss(warren, p.l2, along)?,
            ))
        })
        .unwrap();
    // Four walls to each tube: two chords, eight diagonals, and nine verticals.
    assert_eq!(shape(&p, a).prisms.len(), 4 * (2 + 8 + 9));
    assert_eq!(shape(&p, b).prisms.len(), 4 * (2 + 8));
    for id in [a, b] {
        let (low, high) = shape(&p, id).extent();
        assert!(
            low >= 3000.0 - 60.0 && high <= 4500.0 + 60.0,
            "{low} {high}"
        );
    }
    p.set(pratt, BuiltIn::Panels, Value::Integer(4)).unwrap();
    assert_eq!(shape(&p, a).prisms.len(), 4 * (2 + 4 + 5));
    assert!(p.set(pratt, BuiltIn::Panels, Value::Integer(0)).is_err());
}

#[test]
fn footings_bars_and_plates_follow_what_they_belong_to() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let strip = kind(&p, Category::Foundations, "Strip");
    let bar = kind(&p, Category::Rebar, "H12");
    let uc = kind(&p, Category::StructuralColumns, "UC 203");
    let base = kind(&p, Category::Connections, "Base");
    let end = kind(&p, Category::Connections, "End");
    let up = TopConstraint::Unconnected { height: 3000.0 };
    let (footing, bars, column, plate) = p
        .doc
        .transact("Things", |t| {
            let footing = t.create_strip(strip, wall)?;
            let bars = t.create_rebar(bar, footing, 200.0, 50.0)?;
            let column = t.create_post(uc, p.l1, up, at(9000.0, 0.0), 0.0)?;
            Ok((footing, bars, column, t.create_connection(base, column, 0)?))
        })
        .unwrap();
    assert_eq!(shape(&p, footing).extent(), (-250.0, 0.0));
    near(
        number(&p, footing, BuiltIn::Volume) / 1e9,
        5.0 * 0.6 * 0.25,
        1e-9,
    );
    // Four along at no more than 200 in 488 mm, and 26 across 4888 mm.
    assert_eq!(number(&p, bars, BuiltIn::Quantity), 4.0 + 26.0);

    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc
        .transact("Wall", |t| {
            t.set_wall_line(wall, line(0.0, 0.0, 8000.0, 0.0))
        })
        .unwrap();
    let changes = p.doc.take_changes();
    let touched = model.update(&p.doc, Some(&changes));
    assert!(touched.contains(&footing) && touched.contains(&bars));
    let reach = |id| {
        let parts = model.components()[&id].prisms.iter();
        parts
            .flat_map(|q| &q.outline)
            .map(|q| q.x)
            .fold(f64::MIN, f64::max)
    };
    near(reach(footing), 8000.0, 1e-9);
    near(reach(bars), 7950.0, 1e-9);

    // Copies bring them along, but nothing can be there twice.
    let copies = p.doc.transact("Copy", |t| {
        t.copy(
            &BTreeSet::from([wall, column, bars]),
            &Transform::translation(0.0, 5000.0),
        )
    });
    assert_eq!(copies.unwrap().len(), 5);
    assert!(
        p.doc
            .transact("No", |t| t.create_strip(strip, wall))
            .is_err()
    );
    assert!(
        p.doc
            .transact("No", |t| t.create_connection(base, column, 0))
            .is_err()
    );
    assert!(
        p.doc
            .transact("No", |t| t.create_connection(end, column, 0))
            .is_err()
    );
    let gone = p
        .doc
        .transact("Delete", |t| t.delete(wall))
        .unwrap()
        .deleted;
    assert_eq!(gone, [wall, footing, bars]);
    // Taking down the column takes down its plate.
    let phases = p.doc.phases();
    p.doc
        .transact("Out", |t| t.set_phases(column, phases[0], Some(phases[1])))
        .unwrap();
    assert!(!BuildingModel::new(&p.doc).components().contains_key(&plate));
}

#[test]
fn bars_keep_their_cover_and_miss_the_holes() {
    let mut p = project();
    let bar = kind(&p, Category::Rebar, "H12");
    let wall = p.wall_to_l2();
    let floor = p.doc.types_in(Category::Floors)[0];
    let concrete = kind(&p, Category::StructuralColumns, "Concrete 400");
    let beam = kind(&p, Category::StructuralFraming, "Concrete");
    let steel = kind(&p, Category::StructuralFraming, "UB");
    let square = |a: f64, b: f64| vec![at(a, a), at(b, a), at(b, b), at(a, b)];
    let up = TopConstraint::Unconnected { height: 3000.0 };
    let made = p
        .doc
        .transact("Things", |t| {
            t.create_wall_opening(wall, p.l1, 2500.0, 1000.0, [1000.0, 1000.0])?;
            let slab = t.create_slab(
                floor,
                p.l1,
                0.0,
                vec![square(0.0, 4000.0), square(1500.0, 2500.0)],
            )?;
            let column = t.create_post(concrete, p.l1, up, at(9000.0, 0.0), 0.3)?;
            let beam = t.create_beam(beam, p.l2, line(0.0, 0.0, 6000.0, 0.0), [0.0; 2])?;
            [wall, slab, column, beam]
                .into_iter()
                .map(|host| Ok((host, t.create_rebar(bar, host, 150.0, 30.0)?)))
                .collect::<Result<Vec<_>>>()
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    for (host, bars) in &made {
        let parts = &model.components()[bars];
        assert!(parts.prisms.len() > 20, "{}", parts.prisms.len());
        let (low, high) = parts.extent();
        let (bottom, top) = match model.walls().get(host) {
            Some(w) => (w.geometry.base_elevation, w.geometry.top_elevation),
            None => match model.slabs().get(host) {
                Some(s) => (s.bottom, s.top),
                None => model.components()[host].extent(),
            },
        };
        assert!(
            low >= bottom + 29.9 && high <= top - 29.9,
            "{low} {high} in {bottom} {top}"
        );
    }
    let outlines = |i: usize| {
        let parts = model.components()[&made[i].1].prisms.iter();
        parts
            .map(|q| (q.outline.clone(), q.low))
            .collect::<Vec<_>>()
    };
    // Nothing in the slab comes within 30 mm of the edges of the hole.
    let hole = 1470.1..2529.9;
    for (outline, _) in outlines(1) {
        let inside = |q: &Point2| hole.contains(&q.x) && hole.contains(&q.y);
        assert!(!outline.iter().any(inside), "{outline:?}");
    }
    // Nor in the wall of those of its opening.
    for (outline, low) in outlines(0) {
        let middle = outline.iter().map(|q| q.x).sum::<f64>() / outline.len() as f64;
        let short = outline.iter().all(|q| (q.x - middle).abs() < 20.0);
        if short && (1971.0..3029.0).contains(&middle) {
            assert!(!(971.0..2029.0).contains(&low), "{middle} {low}");
        }
    }
    let weight = number(&p, made[1].1, BuiltIn::Weight);
    let length = number(&p, made[1].1, BuiltIn::TotalLength);
    near(weight / (length / 1000.0), 0.888, 0.001);

    let bad = |p: &mut Project, host, cover: f64| {
        p.doc
            .transact("No", |t| t.create_rebar(bar, host, 150.0, cover))
            .unwrap_err()
            .to_string()
    };
    let ub = p.doc.transact("UB", |t| {
        t.create_beam(steel, p.l2, line(0.0, 9.0, 600.0, 9.0), [0.0; 2])
    });
    assert!(bad(&mut p, ub.unwrap(), 30.0).contains("concrete"));
    let thin = p.wall(&WallPlacement {
        line: line(0.0, 9000.0, 5000.0, 9000.0),
        ..p.placement(WallExtent::Up(2000.0))
    });
    assert!(bad(&mut p, thin, 95.0).contains("too thin"));
}

#[test]
fn plates_go_at_the_ends_of_beams() {
    let mut p = project();
    let ub = kind(&p, Category::StructuralFraming, "UB 457");
    let beam = p.doc.transact("Beam", |t| {
        t.create_beam(ub, p.l2, line(0.0, 0.0, 6000.0, 0.0), [0.0; 2])
    });
    let beam = beam.unwrap();
    let (end, fin) = (
        kind(&p, Category::Connections, "End"),
        kind(&p, Category::Connections, "Fin"),
    );
    let (a, b) = p
        .doc
        .transact("Plates", |t| {
            Ok((
                t.create_connection(end, beam, 0)?,
                t.create_connection(fin, beam, 1)?,
            ))
        })
        .unwrap();
    let xs = |p: &Project, id| {
        let built = shape(p, id);
        let x = built.prisms.iter().flat_map(|q| &q.outline).map(|q| q.x);
        let range = x.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        (range, built.prisms.len())
    };
    // A plate and two columns of five bolts, right at the start.
    let ((from, to), parts) = xs(&p, a);
    assert!(from < 0.0 && to < 50.0);
    assert_eq!(parts, 1 + 10);
    let ((from, to), parts) = xs(&p, b);
    assert!(from >= 5899.0 && to <= 6000.1, "{from} {to}");
    assert_eq!(parts, 1 + 5);
    let text = p.doc.to_file();
    assert_eq!(Document::from_file(&text).unwrap().to_file(), text);
}

#[test]
fn symbols_show_which_way_things_span() {
    use std::f64::consts::{FRAC_PI_2, PI};
    let mut p = project();
    let (l1, view) = (p.l1, p.doc.views()[0].0);
    let floor = p.doc.types_in(Category::Floors)[0];
    // Wider than it is deep, with a hole to the right.
    let of = |x: f64, y: f64, w: f64, d: f64| {
        vec![at(x, y), at(x + w, y), at(x + w, y + d), at(x, y + d)]
    };
    let loops = vec![
        of(0.0, 0.0, 9000.0, 5000.0),
        of(6000.0, 2000.0, 1000.0, 1000.0),
    ];
    let slab = p
        .doc
        .transact("Floor", |t| t.create_slab(floor, l1, 0.0, loops))
        .unwrap();
    assert_eq!(p.doc.way_under(l1, at(2000.0, 1000.0)), Some(slab));
    assert_eq!(p.doc.way_under(l1, at(6500.0, 2500.0)), None);
    assert_eq!(p.doc.way_under(p.l2, at(2000.0, 1000.0)), None);
    // The shorter way, unless it is told.
    let (turn, both) = p.doc.floor_span(slab).unwrap();
    assert!((turn - FRAC_PI_2).abs() < 1e-9 && !both);
    let way = Draft::Way {
        of: slab,
        at: at(2000.0, 1000.0),
    };
    let id = p
        .doc
        .transact("Way", |t| t.create_draft(view, way))
        .unwrap();
    let drawn = |p: &Project, id| {
        let draft = p.doc.draft(id).unwrap();
        p.doc
            .drawn(view, draft, Some(&BuildingModel::new(&p.doc)))
            .unwrap()
    };
    let shaft = |drawn: &Drawn, i: usize| [drawn.lines[i].0[1], drawn.lines[i].0[2]];
    let [a, b] = shaft(&drawn(&p, id), 0);
    near(a.x, 2000.0, 1e-6);
    near(b.x, 2000.0, 1e-6);
    // A little in from both edges.
    assert!(
        a.y > 0.0 && a.y < 600.0 && b.y > 4400.0 && b.y < 5000.0,
        "{a:?} {b:?}"
    );
    p.set(slab, BuiltIn::SpansBothWays, Value::YesNo(true))
        .unwrap();
    assert_eq!(drawn(&p, id).lines.len(), 2);
    // It turns with the floor once it is told, and still reads from the left.
    p.set(slab, BuiltIn::SpanDirection, Value::Angle(PI))
        .unwrap();
    assert!(p.doc.floor_span(slab).unwrap().0.abs() < 1e-9);
    let by = Transform::rotation(at(0.0, 0.0), 0.4);
    p.doc
        .transact("Turn", |t| t.transform(&[slab].into(), &by))
        .unwrap();
    near(p.doc.floor_span(slab).unwrap().0, 0.4, 1e-9);
    let [a, b] = shaft(&drawn(&p, id), 0);
    near((b.y - a.y).atan2(b.x - a.x), 0.4, 1e-9);

    // Roofs have no such thing, and walls have no way to go.
    let roof = p.doc.types_in(Category::Roofs)[0];
    let roof = p
        .doc
        .transact("Roof", |t| {
            t.create_slab(roof, l1, 3000.0, vec![of(20000.0, 0.0, 4000.0, 4000.0)])
        })
        .unwrap();
    let way = Draft::Way {
        of: roof,
        at: at(0.0, 0.0),
    };
    assert!(
        p.doc
            .transact("Way", |t| t.create_draft(view, way))
            .is_err()
    );
    assert!(
        p.set(roof, BuiltIn::SpansBothWays, Value::YesNo(true))
            .is_err()
    );
    for (id, spans) in [(slab, true), (roof, false)] {
        let all = p.doc.parameters(id).unwrap();
        let has = |b: BuiltIn| all.iter().any(|q| q.name == b.name());
        assert!(has(BuiltIn::HeightOffset) && has(BuiltIn::SpanDirection) == spans);
    }
    // It goes with its floor.
    p.doc.transact("Gone", |t| t.delete(slab)).unwrap();
    assert!(p.doc.draft(id).is_none());
}

#[test]
fn columns_are_scheduled_by_where_they_stand() {
    let mut p = project();
    let grids = p.doc.transact("Grids", |t| {
        let mut grids = BTreeSet::new();
        for (x, name) in [(0.0, "1"), (6000.0, "2")] {
            grids.insert(t.create_grid(Some(name), line(x, -1000.0, x, 6000.0))?);
        }
        grids.insert(t.create_grid(Some("A"), line(-1000.0, 0.0, 7000.0, 0.0))?);
        Ok(grids)
    });
    let grids = grids.unwrap();
    let uc = kind(&p, Category::StructuralColumns, "UC 203");
    let top = TopConstraint::Level {
        level: p.l2,
        offset: 0.0,
    };
    p.doc
        .transact("Columns", |t| {
            t.create_posts_at_grids(uc, p.l1, top, &grids)
        })
        .unwrap();
    let bars = p.doc.column_schedule();
    let places: Vec<_> = bars.iter().map(|b| b.location.as_str()).collect();
    assert_eq!(places, ["A-1", "A-2"]);
    let (low, high) = (
        p.doc.elevation(p.l1).unwrap(),
        p.doc.elevation(p.l2).unwrap(),
    );
    assert_eq!((bars[0].bottom, bars[0].top), (low, high));
    assert_eq!(bars[0].kind, p.doc.name(uc).unwrap());
    // Off the grid, it has no place, and comes last.
    assert_eq!(
        p.doc
            .grid_location(paramaxis_core::Point2::new(3000.0, 3000.0)),
        ""
    );
}
