//! Families made of parts, and as files.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

const WOOD: Color = Color {
    r: 180,
    g: 140,
    b: 90,
};

fn block(name: &str, from: [&str; 3], to: [&str; 3]) -> Solid {
    Solid {
        name: name.into(),
        shape: SolidShape::Box {
            from: from.map(String::from),
            to: to.map(String::from),
        },
        color: WOOD,
        visible: String::new(),
        material: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    }
}

struct Desk {
    p: Project,
    family: ElementId,
    kind: ElementId,
    width: ElementId,
    drawers: ElementId,
    desk: ElementId,
}

/// A desk 1600 mm wide, centred where it is placed, with optional drawers.
fn desk() -> Desk {
    let mut p = project();
    let l1 = p.l1;
    let (family, kind, width, drawers, desk) = p
        .doc
        .transact("Desk", |t| {
            let family = t.load_family("Desk", Category::Furniture)?;
            let add = |t: &mut Transaction<'_>, name, kind, scope, value| {
                t.add_family_parameter(family, NewParameter::new(name, kind, scope), value)
            };
            let (own, shared) = (ParameterScope::Instance, ParameterScope::Type);
            let width = add(t, "Width", DataType::Length, shared, Value::Length(1600.0))?;
            let drawers = add(t, "Drawers", DataType::YesNo, own, Value::YesNo(false))?;
            let top = block(
                "Top",
                ["-Width/2", "-400", "700"],
                ["Width/2", "400", "730"],
            );
            let mut unit = block(
                "Unit",
                ["Width/2 - 400", "-390", "0"],
                ["Width/2", "390", "700"],
            );
            unit.visible = "Drawers".into();
            t.set_solids(family, vec![top, unit])?;
            let kind = t.create_type(family, "Usual")?;
            let desk = t.place_component(kind, l1, 0.0, Point2::new(5000.0, 2000.0))?;
            Ok((family, kind, width, drawers, desk))
        })
        .unwrap();
    Desk {
        p,
        family,
        kind,
        width,
        drawers,
        desk,
    }
}

impl Desk {
    fn shape(&self) -> ComponentShape {
        BuildingModel::new(&self.p.doc).components()[&self.desk].clone()
    }

    /// Left, right, front and back of a part.
    fn span(&self, part: usize) -> [f64; 4] {
        let outline = self.shape().prisms[part].outline.clone();
        let x = || outline.iter().map(|p| p.x);
        let y = || outline.iter().map(|p| p.y);
        [
            x().fold(f64::INFINITY, f64::min),
            x().fold(f64::NEG_INFINITY, f64::max),
            y().fold(f64::INFINITY, f64::min),
            y().fold(f64::NEG_INFINITY, f64::max),
        ]
        .map(f64::round)
    }
}

#[test]
fn parts_follow_their_parameters() {
    let mut h = desk();
    assert_eq!(h.shape().prisms.len(), 1);
    assert_eq!(h.span(0), [4200.0, 5800.0, 1600.0, 2400.0]);
    assert_eq!(h.shape().extent(), (700.0, 730.0));
    let mut model = BuildingModel::new(&h.p.doc);
    h.p.doc.take_changes();
    h.p.set(h.kind, h.width, Value::Length(1000.0)).unwrap();
    h.p.set(h.desk, h.drawers, Value::YesNo(true)).unwrap();
    assert_eq!(h.span(0), [4500.0, 5500.0, 1600.0, 2400.0]);
    assert_eq!(h.span(1), [5100.0, 5500.0, 1610.0, 2390.0]);
    let changes = h.p.doc.take_changes();
    let touched = model.update(&h.p.doc, Some(&changes));
    assert!(touched.contains(&h.desk));
    assert_eq!(model.components()[&h.desk], h.shape());
}

#[test]
fn families_that_cannot_be_built_are_refused() {
    let mut h = desk();
    let family = h.family;
    for (from, to) in [
        (["0", "0", "0"], ["Width", "Depth", "10"]),
        (["0", "0", "0"], ["Width", "10", "0"]),
        (["0", "0", "0"], ["Width * 2 mm", "10", "10"]),
        (["", "0", "0"], ["10", "10", "10"]),
    ] {
        let bad = vec![block("Bad", from, to)];
        assert!(
            h.p.doc
                .transact("Bad", |t| t.set_solids(family, bad))
                .is_err(),
            "{to:?}"
        );
    }
    // Nor can a type be given sizes that leave a part with none.
    let narrow = vec![block("Gap", ["100", "0", "0"], ["Width", "10", "10"])];
    h.p.doc
        .transact("Gap", |t| t.set_solids(family, narrow))
        .unwrap();
    assert!(h.p.set(h.kind, h.width, Value::Length(100.0)).is_err());
    let width = h.width;
    let gone = h.p.doc.transact("Delete", |t| t.delete(width));
    assert!(matches!(gone, Err(Error::InUse(_))));
}

