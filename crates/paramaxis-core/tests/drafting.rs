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
    let says_radius = Draft::Radius {
        wall,
        at: place,
        says: CurveSays::Radius,
    };
    let id = draw(&mut p, says_radius).unwrap();
    assert_eq!(says(&p, id), "R 2500");
    let mut set = |to| {
        p.doc.transact("Say", |t| t.set_curve_says(id, to)).unwrap();
        (says(&p, id), shown(&p, id).unwrap().lines)
    };
    let (text, lines) = set(CurveSays::Diameter);
    assert_eq!(text, "Ø 5000");
    assert!((Line2::new(lines[0].0[0], lines[0].0[1]).length() - 5000.0).abs() < 1e-6);
    // A quarter of the way round, drawn where it was put.
    let (text, lines) = set(CurveSays::Length);
    assert_eq!(text, "3927");
    let out = at(0.0, 0.0);
    let far = lines[0].0.iter().map(|q| Line2::new(out, *q).length());
    assert!(far.into_iter().all(|r| (r - 18e6_f64.sqrt()).abs() < 1e-6));
    set(CurveSays::Radius);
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
    let mut spot = |x, y| {
        let says = SpotSays::Height;
        draw(&mut p, Draft::Spot { at: at(x, y), says }).unwrap()
    };
    let ids = [
        spot(1000.0, 1000.0),
        spot(9000.0, 9000.0),
        spot(-9000.0, 0.0),
    ];
    assert_eq!(ids.map(|id| says(&p, id)), ["+0.150", "-0.450", "?"]);
    let mut set = |id, to| {
        p.doc.transact("Say", |t| t.set_spot_says(id, to)).unwrap();
        says(&p, id)
    };
    assert_eq!(set(ids[2], SpotSays::Coordinates), "E -9.000  N 0.000");
    assert_eq!(set(ids[0], SpotSays::Slope), "Level");
    assert_eq!(set(ids[2], SpotSays::Slope), "?");
    // With nothing surveyed, its numbers are the project's.
    assert_eq!(set(ids[2], SpotSays::Survey), "E -9.000  N 0.000");
    assert_eq!(set(ids[0], SpotSays::SurveyHeight), "0.150 m");
    p.doc
        .transact("Survey", |t| {
            t.set_true_north(90.0)?;
            t.set_survey_point(Some(SurveyPoint {
                at: at(1000.0, 1000.0),
                east: 500_000.0,
                north: 200_000.0,
                height: 42_000.0,
                grid: String::new(),
            }))
        })
        .unwrap();
    // True north is along the plan, so up it is west.
    assert_eq!(says(&p, ids[2]), "E 501.000  N 190.000");
    assert_eq!(says(&p, ids[0]), "42.150 m");
}

#[test]
fn arrows_can_keep_to_true_north() {
    let mut p = project();
    let (turn, is_true) = (0.0, false);
    let place = at(0.0, 0.0);
    let arrow = Draft::North {
        at: place,
        turn,
        is_true,
    };
    let id = draw(&mut p, arrow).unwrap();
    let tip = |p: &Project| shown(p, id).unwrap().lines[0].0[0];
    p.doc.transact("North", |t| t.set_true_north(90.0)).unwrap();
    assert!(tip(&p).x.abs() < 1e-6 && tip(&p).y > 1.0);
    p.doc
        .transact("True", |t| t.set_north_true(id, true))
        .unwrap();
    assert!(tip(&p).y.abs() < 1e-6 && tip(&p).x > 1.0, "{:?}", tip(&p));
}

