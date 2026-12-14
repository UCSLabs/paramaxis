mod common;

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

fn post(p: &mut Project, x: f64, y: f64) -> ElementId {
    let (uc, l1, l2) = (kind(p, Category::StructuralColumns, "UC"), p.l1, p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    p.doc
        .transact("Column", |t| t.create_post(uc, l1, top, at(x, y), 0.0))
        .unwrap()
}

fn beam(p: &mut Project, from: (f64, f64), to: (f64, f64)) -> ElementId {
    let (ub, l2) = (kind(p, Category::StructuralFraming, "UB 305"), p.l2);
    let line = line(from.0, from.1, to.0, to.1);
    p.doc
        .transact("Beam", |t| t.create_beam(ub, l2, line, [0.0; 2]))
        .unwrap()
}

fn load(p: &mut Project, member: ElementId, kind: LoadKind, direction: LoadDirection) {
    let case = p.doc.load_cases()[1].0;
    let load = Load {
        member,
        case,
        kind,
        direction,
    };
    p.doc.transact("Load", |t| t.create_load(load)).unwrap();
}

/// What a combination typed as text does.
fn under(p: &mut Project, typed: &str, joints: Joints) -> CombinationResult {
    let id = p
        .doc
        .transact("Combination", |t| t.set_combination("Test", typed))
        .unwrap();
    let analysis = p.doc.analyse(&BuildingModel::new(&p.doc), &joints);
    assert_eq!(analysis.unsound, vec![]);
    let mut results = analysis.results.into_iter();
    results.find(|r| r.combination == id).unwrap()
}

fn of(result: &CombinationResult, id: ElementId) -> &MemberResult {
    result.members.iter().find(|m| m.element == id).unwrap()
}

fn total(result: &CombinationResult) -> [f64; 3] {
    let all = result.reactions.iter();
    all.fold([0.0; 3], |t, r| [0, 1, 2].map(|i| t[i] + r.force[i]))
}

fn near(a: f64, b: f64, share: f64) {
    assert!((a - b).abs() <= b.abs() * share + 1e-6, "{a} is not {b}");
}

#[test]
fn a_simple_beam_on_columns() {
    let mut p = project();
    let posts = [post(&mut p, 0.0, 0.0), post(&mut p, 6000.0, 0.0)];
    // Drawn a little short, as from face to face.
    let b = beam(&mut p, (90.0, 0.0), (5910.0, 0.0));
    load(&mut p, b, LoadKind::Spread(10.0), LoadDirection::Down);
    let result = under(&mut p, "Live", Joints::default());
    let found = of(&result, b);
    near(found.length, 6000.0, 1e-9);
    near(found.moment, 45.0, 1e-6);
    near(found.shear, 30.0, 1e-6);
    // Published second moment 8500 cm⁴, which counts the root radius.
    let sag = 5.0 * 10.0 * 6000.0_f64.powi(4) / 384.0 / 210_000.0 / 8.5e7;
    near(found.sag, sag, 0.03);
    near(found.stress, 45e6 / (8.5e7 / 151.7), 0.03);
    for id in posts {
        near(of(&result, id).axial[0], -30.0, 1e-6);
        assert!(of(&result, id).moment < 1e-6);
    }
    assert_eq!(result.reactions.len(), 2);
    near(total(&result)[2], 60.0, 1e-9);

    // Joints that do not turn take some of the bending, and the columns too.
    let stiff = Joints {
        beams_pinned: false,
        ..Joints::default()
    };
    let result = under(&mut p, "2 Live", stiff);
    let found = of(&result, b);
    assert!(found.moment > 60.0 && found.moment < 90.0, "{found:?}");
    assert!(of(&result, posts[0]).minor_moment + of(&result, posts[0]).moment > 1.0);
}

#[test]
fn its_own_weight_comes_out_at_the_feet() {
    let mut p = project();
    let corners = [(0.0, 0.0), (6000.0, 0.0), (6000.0, 4000.0), (0.0, 4000.0)];
    let mut all: Vec<_> = corners.iter().map(|(x, y)| post(&mut p, *x, *y)).collect();
    for i in 0..4 {
        all.push(beam(&mut p, corners[i], corners[(i + 1) % 4]));
    }
    // One between two others, part of the way along.
    all.push(beam(&mut p, (2000.0, 0.0), (2000.0, 4000.0)));
    let weigh = |id: &ElementId| match p.value(*id, BuiltIn::Weight) {
        Value::Number(v) => v,
        other => panic!("{other:?}"),
    };
    let weight: f64 = all.iter().map(weigh).sum();
    let result = under(&mut p, "Dead", Joints::default());
    // It goes from middle to middle, so beams weigh a little more than they do
    // as they are cut.
    let over = total(&result)[2] / (weight * 9.81 / 1000.0);
    assert!(over > 1.0 && over < 1.03, "{over}");
    assert!(total(&result)[0].abs() < 1e-6);

    // A bay of beams loads what it rests on by the square metre.
    let (timber, l2) = (p.doc.types_in(Category::BeamSystems)[0], p.l2);
    let system = p
        .doc
        .transact("System", |t| {
            t.create_beam_system(timber, l2, at(4000.0, 2000.0), 0.0, 500.0)
        })
        .unwrap();
    load(&mut p, system, LoadKind::Spread(3.0), LoadDirection::Down);
    let result = under(&mut p, "Live", Joints::default());
    // Seven joists half a metre apart, from the beam between to the far side,
    // each carrying half a metre of floor.
    near(total(&result)[2], 7.0 * 0.5 * 4.0 * 3.0, 1e-6);
}

#[test]
fn wind_pushes_and_braces_hold() {
    let mut p = project();
    post(&mut p, 0.0, 0.0);
    let pushed = post(&mut p, 6000.0, 0.0);
    beam(&mut p, (0.0, 0.0), (6000.0, 0.0));
    let wind = LoadKind::Point {
        force: 12.0,
        at: 1.0,
    };
    load(&mut p, pushed, wind, LoadDirection::East);
    let sway = under(&mut p, "Live", Joints::default());
    near(total(&sway)[0], -12.0, 1e-6);
    // Fixed feet and a pinned beam: each column is a cantilever with half of it.
    let cantilever = of(&sway, pushed);
    near(cantilever.moment.max(cantilever.minor_moment), 18.0, 0.02);

    let hinged = Joints {
        beams_pinned: true,
        feet_fixed: false,
    };
    let analysis = p.doc.analyse(&BuildingModel::new(&p.doc), &hinged);
    assert_eq!(analysis.unsound.len(), 1);
    assert!(analysis.unsound[0].problem.contains("fall over"));
    assert!(analysis.results[0].members.is_empty());
    // A brace one way and fixed joints the other way steady it.
    let (ub, l1) = (kind(&p, Category::StructuralFraming, "UB"), p.l1);
    let brace = p
        .doc
        .transact("Brace", |t| {
            t.create_beam(ub, l1, line(0.0, 0.0, 6000.0, 0.0), [0.0, 3000.0])
        })
        .unwrap();
    let result = under(&mut p, "Live", Joints::default());
    let held = of(&result, brace);
    assert!(held.axial[1] > 11.0, "{held:?}");
    assert!(of(&result, pushed).moved < of(&sway, pushed).moved / 10.0);
}

#[test]
fn trusses_carry_by_pushing_and_pulling() {
    let mut p = project();
    let kind = p.doc.types_in(Category::Trusses)[0];
    let l2 = p.l2;
    post(&mut p, 0.0, 0.0);
    post(&mut p, 12_000.0, 0.0);
    let truss = p
        .doc
        .transact("Truss", |t| {
            t.create_truss(kind, l2, line(0.0, 0.0, 12_000.0, 0.0))
        })
        .unwrap();
    load(&mut p, truss, LoadKind::Spread(5.0), LoadDirection::Down);
    let result = under(&mut p, "Live", Joints::default());
    near(total(&result)[2], 60.0, 1e-6);
    let StructuralType::Truss { height, chord, .. } = p.doc.structural_type(kind).unwrap() else {
        panic!();
    };
    // All of the moment in the middle, 90 kNm, is the push in one chord and the
    // pull in the other, but for what the chords carry by bending themselves.
    let apart = (height - chord.size().1) / 1000.0;
    let found = of(&result, truss);
    let by_bending = 90.0 + found.axial[0] * apart;
    assert!(
        by_bending > 0.0 && by_bending < 2.0 * found.moment,
        "{found:?}"
    );
    assert!(by_bending < 90.0 * 0.15, "{found:?}");
    assert!(found.axial[1] > 50.0, "{found:?}");
}

#[test]
fn walls_hold_beams_up_and_nothing_else_floats() {
    let mut p = project();
    let alone = beam(&mut p, (0.0, 0.0), (5000.0, 0.0));
    let analysis = p
        .doc
        .analyse(&BuildingModel::new(&p.doc), &Joints::default());
    assert!(analysis.unsound[0].problem.contains("nothing holds it up"));
    for x in [0.0, 5000.0] {
        let mut wall = p.placement(WallExtent::Up(2700.0));
        wall.line = line(x, -1000.0, x, 1000.0);
        p.wall(&wall);
    }
    // The wall stops at the underside of the beam.
    load(&mut p, alone, LoadKind::Spread(4.0), LoadDirection::Down);
    let result = under(&mut p, "Live", Joints::default());
    near(of(&result, alone).moment, 12.5, 1e-6);
}

#[test]
fn loads_and_combinations_are_kept_tidy() {
    let mut p = project();
    let b = beam(&mut p, (0.0, 0.0), (5000.0, 0.0));
    load(&mut p, b, LoadKind::Spread(4.0), LoadDirection::Down);
    let (id, first) = p.doc.combinations()[0];
    assert_eq!(p.doc.combination_text(first), "1.35 Dead + 1.5 Live");
    let text = p.doc.combination_text(first);
    let again = p
        .doc
        .transact("Same", |t| t.set_combination("Strength", &text))
        .unwrap();
    assert_eq!(again, id);
    let mut bad = |typed: &str| {
        p.doc
            .transact("Bad", |t| t.set_combination("Bad", typed))
            .is_err()
    };
    assert!(bad("1.5 Snow") && bad("") && bad("x Dead"));
    let wrong = Load {
        member: p.l1,
        case: p.doc.load_cases()[0].0,
        kind: LoadKind::Spread(1.0),
        direction: LoadDirection::Down,
    };
    assert!(p.doc.transact("Bad", |t| t.create_load(wrong)).is_err());
    p.doc.transact("Delete", |t| t.delete(b)).unwrap();
    assert!(p.doc.loads().is_empty());
    let live = p.doc.load_cases()[1].0;
    p.doc.transact("Delete", |t| t.delete(live)).unwrap();
    assert_eq!(
        p.doc.combination_text(p.doc.combinations()[0].1),
        "1.35 Dead"
    );
}

#[test]
fn steel_is_checked_and_timber_is_not() {
    let mut p = project();
    post(&mut p, 0.0, 0.0);
    post(&mut p, 6000.0, 0.0);
    let b = beam(&mut p, (0.0, 0.0), (6000.0, 0.0));
    load(&mut p, b, LoadKind::Spread(10.0), LoadDirection::Down);
    let once = under(&mut p, "Live", Joints::default());
    let twice = under(&mut p, "2 Live", Joints::default());
    let held = SteelRules {
        restrained: true,
        ..SteelRules::default()
    };
    let worked =
        |r: &CombinationResult, rules: &SteelRules| p.doc.steel_use(of(r, b), rules).unwrap();
    // 45 kNm of the 221 kNm that 623 cm³ of S355 steel can take, near enough.
    near(worked(&once, &held).worst().0, 45.0 / 221.0, 0.04);
    near(
        worked(&twice, &held).worst().0,
        worked(&once, &held).worst().0 * 2.0,
        1e-6,
    );
    let loose = worked(&once, &SteelRules::default());
    assert_eq!(loose.worst().1, "buckling");
    assert!(loose.worst().0 > worked(&once, &held).worst().0 * 1.8);
    let kind = p.doc.type_of(b).unwrap();
    p.set(
        kind,
        BuiltIn::StructuralMaterial,
        Value::Choice("Timber".into()),
    )
    .unwrap();
    assert_eq!(p.doc.steel_use(of(&once, b), &held), None);
    // Nor can timber be in the shape of a steel beam.
    let checks = p.doc.check_strength(&once, &MemberRules::default());
    let at = once.members.iter().position(|m| m.element == b).unwrap();
    assert_eq!(checks[at], MemberCheck::NotCovered);
}

#[test]
fn concrete_is_checked_once_it_has_bars() {
    let mut p = project();
    let (round, square) = ("Concrete 450", "Concrete 400");
    let framing = kind(&p, Category::StructuralFraming, "Concrete 300");
    let [round, square] = [round, square].map(|n| kind(&p, Category::StructuralColumns, n));
    let (l1, l2) = (p.l1, p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let [a, b, beam] = p
        .doc
        .transact("Frame", |t| {
            Ok([
                t.create_post(round, l1, top, at(0.0, 0.0), 0.0)?,
                t.create_post(square, l1, top, at(6000.0, 0.0), 0.0)?,
                t.create_beam(framing, l2, line(0.0, 0.0, 6000.0, 0.0), [0.0; 2])?,
            ])
        })
        .unwrap();
    load(&mut p, beam, LoadKind::Spread(20.0), LoadDirection::Down);
    let rules = MemberRules::default();
    let checks = |p: &mut Project, typed: &str| {
        let result = under(p, typed, Joints::default());
        let found = p.doc.check_strength(&result, &rules);
        let ids = result.members.iter().map(|m| m.element);
        ids.zip(found).collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = checks(&mut p, "Live");
    assert!(before.values().all(|c| *c == MemberCheck::NoBars));
    let bar = kind(&p, Category::Rebar, "H16");
    p.doc
        .transact("Bars", |t| {
            for host in [a, b, beam] {
                t.create_rebar(bar, host, 200.0, 35.0)?;
            }
            Ok(())
        })
        .unwrap();
    let share = |check: &MemberCheck| match check {
        MemberCheck::Used { share, by } => (*share, *by),
        other => panic!("{other:?}"),
    };
    let once = checks(&mut p, "Live");
    for id in [a, b, beam] {
        let (used, by) = share(&once[&id]);
        assert!(used > 0.0 && used < 1.0, "{used} {by}");
    }
    // 90 kNm, on three bars of 16 mm at the bottom and some up the sides.
    let (used, by) = share(&once[&beam]);
    assert_eq!(by, "bending");
    assert!(used > 0.5 && used < 0.75, "{used}");
    let twice = checks(&mut p, "2 Live");
    near(share(&twice[&beam]).0, used * 2.0, 1e-6);
    assert!(twice[&beam].fails());
}

#[test]
fn timber_is_weaker_under_loads_that_last() {
    let mut p = project();
    let joist = kind(&p, Category::StructuralFraming, "Timber");
    post(&mut p, 0.0, 0.0);
    post(&mut p, 4000.0, 0.0);
    let l2 = p.l2;
    let b = p
        .doc
        .transact("Joist", |t| {
            t.create_beam(joist, l2, line(0.0, 0.0, 4000.0, 0.0), [0.0; 2])
        })
        .unwrap();
    load(&mut p, b, LoadKind::Spread(1.0), LoadDirection::Down);
    let used = |p: &mut Project, typed: &str, held: bool| {
        let result = under(p, typed, Joints::default());
        let mut rules = MemberRules::default();
        rules.steel.restrained = held;
        let at = result.members.iter().position(|m| m.element == b).unwrap();
        let moment = result.members[at].moment;
        match p.doc.check_strength(&result, &rules)[at] {
            MemberCheck::Used { share, by } => (share, by, moment),
            other => panic!("{other:?}"),
        }
    };
    // 5.60 kNm for a while, or three quarters of that for good.
    let (share, by, moment) = used(&mut p, "Live", true);
    assert_eq!(by, "bending");
    near(share, moment / 5.5995, 1e-3);
    let (share, _, moment) = used(&mut p, "Dead", true);
    near(share, moment / 5.5995 / 0.75, 1e-3);
    assert_eq!(used(&mut p, "Live", false).1, "buckling");
}

#[test]
fn connections_are_checked_where_they_are_simple() {
    let mut p = project();
    let a = post(&mut p, 0.0, 0.0);
    post(&mut p, 6000.0, 0.0);
    let b = beam(&mut p, (0.0, 0.0), (6000.0, 0.0));
    load(&mut p, b, LoadKind::Spread(20.0), LoadDirection::Down);
    let [fin, end, base] = ["Fin", "End", "Base"].map(|n| kind(&p, Category::Connections, n));
    let made = p
        .doc
        .transact("Plates", |t| {
            Ok([
                t.create_connection(fin, b, 0)?,
                t.create_connection(end, b, 1)?,
                t.create_connection(base, a, 0)?,
            ])
        })
        .unwrap();
    let rules = MemberRules::default();
    let checks = |p: &mut Project, typed: &str, joints: Joints| {
        let result = under(p, typed, joints);
        let found = p.doc.check_connections(&result, &joints, &rules);
        assert_eq!(found.len(), 3);
        made.map(|id| found.iter().find(|f| f.0 == id).unwrap().2)
    };
    let share = |check: MemberCheck| match check {
        MemberCheck::Used { share, .. } => share,
        other => panic!("{other:?}"),
    };
    let once = checks(&mut p, "Live", Joints::default()).map(share);
    // 60 kN at each end, on three bolts that press on the 6 mm web until 180.3 kN.
    near(once[0], 60.0 / 180.31, 0.001);
    assert!(
        once[1] < once[0] && once[2] > 0.0 && once[2] < 0.2,
        "{once:?}"
    );
    let twice = checks(&mut p, "2 Live", Joints::default()).map(share);
    for (one, two) in once.into_iter().zip(twice) {
        near(two, one * 2.0, 1e-6);
    }
    // Beams that cannot turn bend their connections, which is not covered.
    let rigid = Joints {
        beams_pinned: false,
        ..Joints::default()
    };
    let rigid = checks(&mut p, "Live", rigid);
    assert!(
        rigid.iter().all(|c| *c == MemberCheck::NotCovered),
        "{rigid:?}"
    );
}