#[test]
fn components_turn_and_mirror() {
    let mut h = desk();
    h.p.set(h.desk, h.drawers, Value::YesNo(true)).unwrap();
    let ids = BTreeSet::from([h.desk]);
    let at = Point2::new(5000.0, 2000.0);
    let quarter = Transform::rotation(at, std::f64::consts::FRAC_PI_2);
    h.p.doc
        .transact("Turn", |t| t.transform(&ids, &quarter))
        .unwrap();
    // The drawers, which were on the right, are now at the top.
    assert_eq!(h.span(1), [4610.0, 5390.0, 2400.0, 2800.0]);
    let axis = Line2::new(at, Point2::new(6000.0, 2000.0));
    let mirror = Transform::mirror(axis).unwrap();
    h.p.doc
        .transact("Mirror", |t| t.transform(&ids, &mirror))
        .unwrap();
    assert_eq!(h.span(1), [4610.0, 5390.0, 1200.0, 1600.0]);
    h.p.doc
        .transact("Mirror", |t| t.transform(&ids, &mirror))
        .unwrap();
    assert_eq!(
        h.p.value(h.desk, BuiltIn::Rotation),
        Value::Angle(std::f64::consts::FRAC_PI_2)
    );
    assert_eq!(h.span(1), [4610.0, 5390.0, 2400.0, 2800.0]);
}

#[test]
fn doors_can_have_parts_of_their_own() {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(3000.0)));
    let l1 = p.l1;
    let door = p
        .doc
        .transact("Door", |t| {
            let family = t.load_design("Special", Design::SingleDoor)?;
            // A knob near the far side, proud of the exterior.
            let knob = block(
                "Knob",
                ["Width/2 - 100", "Wall Thickness/2", "1000"],
                ["Width/2 - 50", "Wall Thickness/2 + 60", "Height/2 + 100"],
            );
            t.set_solids(family, vec![knob])?;
            let type_id = t.create_type(family, "A")?;
            t.place_opening(&OpeningPlacement {
                type_id,
                host: wall,
                level: l1,
                along: 2000.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            })
        })
        .unwrap();
    let knob = |p: &Project| {
        let model = BuildingModel::new(&p.doc);
        assert!(model.walls()[&wall].openings()[0].has_parts);
        let outline = &model.components()[&door].prisms[0].outline;
        let middle = outline
            .iter()
            .fold((0.0, 0.0), |m, p| (m.0 + p.x / 4.0, m.1 + p.y / 4.0));
        (middle.0.round(), middle.1.round())
    };
    assert_eq!(knob(&p), (2388.0, 130.0), "926 wide, in a wall 200 thick");
    p.doc.transact("Hand", |t| t.flip_hand(door)).unwrap();
    assert_eq!(knob(&p), (1612.0, 130.0));
    p.doc.transact("Face", |t| t.flip_facing(door)).unwrap();
    assert_eq!(knob(&p), (1612.0, -130.0));
    // It goes with its wall.
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    p.doc
        .transact("Move", |t| {
            t.move_joined(&BTreeSet::from([wall]), 0.0, 500.0)
        })
        .unwrap();
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    assert_eq!(model.components(), BuildingModel::new(&p.doc).components());
}

#[test]
fn families_move_between_projects_as_files() {
    let h = desk();
    let file = h.p.doc.family_to_file(h.family).unwrap();
    let mut other = project();
    let family = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.doc.family_to_file(family).unwrap(), file);
    let kind = other.doc.types_of(family)[0];
    let l1 = other.l1;
    let placed = other
        .doc
        .transact("Place", |t| {
            t.place_component(kind, l1, 0.0, Point2::new(0.0, 0.0))
        })
        .unwrap();
    // Loading a changed one updates what is there.
    let wider = file.replace("-400", "-500");
    let again = other
        .doc
        .transact("Load", |t| t.load_family_file(&wider))
        .unwrap();
    assert_eq!(again, family);
    let model = BuildingModel::new(&other.doc);
    let front = model.components()[&placed].prisms[0]
        .outline
        .iter()
        .map(|p| p.y);
    assert_eq!(front.fold(0.0, f64::min), -500.0);
    for bad in ["{}", "[1]", &file.replace("paramaxis-family", "other")] {
        assert!(
            other
                .doc
                .transact("Bad", |t| t.load_family_file(bad))
                .is_err()
        );
    }
}