#[test]
fn slopes_say_which_way_is_down() {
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
    let slab = p
        .doc
        .transact("Floors", |t| {
            // The ground falls to the left by 1 in 20.
            let land = square(10_000.0, 10_000.0);
            let spots = land.iter().map(|q| (*q, (q.x - 20_000.0) / 20.0));
            let spots = spots.collect();
            t.create_terrain(l1, land, spots)?;
            t.create_slab(floor, l1, 150.0, vec![square(0.0, 4000.0)])
        })
        .unwrap();
    let mut spot = |x, y, says| draw(&mut p, Draft::Spot { at: at(x, y), says }).unwrap();
    let ground = spot(15_000.0, 5000.0, SpotSays::Slope);
    let on_floor = spot(2000.0, 2000.0, SpotSays::Slope);
    let height = spot(2000.0, 2000.0, SpotSays::Height);
    assert_eq!(says(&p, ground), "1:20");
    let arrow = shown(&p, ground).unwrap().lines[0].0.clone();
    assert!(arrow[1].x < arrow[0].x && (arrow[1].y - arrow[0].y).abs() < 1e-6);
    let mut slope = |tail: f64, head: f64| {
        let arrow = SlopeArrow {
            line: line(0.0, 0.0, 0.0, 4000.0),
            tail,
            head,
        };
        p.doc
            .transact("Slope", |t| {
                let mut boundary = t.slab_boundary(slab)?;
                boundary.profile = Some(arrow.into());
                t.set_slab_boundary(slab, boundary)
            })
            .unwrap();
        [says(&p, on_floor), says(&p, height)]
    };
    assert_eq!(slope(0.0, 100.0), ["1:40", "+0.200"]);
    assert_eq!(slope(-2000.0, 2000.0)[0], "45°");

    // A ramp a storey up, 1 in 12, and down towards its foot.
    let (l2, kind) = (p.l2, p.doc.types_in(Category::Ramps)[0]);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let run = line(30_000.0, 0.0, 30_000.0, 36_000.0);
    p.doc
        .transact("Ramp", |t| t.create_stair(kind, l1, top, 1500.0, vec![run]))
        .unwrap();
    let on_ramp = draw(
        &mut p,
        Draft::Spot {
            at: at(30_000.0, 2000.0),
            says: SpotSays::Slope,
        },
    );
    let on_ramp = on_ramp.unwrap();
    assert_eq!(says(&p, on_ramp), "1:12");
    let arrow = shown(&p, on_ramp).unwrap().lines[0].0.clone();
    assert!(arrow[1].y < arrow[0].y, "down the ramp");

    // A stair going west, as steep as the line of its nosings.
    let kind = p.doc.types_in(Category::Stairs)[0];
    let run = line(50_000.0, 0.0, 44_000.0, 0.0);
    p.doc
        .transact("Stair", |t| {
            t.create_stair(kind, l1, top, 1000.0, vec![run])
        })
        .unwrap();
    let on_stair = draw(
        &mut p,
        Draft::Spot {
            at: at(49_000.0, 0.0),
            says: SpotSays::Slope,
        },
    );
    let on_stair = on_stair.unwrap();
    let rise = p.doc.elevation(l2).unwrap() - p.doc.elevation(l1).unwrap();
    let steep = (rise / 6000.0).atan().to_degrees();
    assert_eq!(says(&p, on_stair), format!("{steep:.1}°"));
    let arrow = shown(&p, on_stair).unwrap().lines[0].0.clone();
    assert!(arrow[1].x > arrow[0].x, "down the stair, to the east");
}