fn area(l: &[Point2]) -> f64 {
    let next = l.iter().cycle().skip(1);
    let pairs = l.iter().zip(next);
    pairs.map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f64>() / 2.0
}

/// Of a solid that may taper, by the rule for frusta of the same shape or not.
fn volume(p: &Prism) -> f64 {
    let middle = p.outline_at((p.low + p.high) / 2.0);
    (area(&p.outline) + 4.0 * area(&middle) + area(p.top_outline())) / 6.0 * (p.high - p.low)
}

fn list(points: &[[&str; 2]]) -> Vec<[String; 2]> {
    points.iter().map(|p| p.map(String::from)).collect()
}

fn part(shape: SolidShape) -> Solid {
    Solid {
        shape,
        ..block("Part", ["0"; 3], ["1"; 3])
    }
}

impl Desk {
    fn build(&mut self, solids: Vec<Solid>) -> Result<Vec<Prism>> {
        let family = self.family;
        self.p
            .doc
            .transact("Parts", |t| t.set_solids(family, solids))?;
        self.p.doc.prisms(self.kind, None, 0.0)
    }
}

fn near(a: f64, b: f64) {
    assert!((a / b - 1.0).abs() < 1e-9, "{a} is not {b}");
}

#[test]
fn blends_go_from_one_outline_to_another() {
    let mut d = desk();
    let square = [
        ["-100", "-100"],
        ["100", "-100"],
        ["100", "100"],
        ["-100", "100"],
    ];
    let small = [["-50", "-50"], ["50", "-50"], ["50", "50"], ["-50", "50"]];
    let blend = |top: &[[&str; 2]]| {
        part(SolidShape::Blend {
            corners: list(&square),
            top: list(top),
            from: "0".into(),
            to: "300".into(),
        })
    };
    let prisms = d.build(vec![blend(&small)]).unwrap();
    near(volume(&prisms[0]), 100.0 * (40_000.0 + 20_000.0 + 10_000.0));
    // Mirrored, it is still over itself, and its sides still face outwards.
    let (desk, across) = (d.desk, Transform::mirror(line(0.0, 0.0, 0.0, 1.0)));
    let ids = [desk].into_iter().collect();
    d.p.doc
        .transact("Mirror", |t| t.transform(&ids, &across.unwrap()))
        .unwrap();
    let shape = d.p.doc.component_as_built(desk).unwrap();
    near(volume(&shape.prisms[0]), 7e6);
    let why = d.build(vec![blend(&small[..3])]).unwrap_err().to_string();
    assert!(why.contains("as many corners"), "{why}");
}

#[test]
fn turned_parts_are_round_at_every_height() {
    let mut d = desk();
    // A cone on a drum, with a flat step between them.
    let shape = SolidShape::Turned {
        centre: ["0".into(), "0".into()],
        profile: list(&[["50", "0"], ["50", "100"], ["80", "100"], ["0", "400"]]),
    };
    let prisms = d.build(vec![part(shape)]).unwrap();
    assert_eq!(prisms.len(), 2);
    assert!(prisms.iter().all(|p| p.is_round));
    // With 24 sides, a circle has a little less area.
    let round = 12.0 * (std::f64::consts::TAU / 24.0).sin();
    near(volume(&prisms[0]), round * 2500.0 * 100.0);
    let cone = volume(&prisms[1]) / (round * 6400.0 * 100.0);
    assert!((cone - 1.0).abs() < 0.01, "{cone}");
}

#[test]
fn strips_turn_corners_without_gaps() {
    let mut d = desk();
    let strip = |path: &[[&str; 2]]| {
        part(SolidShape::Strip {
            path: list(path),
            width: "20".into(),
            from: "0".into(),
            to: "10".into(),
        })
    };
    let around = [
        ["0", "0"],
        ["Width", "0"],
        ["Width", "500"],
        ["0", "500"],
        ["0", "0"],
    ];
    let prisms = d.build(vec![strip(&around)]).unwrap();
    assert_eq!(prisms.len(), 4);
    let total: f64 = prisms.iter().map(|p| area(&p.outline)).sum();
    // As a frame: 1620 by 520 less 1580 by 480.
    near(total, 1620.0 * 520.0 - 1580.0 * 480.0);
    let open = d.build(vec![strip(&around[..3])]).unwrap();
    let total: f64 = open.iter().map(|p| area(&p.outline)).sum();
    near(total, 20.0 * (1600.0 + 500.0));
}

fn sweep(path: &[[&str; 2]], profile: &[[&str; 2]]) -> SolidShape {
    SolidShape::Sweep {
        path: list(path),
        profile: list(profile),
        offset: ["0".into(), "0".into()],
        angle: 0.0,
        flip: false,
    }
}

/// Least and most of x, y and height over all of them.
fn bounds(prisms: &[Prism]) -> [f64; 6] {
    let mut b = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in prisms {
        for c in p.outline.iter().chain(p.top_outline()) {
            b = [
                b[0].min(c.x),
                b[1].max(c.x),
                b[2].min(c.y),
                b[3].max(c.y),
                b[4],
                b[5],
            ];
        }
        b[4] = b[4].min(p.low);
        b[5] = b[5].max(p.high);
    }
    b.map(|v| (v * 1000.0).round() / 1000.0)
}

#[test]
fn sweeps_carry_their_profile_along_the_path() {
    let mut d = desk();
    let around = [
        ["0", "0"],
        ["Width", "0"],
        ["Width", "500"],
        ["0", "500"],
        ["0", "0"],
    ];
    // A ridge 20 wide and 10 high, its middle on the path.
    let ridge = [["-10", "0"], ["10", "0"], ["0", "10"]];
    let prisms = d.build(vec![part(sweep(&around, &ridge))]).unwrap();
    assert_eq!(prisms.len(), 4);
    let total: f64 = prisms.iter().map(volume).sum();
    // Its area by the length of the path, which goes round 1600 by 500.
    near(total, 100.0 * 4200.0);

    // A channel, open at the top: its sides are pieces of their own.
    let channel = [
        ["-20", "0"],
        ["20", "0"],
        ["20", "40"],
        ["10", "40"],
        ["10", "10"],
        ["-10", "10"],
        ["-10", "40"],
        ["-20", "40"],
    ];
    let straight = [["0", "0"], ["1000", "0"]];
    let prisms = d.build(vec![part(sweep(&straight, &channel))]).unwrap();
    assert_eq!(prisms.len(), 3);
    near(prisms.iter().map(volume).sum(), (1600.0 - 600.0) * 1000.0);
}

#[test]
fn profiles_of_sweeps_move_turn_and_flip() {
    let mut d = desk();
    let straight = [["0", "0"], ["1000", "0"]];
    let wedge = [["0", "0"], ["30", "0"], ["0", "30"]];
    let built = |d: &mut Desk, offset: [&str; 2], angle: f64, flip: bool| {
        let mut shape = sweep(&straight, &wedge);
        if let SolidShape::Sweep {
            offset: o,
            angle: a,
            flip: f,
            ..
        } = &mut shape
        {
            *o = offset.map(String::from);
            *a = angle;
            *f = flip;
        }
        bounds(&d.build(vec![part(shape)]).unwrap())
    };
    // Across is to the left of the way the path goes, here north.
    assert_eq!(
        built(&mut d, ["0", "0"], 0.0, false),
        [0.0, 1000.0, 0.0, 30.0, 0.0, 30.0]
    );
    assert_eq!(
        built(&mut d, ["0", "0"], 0.0, true),
        [0.0, 1000.0, -30.0, 0.0, 0.0, 30.0]
    );
    assert_eq!(
        built(&mut d, ["100", "50"], 0.0, false),
        [0.0, 1000.0, 100.0, 130.0, 50.0, 80.0]
    );
    // Turned a quarter anticlockwise, across becomes up.
    assert_eq!(
        built(&mut d, ["0", "0"], 90.0, false),
        [0.0, 1000.0, -30.0, 0.0, 0.0, 30.0]
    );
}

#[test]
fn revolves_can_be_hollow_and_go_part_way_round() {
    let mut d = desk();
    let revolve = |profile: &[[&str; 2]], start: f64, end: f64| {
        part(SolidShape::Revolve {
            centre: ["0".into(), "0".into()],
            profile: list(profile),
            start,
            end,
        })
    };
    // A ring 50 thick about a hole of radius 100.
    let ring = [["100", "0"], ["150", "0"], ["150", "200"], ["100", "200"]];
    let prisms = d.build(vec![revolve(&ring, 0.0, 360.0)]).unwrap();
    assert_eq!(prisms.len(), 2);
    assert!(prisms.iter().all(|p| p.is_round));
    let round = 12.0 * (std::f64::consts::TAU / 24.0).sin();
    near(
        prisms.iter().map(volume).sum(),
        round * (150.0f64.powi(2) - 100.0f64.powi(2)) * 200.0,
    );

    // A quarter of a drum, in the north-east only.
    let drum = [["0", "0"], ["100", "0"], ["100", "50"], ["0", "50"]];
    let prisms = d.build(vec![revolve(&drum, 0.0, 90.0)]).unwrap();
    assert_eq!(prisms.len(), 1);
    near(volume(&prisms[0]), round / 4.0 * 10_000.0 * 50.0);
    assert_eq!(bounds(&prisms), [0.0, 100.0, 0.0, 100.0, 0.0, 50.0]);

    let why = d
        .build(vec![revolve(&drum[..2], 0.0, 90.0)])
        .unwrap_err()
        .to_string();
    assert!(why.contains("three corners"), "{why}");
}