#[test]
fn regions_are_hatched_inside_only() {
    let mut p = project();
    let outline = vec![at(0.0, 0.0), at(4000.0, 0.0), at(4000.0, 4000.0)];
    let id = draw(&mut p, Draft::Region(outline.into())).unwrap();
    let drawn = shown(&p, id).unwrap();
    assert_eq!(drawn.lines.len(), 1, "its edge");
    let region = drawn.region[0].clone();
    assert!(region.lines.len() > 5 && region.color.is_none());
    for q in region.lines.iter().flatten() {
        assert!(
            q.x >= -1e-6 && q.x <= 4000.0 + 1e-6 && q.y <= q.x + 1e-3,
            "{q:?}"
        );
    }
    let bad = Draft::Line {
        points: vec![at(0.0, 0.0)],
        dashed: true,
        bulges: vec![],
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
    let text = Draft::Text(paramaxis_core::Note::new(at(0.0, 500.0), "Brick"));
    p.doc
        .transact("Write", |t| {
            t.create_draft_on(south, length)?;
            t.create_draft_on(cut, text)
        })
        .unwrap();
    let found = p.doc.drawn_on(south, 100.0);
    assert_eq!(found.len(), 1);
    let (place, says) = found[0].2.label.clone().unwrap();
    assert_eq!(says, "2700");
    assert!(
        (place.y - 1350.0).abs() < 1e-6 && place.x < 400.0,
        "{place:?}"
    );
    assert_eq!(p.doc.drawn_on(Side::Facing(Facing::North), 100.0).len(), 0);
    let model = BuildingModel::new(&p.doc);
    assert!(p.doc.annotations(view(&p), &model).is_empty());
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.drawn_on(cut, 100.0).len(), 1);
    // What needs a plan is refused, and what is on a section goes with it.
    let spot = Draft::Spot {
        at: at(0.0, 0.0),
        says: SpotSays::Height,
    };
    let refused = p.doc.transact("No", |t| t.create_draft_on(south, spot));
    assert!(refused.is_err());
    p.doc.transact("Delete", |t| t.delete(section)).unwrap();
    assert_eq!(p.doc.drawn_on(cut, 100.0).len(), 0);
    assert_eq!(p.doc.drawn_on(south, 100.0).len(), 1);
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
        let id = draw(
            &mut p,
            Draft::Cloud {
                outline,
                revision: None,
                number_at: None,
            },
        )
        .unwrap();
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

#[test]
fn detail_items_are_placed_and_repeated() {
    let mut p = project();
    let plan = p.doc.views()[0].0;
    let at = Point2::new;
    let (brick, header, one, row) = p
        .doc
        .transact("Bricks", |t| {
            let entry = starter::DETAILS[0];
            let family = t.load_family_file(entry.file)?;
            let types = t.types_of(family);
            let one = Draft::Item {
                kind: types[0],
                at: at(1000.0, 500.0),
                turn: std::f64::consts::FRAC_PI_2,
                mirrored: false,
            };
            let row = Draft::Row {
                kind: types[0],
                from: at(0.0, 0.0),
                to: at(1000.0, 0.0),
                spacing: None,
            };
            let one = t.create_draft(plan, one)?;
            let row = t.create_draft_on(Side::Facing(Facing::North), row)?;
            Ok((types[0], types[1], one, row))
        })
        .unwrap();
    let bounds = |l: &[Point2]| {
        let range = |of: fn(&Point2) -> f64| {
            let all = l.iter().map(of);
            all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        let ((a, b), (c, d)) = (range(|p| p.x), range(|p| p.y));
        [a, b, c, d].map(f64::round)
    };
    let on_plan = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        let all = p.doc.annotations(plan, &model).into_iter();
        let mut drawn = all.filter_map(|(id, a)| match a {
            Annotation::Drawn(_, drawn) if id == one => Some(drawn),
            _ => None,
        });
        drawn.next().unwrap()
    };
    // 215 by 65 mm, on its end: its foot faces east.
    assert_eq!(
        bounds(&on_plan(&p).fills[0].0),
        [935.0, 1000.0, 393.0, 608.0]
    );
    // Four whole ones fit in a metre, starting where the row does.
    let side = p.doc.drawn_on(Side::Facing(Facing::North), 100.0);
    let (id, category, drawn) = &side[0];
    assert_eq!((*id, *category), (row, Category::DetailItems));
    assert_eq!(drawn.fills.len(), 4);
    assert_eq!(bounds(&drawn.fills[0].0), [0.0, 215.0, 0.0, 65.0]);
    assert_eq!(bounds(&drawn.fills[3].0), [645.0, 860.0, 0.0, 65.0]);

    // Spaced as typed: one every 300 mm, the first in the middle of where the row starts.
    let spacing = BuiltIn::RowSpacing;
    assert_eq!(p.value(row, spacing), Value::Length(215.0));
    let set = |p: &mut Project, v: f64| {
        p.doc.transact("Spacing", |t| {
            t.set_parameter(row, spacing, Value::Length(v))
        })
    };
    set(&mut p, 300.0).unwrap();
    assert_eq!(p.value(row, spacing), Value::Length(300.0));
    let spaced = p.doc.drawn_on(Side::Facing(Facing::North), 100.0);
    assert_eq!(spaced[0].2.fills.len(), 4);
    assert_eq!(bounds(&spaced[0].2.fills[1].0), [193.0, 408.0, 0.0, 65.0]);
    assert!(set(&mut p, 0.0).is_err() && set(&mut p, -5.0).is_err());
    let others = p.doc.parameters(one).unwrap();
    assert!(others.iter().all(|k| k.id != ParameterId::BuiltIn(spacing)));
    p.doc.undo(1);
    let side = p.doc.drawn_on(Side::Facing(Facing::North), 100.0);

    // Another type, and then moved.
    p.doc
        .transact("Header", |t| t.change_type(one, header))
        .unwrap();
    assert_eq!(
        bounds(&on_plan(&p).fills[0].0),
        [935.0, 1000.0, 449.0, 551.0]
    );
    let by = Transform::translation(10.0, 0.0);
    let ids = [one].into_iter().collect();
    p.doc.transact("Move", |t| t.transform(&ids, &by)).unwrap();
    assert_eq!(
        bounds(&on_plan(&p).fills[0].0),
        [945.0, 1010.0, 449.0, 551.0]
    );
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.drawn_on(Side::Facing(Facing::North), 100.0), side);

    // They are not for the model, and nothing else is for them.
    let (l1, wall) = (p.l1, p.doc.default_wall_type());
    let mut bad = |t: ElementId, draft: bool| {
        let made = p.doc.transact("No", |tr| match draft {
            true => tr.create_draft(
                plan,
                Draft::Item {
                    kind: t,
                    at: at(0.0, 0.0),
                    turn: 0.0,
                    mirrored: false,
                },
            ),
            false => tr.place_component(t, l1, 0.0, at(0.0, 0.0)),
        });
        made.is_err()
    };
    assert!(bad(brick, false) && bad(wall, true));
    p.doc.transact("Delete", |t| t.delete(brick)).unwrap();
    assert!(
        p.doc
            .drawn_on(Side::Facing(Facing::North), 100.0)
            .is_empty()
    );
}