#[test]
fn voids_are_taken_out_of_what_is_before_them() {
    let mut d = desk();
    let slab = block("Slab", ["0", "0", "0"], ["1000", "600", "100"]);
    let mut sink = block("Sink", ["200", "100", "40"], ["800", "500", "200"]);
    sink.void = true;
    let tap = block("Tap", ["400", "200", "40"], ["440", "240", "300"]);
    let prisms = d
        .build(vec![slab.clone(), sink.clone(), tap.clone()])
        .unwrap();
    let total: f64 = prisms.iter().map(volume).sum();
    let (slab_volume, hole, tap_volume) = (6e7, 600.0 * 400.0 * 60.0, 40.0 * 40.0 * 260.0);
    near(total, slab_volume - hole + tap_volume);
    // Last, it takes the tap too.
    let prisms = d.build(vec![slab.clone(), tap, sink.clone()]).unwrap();
    let total: f64 = prisms.iter().map(volume).sum();
    near(total, slab_volume - hole + 40.0 * 40.0 * 100.0);
    let file = d.p.doc.family_to_file(d.family).unwrap();
    let mut other = Document::new();
    let loaded = other
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.solids(loaded), d.p.doc.solids(d.family));

    sink.shape = SolidShape::Box {
        from: ["-1", "-1", "-1"].map(String::from),
        to: ["9999", "9999", "9999"].map(String::from),
    };
    let why = d.build(vec![slab, sink]).unwrap_err().to_string();
    assert!(why.contains("leave nothing"), "{why}");
}

#[test]
fn formulas_can_be_worked_out_on_their_own() {
    let d = desk();
    let ask = ["Width/2", "-Width", "40", "Nothing"].map(String::from);
    let found = d.p.doc.family_lengths(d.kind, &ask);
    assert_eq!(found, [Some(800.0), Some(-1600.0), Some(40.0), None]);
}

fn plane(name: &str, axis: FamilyAxis, at: &str) -> FamilyPlane {
    FamilyPlane {
        name: name.into(),
        axis,
        at: at.into(),
    }
}

/// The desk with its top tied to planes on its left and right.
fn tied() -> Desk {
    let mut d = desk();
    let family = d.family;
    let tie = d.p.doc.transact("Tie", |t| {
        t.add_family_plane(family, plane("Left", FamilyAxis::X, "-Width/2"))?;
        t.add_family_plane(family, plane("Right", FamilyAxis::X, "Width/2"))?;
        t.add_family_plane(family, plane("Middle", FamilyAxis::X, "(Left + Right)/2"))?;
        t.add_family_plane(family, plane("Top", FamilyAxis::Z, "730"))?;
        let mut solids = t.solids(family)?.to_vec();
        solids[0] = block("Top", ["Left", "-400", "Top - 30"], ["Right", "400", "Top"]);
        t.set_solids(family, solids)
    });
    tie.unwrap();
    d
}

/// Left, right, bottom and top of the first part.
fn sides(d: &Desk) -> [f64; 4] {
    let prism = &d.p.doc.prisms(d.kind, None, 200.0).unwrap()[0];
    let xs = prism.outline.iter().map(|p| p.x);
    let left = xs.clone().fold(f64::INFINITY, f64::min);
    [
        left,
        xs.fold(f64::NEG_INFINITY, f64::max),
        prism.low,
        prism.high,
    ]
}

#[test]
fn parts_follow_the_planes_they_are_tied_to() {
    let mut d = tied();
    let (family, kind) = (d.family, d.kind);
    assert_eq!(sides(&d), [-800.0, 800.0, 700.0, 730.0]);
    let go = |d: &mut Desk, index, to| {
        let t =
            d.p.doc
                .transact("Move", |t| t.move_family_plane(family, kind, index, to));
        t.map(|_| sides(d))
    };
    // One at a number just moves, and one that follows a length changes it.
    assert_eq!(go(&mut d, 3, 900.0), Ok([-800.0, 800.0, 870.0, 900.0]));
    assert_eq!(go(&mut d, 0, -500.0), Ok([-500.0, 500.0, 870.0, 900.0]));
    let width = d.p.doc.parameter(kind, d.width).unwrap().value;
    assert_eq!(width, Some(Value::Length(1000.0)));
    // It cannot go through the other side, nor can one set out from others move.
    assert!(go(&mut d, 1, -100.0).is_err());
    let error = go(&mut d, 2, 50.0).unwrap_err().to_string();
    assert!(error.contains("Middle"), "{error}");
    assert_eq!(sides(&d), [-500.0, 500.0, 870.0, 900.0]);
    d.p.doc.undo(1);
    assert_eq!(sides(&d)[1], 800.0);
}