#[test]
fn every_detail_item_can_be_drawn() {
    let mut doc = Document::new();
    for entry in starter::DETAILS {
        let family = doc
            .transact("Load", |t| t.load_family_file(entry.file))
            .unwrap_or_else(|e| panic!("{}: {e}", entry.name));
        for kind in doc.types_of(family) {
            let draft = Draft::Item {
                kind,
                at: Point2::new(0.0, 0.0),
                turn: 0.0,
                mirrored: true,
            };
            let drawn = doc.drawn_plainly(&draft, 100.0).unwrap();
            assert!(!drawn.fills.is_empty(), "{}", entry.name);
        }
    }
}

#[test]
fn insulation_fills_its_width() {
    let draft = |width| Draft::Insulation {
        from: Point2::new(0.0, 0.0),
        to: Point2::new(0.0, 1000.0),
        width,
    };
    let reach = |width: f64| {
        let drawn = draft(width).plainly(100.0).unwrap();
        let x = drawn.lines.iter().flat_map(|(l, _)| l).map(|p| p.x);
        x.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
    };
    // To the left of a line that goes up, or to its right.
    assert_eq!(reach(100.0), (-100.0, 0.0));
    let (a, b) = reach(-100.0);
    assert!(a.abs() < 1e-9 && b == 100.0);
}

#[test]
fn regions_look_as_their_type_says() {
    let mut p = project();
    let outline = vec![at(0.0, 0.0), at(4000.0, 0.0), at(4000.0, 4000.0)];
    let id = draw(&mut p, Draft::Region(outline.into())).unwrap();
    let kind = p.doc.type_of(id).unwrap();
    let choice = |name: &str| Value::Choice(name.into());
    let set = |p: &mut Project, target, b: BuiltIn, value| {
        p.doc.transact("Set", |t| t.set_parameter(target, b, value))
    };
    let own = Pattern::plain("Wide", 0.0, 1000.0, None);
    let (pattern, brick) = p
        .doc
        .transact("Make", |t| {
            let real = Pattern {
                is_real: true,
                ..own
            };
            Ok((t.add_pattern(real)?, t.add_material("Brick")?))
        })
        .unwrap();
    assert!(set(&mut p, kind, BuiltIn::FillPattern, choice("Fur")).is_err());
    set(&mut p, kind, BuiltIn::FillPattern, choice("Wide")).unwrap();
    set(
        &mut p,
        kind,
        BuiltIn::Background,
        Value::Material(Some(brick)),
    )
    .unwrap();
    set(&mut p, kind, BuiltIn::Outlined, Value::YesNo(false)).unwrap();
    let drawn = shown(&p, id).unwrap();
    assert!(drawn.lines.is_empty());
    let region = drawn.region[0].clone();
    assert_eq!(region.lines.len(), 4);
    let red = p.doc.material(brick).unwrap().coat.color;
    assert_eq!(region.color, Some(red));
    assert_eq!(p.doc.uses_of_pattern(pattern), [kind]);
    assert!(p.doc.choices(BuiltIn::FillPattern).contains(&"Wide".into()));

    // One that only hides things is a type of its own, made once.
    let mask = p.doc.transact("Mask", |t| t.masking_type()).unwrap();
    assert_eq!(p.doc.transact("Mask", |t| t.masking_type()), Ok(mask));
    assert_eq!(p.doc.name(mask), Ok("Masking Region"));
    p.doc
        .transact("Change", |t| t.change_type(id, mask))
        .unwrap();
    let hides = shown(&p, id).unwrap().region[0].clone();
    let white = hides.color.unwrap();
    assert_eq!([white.r, white.g, white.b], [255; 3]);
    assert!(hides.lines.is_empty());

    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert!(again.same_contents(&p.doc));
    p.doc
        .transact("Delete", |t| {
            t.delete(pattern)?;
            t.delete(brick)
        })
        .unwrap();
    let style = p.doc.region_style(kind).unwrap();
    assert_eq!((style.hatch, style.background), (Hatch::None, None));
}

#[test]
fn regions_have_holes_curves_and_a_line_for_each_edge() {
    let mut p = project();
    let square = |a: f64, b: f64| vec![at(a, a), at(b, a), at(b, b), at(a, b)];
    let id = draw(&mut p, Draft::Region(square(0.0, 4000.0).into())).unwrap();
    let styles = p.doc.line_styles();
    let find = |name: &str| *styles.iter().find(|s| p.doc.name(**s) == Ok(name)).unwrap();
    let (wide, hidden) = (find("Wide Lines"), find("Hidden"));
    use EdgeLine::{Invisible, Style, Usual};
    let shape = RegionShape {
        others: vec![square(1000.0, 3000.0)],
        bulges: vec![vec![0.5, 0.0, 0.0, 0.0], vec![0.0; 4]],
        lines: vec![
            vec![Usual, Style(wide), Style(wide), Usual],
            vec![Invisible; 4],
        ],
        ..square(0.0, 4000.0).into()
    };
    let set = |p: &mut Project, shape: &RegionShape| {
        p.doc
            .transact("Shape", |t| t.set_region_shape(id, shape.clone()))
    };
    set(&mut p, &shape).unwrap();
    let drawn = shown(&p, id).unwrap();
    // Those next to each other are one, even round where the outline starts.
    assert_eq!((drawn.lines.len(), drawn.edges.len()), (1, 1));
    let (usual, _) = &drawn.lines[0];
    assert!(usual.len() > 5, "a curve");
    assert_eq!(
        (usual[0], *usual.last().unwrap()),
        (at(0.0, 4000.0), at(4000.0, 0.0))
    );
    let edge = &drawn.edges[0];
    assert_eq!(
        edge.points,
        [at(4000.0, 0.0), at(4000.0, 4000.0), at(0.0, 4000.0)]
    );
    assert_eq!((edge.width, edge.pattern), (Some(0.5), Some(Dashes::SOLID)));
    let region = drawn.region[0].clone();
    assert!(region.is_open);
    for (x, y, inside) in [
        (500.0, 500.0, true),
        (2000.0, 2000.0, false),
        (5000.0, 500.0, false),
    ] {
        assert_eq!(region.contains(at(x, y)), inside, "{x} {y}");
    }
    let middles = region
        .lines
        .iter()
        .map(|[a, b]| at((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
    for q in middles {
        assert!(region.contains(q), "{q:?}");
    }

    // The rest go by the region's own line style, which its hatching does not.
    let set_style = |p: &mut Project, style| {
        let to = Value::Element(style);
        p.doc
            .transact("Style", |t| t.set_parameter(id, BuiltIn::LineStyle, to))
    };
    set_style(&mut p, Some(hidden)).unwrap();
    let drawn = shown(&p, id).unwrap();
    assert_eq!((drawn.lines.len(), drawn.edges.len()), (0, 2));
    assert_eq!((p.doc.lines_with(wide), p.doc.lines_with(hidden)), (1, 1));
    let model = BuildingModel::new(&p.doc);
    let look = p.doc.look(view(&p), &model).unwrap();
    assert!(look.of(id).is_none_or(|g| g.pattern.is_none()));

    // Turned over, the curve is still outside.
    let before = p.doc.clone();
    let axis = line(0.0, 0.0, 0.0, 1000.0);
    let flip = Transform::mirror(axis).unwrap();
    p.doc
        .transact("Mirror", |t| t.transform(&[id].into(), &flip))
        .unwrap();
    let region = shown(&p, id).unwrap().region[0].clone();
    let out = at(2000.0, -500.0);
    let was = shape.edges()[0][0].0.points().iter().any(|q| q.y < -500.0);
    assert_eq!(region.contains(at(-out.x, out.y)), was);
    assert!(region.contains(at(-500.0, 500.0)));
    p.doc = before;

    assert_eq!(
        Document::from_file(&p.doc.to_file())
            .unwrap()
            .region_shape(id),
        Ok(&shape)
    );
    // A style that goes takes its edges back to the region's.
    let mine = p
        .doc
        .transact("Mine", |t| t.create_line_style("Mine", None))
        .unwrap();
    let mut other = shape.clone();
    other.lines[1] = vec![Style(mine); 4];
    set(&mut p, &other).unwrap();
    p.doc.transact("Delete", |t| t.delete(mine)).unwrap();
    assert_eq!(p.doc.region_shape(id).unwrap().lines[1], [Usual; 4]);

    let wrong = [
        RegionShape {
            lines: vec![vec![Usual; 3]],
            ..shape.clone()
        },
        RegionShape {
            lines: vec![vec![Style(id); 4]; 2],
            ..shape.clone()
        },
        RegionShape {
            others: vec![square(3000.0, 5000.0)],
            bulges: vec![],
            ..shape.clone()
        },
        RegionShape {
            bulges: vec![vec![f64::NAN; 4]; 2],
            ..shape
        },
    ];
    for shape in wrong {
        assert!(set(&mut p, &shape).is_err(), "{shape:?}");
    }
}

#[test]
fn dimensions_and_tags_on_elevations_follow_the_model() {
    let mut p = project();
    let south = Side::Facing(Facing::South);
    let (wall, window, grid, other) = p
        .doc
        .transact("Wall", |t| {
            let kind = t.default_wall_type();
            let run = line(0.0, 0.0, 6000.0, 0.0);
            let wall = WallPlacement::new(kind, p.l1, run, WallExtent::Up(3000.0));
            let wall = t.create_wall(&wall)?;
            let family = t.load_family("Window", Category::Windows)?;
            let type_id = t.create_type(family, "1200")?;
            t.set_parameter(type_id, BuiltIn::Width, Value::Length(1200.0))?;
            t.set_parameter(type_id, BuiltIn::Height, Value::Length(1000.0))?;
            let window = t.place_opening(&OpeningPlacement {
                type_id,
                host: wall,
                level: p.l1,
                along: 3000.0,
                sill: 900.0,
                opens_out: true,
                hinge_far: false,
            })?;
            let grid = t.create_grid(None, line(-1000.0, -2000.0, -1000.0, 9000.0))?;
            // One that the view does not see end on.
            let other = t.create_grid(None, line(-1000.0, -2000.0, 9000.0, -2000.0))?;
            Ok((wall, window, grid, other))
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let found = |doc: &Document, id| doc.side_references(south, &[id], at(0.0, 0.0), &model);
    assert_eq!(found(&p.doc, window).len(), 4);
    assert_eq!(found(&p.doc, p.l1).len(), 1);
    assert_eq!(found(&p.doc, grid).len(), 1);
    assert!(found(&p.doc, other).is_empty());

    let to = |element, edge| SideReference { element, edge };
    let up = vec![
        to(window, Edge::Top),
        to(p.l1, Edge::Line),
        to(window, Edge::Bottom),
    ];
    let along = vec![to(grid, Edge::Line), to(window, Edge::Left)];
    let (up, along, tag) = p
        .doc
        .transact("Write", |t| {
            let mut add =
                |references, at| t.create_draft_on(south, Draft::Dimension { references, at });
            let up = add(up, at(-500.0, 0.0))?;
            let along = add(along, at(0.0, -500.0))?;
            let tag = Draft::Tag {
                target: window,
                at: at(3000.0, 1500.0),
                leader: true,
                turn: TagTurn::Horizontal,
                line: TagLine::default(),
                also: vec![],
            };
            Ok((up, along, t.create_draft_on(south, tag)?))
        })
        .unwrap();
    let lengths = |doc: &Document, id| {
        let model = BuildingModel::new(doc);
        let mut all = doc.written_on(south, 100.0, &model).into_iter();
        all.find_map(|(other, a)| match a {
            Annotation::Dimension(d) if other == id => Some(d.lengths),
            _ => None,
        })
    };
    let width = p.doc.written_on(south, 100.0, &model).len();
    assert_eq!(width, 3);
    let was = lengths(&p.doc, up).unwrap();
    assert!((was[0] - 900.0).abs() < 1e-6, "{was:?}");
    let left = lengths(&p.doc, along).unwrap()[0];
    let target = |doc: &Document| {
        let model = BuildingModel::new(doc);
        let all = doc.written_on(south, 100.0, &model);
        all.into_iter().find_map(|(id, a)| match a {
            Annotation::Tag { target, leader, .. } if id == tag => Some((target.x, leader)),
            _ => None,
        })
    };
    assert_eq!(target(&p.doc), Some((3000.0, true)));
    p.doc
        .transact("Move", |t| {
            t.set_parameter(window, BuiltIn::SillHeight, Value::Length(1100.0))?;
            t.transform(&[window].into(), &Transform::translation(500.0, 0.0))?;
            t.set_parameter(tag, BuiltIn::Leader, Value::YesNo(false))
        })
        .unwrap();
    assert!((lengths(&p.doc, up).unwrap()[0] - 1100.0).abs() < 1e-6);
    assert!((lengths(&p.doc, along).unwrap()[0] - left - 500.0).abs() < 1e-6);
    assert_eq!(target(&p.doc), Some((3500.0, false)));
    assert_eq!(p.doc.tagged_on(south), [window].into());
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(lengths(&again, up), lengths(&p.doc, up));

    // They are for upright views, as they are about what those show.
    let draft = Draft::Tag {
        target: wall,
        at: at(0.0, 0.0),
        leader: false,
        turn: TagTurn::Horizontal,
        line: TagLine::default(),
        also: vec![],
    };
    assert!(draw(&mut p, draft).is_err());
    // Without the window there is nothing left for any of them to say.
    p.doc.transact("Delete", |t| t.delete(window)).unwrap();
    for id in [up, along, tag] {
        assert!(p.doc.category(id).is_err());
    }
}

#[test]
fn heights_on_elevations_follow_what_they_are_about() {
    let mut p = project();
    let south = Side::Facing(Facing::South);
    let wall = p.wall_to_l2();
    let model = BuildingModel::new(&p.doc);
    let near = p
        .doc
        .heights_near(south, &[wall, p.l1], (at(500.0, 20.0), 50.0), &model);
    // The foot of the wall before the level that it stands on.
    assert_eq!(near.len(), 2);
    assert_eq!((near[0].0.element, near[0].0.edge), (wall, Edge::Bottom));
    let aside = (at(7000.0, 20.0), 50.0);
    let near = p.doc.heights_near(south, &[wall, p.l1], aside, &model);
    assert_eq!(near.len(), 1);
    let [level, free] = [Some(near[0].0), None];
    let add = |p: &mut Project, of| {
        let height = Draft::Height {
            at: at(8000.0, 220.0),
            to: at(7000.0, 0.0),
            of,
        };
        let made = p
            .doc
            .transact("Height", |t| t.create_draft_on(south, height));
        made.unwrap()
    };
    let (follows, stays) = (add(&mut p, level), add(&mut p, free));
    let said = |doc: &Document, id| {
        let model = BuildingModel::new(doc);
        let mut all = doc.written_on(south, 100.0, &model).into_iter();
        all.find_map(|(other, a)| match a {
            Annotation::Drawn(_, drawn) if other == id => drawn.label,
            _ => None,
        })
    };
    assert_eq!(
        said(&p.doc, follows),
        Some((at(8000.0, 220.0), "+0.000".into()))
    );
    let l1 = p.l1;
    p.set(l1, BuiltIn::Elevation, Value::Length(450.0)).unwrap();
    assert_eq!(
        said(&p.doc, follows),
        Some((at(8000.0, 670.0), "+0.450".into()))
    );
    assert_eq!(said(&p.doc, stays).unwrap().1, "+0.000");
    // Moving one about moves its writing, and the place only of one that is free.
    let up = Transform::translation(100.0, 1000.0);
    let both = [follows, stays].into();
    p.doc.transact("Move", |t| t.transform(&both, &up)).unwrap();
    assert_eq!(
        said(&p.doc, follows),
        Some((at(8100.0, 1670.0), "+0.450".into()))
    );
    assert_eq!(
        said(&p.doc, stays),
        Some((at(8100.0, 1220.0), "+1.000".into()))
    );
    let height = p.doc.draft(follows).unwrap().clone();
    assert!(draw(&mut p, height).is_err());
}