#[test]
fn planes_can_be_renamed_and_taken_away() {
    let mut d = tied();
    let family = d.family;
    let change = |d: &mut Desk, f: &dyn Fn(&mut Transaction<'_>) -> Result<()>| {
        d.p.doc.transact("Change", |t| f(t))
    };
    change(&mut d, &|t| t.rename_family_plane(family, 0, "Left end")).unwrap();
    let left = |d: &Desk| d.p.doc.solids(family).unwrap()[0].shape.formulas()[0].clone();
    assert_eq!(left(&d), "Left end");
    assert_eq!(
        d.p.doc.family_planes(family).unwrap()[2].at,
        "(Left end + Right)/2"
    );
    // What was tied to it still follows the width.
    change(&mut d, &|t| t.remove_family_plane(family, 0)).unwrap();
    assert_eq!(left(&d), "(-Width/2)");
    assert_eq!(
        d.p.doc.family_planes(family).unwrap()[1].at,
        "((-Width/2) + Right)/2"
    );
    assert_eq!(sides(&d), [-800.0, 800.0, 700.0, 730.0]);

    // Names are used once, and planes only use those before them.
    for (name, at) in [
        ("Width", "0"),
        ("Right", "0"),
        ("2", "0"),
        ("New", "New"),
        ("New", "?"),
    ] {
        let new = plane(name, FamilyAxis::Y, at);
        assert!(change(&mut d, &|t| t.add_family_plane(family, new.clone())).is_err());
    }
    let early = change(&mut d, &|t| t.set_family_plane(family, 0, "Middle"));
    assert!(early.is_err());
    let clash = change(&mut d, &|t| {
        let def = NewParameter::new("Middle", DataType::Length, ParameterScope::Type);
        t.add_family_parameter(family, def, Value::Length(1.0))
            .map(|_| ())
    });
    assert!(clash.is_err());
    // A parameter that a plane uses stays, even if no part does.
    let width = d.width;
    let gone = change(&mut d, &|t| {
        t.set_solids(family, vec![])?;
        t.delete(width).map(|_| ())
    });
    assert!(matches!(gone, Err(Error::InUse(_))), "{gone:?}");
}

#[test]
fn planes_go_with_a_family_to_its_file() {
    let d = tied();
    let text = d.p.doc.family_to_file(d.family).unwrap();
    let mut other = project().doc;
    let load = |doc: &mut Document| doc.transact("Load", |t| t.load_family_file(&text)).unwrap();
    let family = load(&mut other);
    assert_eq!(other.family_planes(family), d.p.doc.family_planes(d.family));
    assert_eq!(load(&mut other), family, "brought up to date");
    assert_eq!(other.solids(family), d.p.doc.solids(d.family));
}

#[test]
fn doors_have_planes_that_follow_the_opening_and_the_wall() {
    let mut p = project();
    let made = p.doc.transact("Door", |t| {
        let family = t.load_family("Door", Category::Doors)?;
        t.add_family_plane(family, plane("Jamb", FamilyAxis::X, "Width/2"))?;
        t.add_family_plane(family, plane("Outside", FamilyAxis::Y, "Wall Thickness/2"))?;
        Ok((family, t.create_type(family, "Type 1")?))
    });
    let (family, kind) = made.unwrap();
    let names = ["Jamb", "Outside"].map(String::from);
    assert_eq!(p.doc.family_lengths(kind, &names)[1], Some(100.0));
    let moved = p
        .doc
        .transact("Move", |t| t.move_family_plane(family, kind, 0, 500.0));
    moved.unwrap();
    let width = p.doc.parameter(kind, BuiltIn::Width).unwrap().value;
    assert_eq!(width, Some(Value::Length(1000.0)));
    let wall = p
        .doc
        .transact("Move", |t| t.move_family_plane(family, kind, 1, 150.0));
    assert!(wall.unwrap_err().to_string().contains("wall"));
}

#[test]
fn parts_can_be_for_some_levels_of_detail() {
    use DetailLevel::{Coarse, Fine, Medium};
    let mut d = desk();
    let mut whole = block("Whole", ["0", "0", "0"], ["1000", "600", "100"]);
    whole.levels = Levels::new([Coarse]);
    let slab = block("Slab", ["0", "0", "0"], ["1000", "600", "100"]);
    let mut sink = block("Sink", ["200", "100", "40"], ["800", "500", "200"]);
    sink.void = true;
    sink.levels = Levels::new([Fine]);
    d.build(vec![slab.clone(), sink.clone()]).unwrap();
    let model = BuildingModel::new(&d.p.doc);
    let size = |detail| -> f64 {
        let parts = model.components()[&d.desk].parts_at(detail);
        parts.map(volume).sum()
    };
    let hole = 600.0 * 400.0 * 60.0;
    near(size(Coarse), 6e7);
    near(size(Medium), 6e7);
    near(size(Fine), 6e7 - hole);

    // One for each end of the range, of which only one is ever there.
    let mut close = slab.clone();
    close.levels = Levels::new([Medium, Fine]);
    d.build(vec![whole, close, sink.clone()]).unwrap();
    let file = d.p.doc.family_to_file(d.family).unwrap();
    let mut other = Document::new();
    let loaded = other
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.solids(loaded), d.p.doc.solids(d.family));

    let mut never = slab;
    never.levels = Levels::new([]);
    let refused = d.build(vec![never]).unwrap_err().to_string();
    assert!(refused.contains("one level of detail"), "{refused}");
}

#[test]
fn parts_can_be_for_some_sides_and_plans() {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
    let mut d = desk();
    let slab = block("Slab", ["0", "0", "0"], ["1000", "600", "100"]);
    let mut handle = block("Handle", ["0", "-20", "50"], ["100", "0", "60"]);
    handle.in_side = false;
    handle.in_plan = false;
    handle.when_cut = true;
    d.build(vec![slab, handle]).unwrap();
    let looks = |doc: &Document, desk, (x, y): (f64, f64)| {
        let shape = doc.component_as_built(desk).unwrap();
        shape
            .parts_at(Sight::along(DetailLevel::Coarse, (x, y)))
            .count()
    };
    let (north, east) = ((0.0, 1.0), (1.0, 0.0));
    let doc = &d.p.doc;
    assert_eq!(looks(doc, d.desk, north), 2);
    assert_eq!(looks(doc, d.desk, (0.0, -1.0)), 2, "and from the back");
    assert_eq!(looks(doc, d.desk, east), 1);
    assert_eq!(looks(doc, d.desk, (-1.0, 0.2)), 1, "nearer the side");
    let shape = doc.component_as_built(d.desk).unwrap();
    assert_eq!(shape.parts_at(DetailLevel::Coarse).count(), 2, "in 3D");
    let on_plan = |cut| shape.prisms.iter().filter(|p| p.is_on_plan(cut)).count();
    let floor = shape.extent().0;
    assert_eq!([55.0, 80.0].map(|z| on_plan(floor + z)), [2, 1]);

    // Turned and mirrored, its sides go with it.
    let mut turn = |angle| {
        let desk = d.desk;
        let doc = &mut d.p.doc;
        doc.transact("Turn", |t| t.set_rotation(desk, angle))
            .unwrap();
        [north, east].map(|way| looks(doc, desk, way))
    };
    assert_eq!(turn(FRAC_PI_2), [1, 2]);
    assert_eq!(turn(FRAC_PI_4), [2, 2], "half way is the front");
    assert_eq!(turn(FRAC_PI_4 - 0.4), [2, 1]);

    let file = d.p.doc.family_to_file(d.family).unwrap();
    let mut other = Document::new();
    let loaded = other
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert_eq!(other.solids(loaded), d.p.doc.solids(d.family));
}

#[test]
fn parts_are_drawn_as_subcategories() {
    let mut d = desk();
    let family = d.family;
    let red = Color {
        r: 200,
        g: 10,
        b: 10,
    };
    let (style, felt) =
        d.p.doc
            .transact("Drawers", |t| {
                let style = t.add_subcategory(Category::Furniture, "Tops")?;
                let felt = t.add_material("Felt")?;
                let mut made = t.material(felt)?.clone();
                made.coat.color = red;
                t.set_material(felt, made)?;
                let mut solids = t.solids(family)?.to_vec();
                solids[0].part = "Tops".into();
                t.set_solids(family, solids)?;
                Ok((style, felt))
            })
            .unwrap();
    let prisms = |d: &Desk| d.p.doc.prisms(d.kind, Some(d.desk), 200.0).unwrap();
    assert_eq!(prisms(&d)[0].part, Some(style));
    assert_eq!(prisms(&d)[0].color, WOOD);
    // What the subcategory is made of, as its parts do not say.
    let made = ObjectStyle {
        material: Some(felt),
        ..ObjectStyle::default()
    };
    d.p.doc
        .transact("Felt", |t| {
            t.set_object_style(Category::Furniture, Some("Tops"), made)
        })
        .unwrap();
    assert_eq!(prisms(&d)[0].color, red);
    // One that is not there cannot be used.
    let mut solids = d.p.doc.solids(family).unwrap().to_vec();
    solids[0].part = "Legs".into();
    assert!(
        d.p.doc
            .transact("Bad", |t| t.set_solids(family, solids))
            .is_err()
    );
    // A new name follows it into its families.
    d.p.doc
        .transact("Rename", |t| t.rename(style, "Desk tops"))
        .unwrap();
    assert_eq!(d.p.doc.solids(family).unwrap()[0].part, "Desk tops");
    // Families take theirs to other projects.
    let file = d.p.doc.family_to_file(family).unwrap();
    let mut other = project();
    let loaded = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    assert!(
        other
            .doc
            .subcategories(Category::Furniture)
            .contains(&"Desk tops")
    );
    assert_eq!(other.doc.solids(loaded).unwrap()[0].part, "Desk tops");
    // Without it, the part is as the rest.
    d.p.doc
        .transact("Delete", |t| t.delete(style).map(drop))
        .unwrap();
    assert_eq!(d.p.doc.solids(family).unwrap()[0].part, "");
    assert_eq!(prisms(&d)[0].part, None);
    let built_in =
        d.p.doc
            .object_style_id(Category::Doors, Some("Glass"))
            .unwrap();
    assert!(
        d.p.doc
            .transact("Delete", |t| t.delete(built_in).map(drop))
            .is_err()
    );
}

#[test]
fn a_mesh_clashes_only_where_it_is() {
    let mut p = project();
    let l1 = p.l1;
    // A frame 1000 wide and high round an opening of 600, 200 deep.
    let round = [
        [0.0, 0.0],
        [200.0, 0.0],
        [200.0, 800.0],
        [800.0, 800.0],
        [800.0, 0.0],
        [1000.0, 0.0],
        [1000.0, 1000.0],
        [0.0, 1000.0],
    ];
    let points = [0.0, 200.0].map(|y| round.map(|[x, z]| [x, y, z]));
    let mut faces = vec![vec![(0..8).collect()], vec![(8..16).rev().collect()]];
    faces.extend((0..8).map(|i| vec![vec![(i + 1) % 8, i, i + 8, (i + 1) % 8 + 8]]));
    let mesh = Mesh::new(points.concat(), faces).unwrap();
    near(mesh.volume(), (1e6 - 600.0 * 800.0) * 200.0);
    let solid = Solid {
        shape: SolidShape::Mesh(std::sync::Arc::new(mesh)),
        ..block("Frame", ["0"; 3], ["1"; 3])
    };
    let duct = |t: &mut Transaction<'_>, x: f64| {
        let (kind, system) = (t.types_in(Category::Ducts)[0], t.systems()[0]);
        let ends = [-1000.0, 1000.0].map(|y| (Point2::new(x, y), 400.0));
        t.create_run(kind, l1, system, ends, [100.0, 100.0])
    };
    let (frame, through) = p
        .doc
        .transact("Frame", |t| {
            let family = t.load_family("Frame", Category::GenericModels)?;
            t.set_solids(family, vec![solid])?;
            let kind = t.create_type(family, "Frame")?;
            let frame = t.place_component(kind, l1, 0.0, Point2::new(0.0, 0.0))?;
            duct(t, 500.0)?;
            Ok((frame, duct(t, 100.0)?))
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let sides = [Category::GenericModels, Category::Ducts].map(|c| BTreeSet::from([c]));
    let found = model.clashes(&p.doc, &sides[0], &sides[1]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].pair, [frame, through]);
}

#[test]
fn a_family_keeps_its_types_and_parameters_through_undo_and_deletion() {
    let Desk {
        p, family, kind, ..
    } = desk();
    let mut doc = p.doc;
    let other = doc
        .transact("Type", |t| t.create_type(family, "Other"))
        .unwrap();
    assert_eq!(doc.types_of(family), [kind, other]);
    doc.undo(1);
    assert_eq!(doc.types_of(family), [kind]);
    doc.redo(1);
    doc.transact("Delete", |t| t.delete(other)).unwrap();
    assert_eq!(doc.types_of(family), [kind]);
    doc.undo(3);
    assert!(doc.types_of(family).is_empty());
    doc.redo(1);
    // The parts are worked out from the parameters of the family.
    assert_eq!(doc.types_of(family), [kind]);
    assert!(!doc.prisms(kind, None, 200.0).unwrap().is_empty());
}
