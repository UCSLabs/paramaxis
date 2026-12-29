use std::collections::{BTreeMap, BTreeSet};

use paramaxis_core::*;
use paramaxis_exchange::{Imported, left_out, read_ifc, write_ifc};

const WHEN: &str = "2026-01-02T03:04:05";

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn line(x: f64, y: f64, to_x: f64, to_y: f64) -> Line2 {
    Line2::new(at(x, y), at(to_x, to_y))
}

fn rectangle(x: f64, y: f64, to_x: f64, to_y: f64) -> Loop {
    vec![at(x, y), at(to_x, y), at(to_x, to_y), at(x, to_y)]
}

/// A small house with one of most things.
fn house() -> Document {
    let mut doc = Document::new();
    doc.transact("House", build).unwrap();
    doc
}

fn build(t: &mut Transaction<'_>) -> Result<()> {
    t.set_project(ProjectInfo {
        name: "A “small” house".into(),
        ..Default::default()
    })?;
    let ground = t.create_level(Some("Ground"), 0.0)?;
    let first = t.create_level(Some("First"), 3000.0)?;
    t.create_grid(Some("A"), line(0.0, -2000.0, 0.0, 8000.0))?;
    t.create_grid(Some("1"), line(-2000.0, 0.0, 9000.0, 0.0))?;
    let (east, north) = (Point2::new(9000.0, 0.0), Point2::new(0.0, 9000.0));
    let round = Line2::around(Point2::new(0.0, 0.0), east, north, true);
    t.create_grid(Some("R"), round)?;
    // Three corners, which would all be on a circle as well, and an arc.
    let turned = [
        line(-2000.0, 9000.0, 1000.0, 9000.0),
        line(1000.0, 9000.0, 1000.0, 12_000.0),
        Line2::arc(
            Point2::new(1000.0, 12_000.0),
            Point2::new(5000.0, 13_000.0),
            0.3,
        ),
    ];
    t.create_jointed_grid(Some("T"), &turned)?;

    let brick = t.add_material("Brick")?;
    let cavity = t.duplicate_type(t.default_wall_type(), "Cavity")?;
    let facing = Layer {
        material: Some(brick),
        ..Layer::new(LayerFunction::Finish, 100.0)
    };
    let core = Layer::new(LayerFunction::Structure, 190.0);
    let plaster = Layer::new(LayerFunction::Finish, 10.0);
    t.set_structure(
        cavity,
        WallStructure::new(vec![facing], vec![core], vec![plaster])?,
    )?;
    let mut walls = vec![];
    // Clockwise, so that the exterior on the left is outside.
    let round = rectangle(0.0, 0.0, 8000.0, 6000.0);
    for i in 0..4 {
        let (from, to) = (round[(4 - i) % 4], round[3 - i]);
        let up = WallExtent::UpToLevel(first);
        walls.push(t.create_wall(&WallPlacement::new(
            cavity,
            ground,
            Line2::new(from, to),
            up,
        ))?);
    }
    let curved = Line2::arc(at(10_000.0, 0.0), at(10_000.0, 4000.0), 0.5);
    let up = WallExtent::Up(2400.0);
    t.create_wall(&WallPlacement {
        base_offset: 150.0,
        ..WallPlacement::new(t.default_wall_type(), ground, curved, up)
    })?;

    let place = |t: &mut Transaction<'_>, design, host, along, sill, opens_out, hinge_far| {
        let family = t.load_design(
            &format!("{design:?} {along} {opens_out} {hinge_far}"),
            design,
        )?;
        let type_id = t.create_type(family, "Type")?;
        let placed = t.place_opening(&OpeningPlacement {
            type_id,
            host,
            level: ground,
            along,
            sill,
            opens_out,
            hinge_far,
        })?;
        t.set_parameter(placed, BuiltIn::Mark, Value::Text(format!("{design:?}")))
    };
    place(t, Design::SingleDoor, walls[0], 1500.0, 0.0, true, true)?;
    place(t, Design::SingleDoor, walls[1], 1500.0, 0.0, true, false)?;
    place(t, Design::SingleDoor, walls[2], 1500.0, 0.0, false, true)?;
    place(t, Design::SingleDoor, walls[3], 1500.0, 0.0, false, false)?;
    place(t, Design::DoubleDoor, walls[1], 4500.0, 0.0, false, false)?;
    place(
        t,
        Design::SlidingWindow,
        walls[0],
        4000.0,
        900.0,
        true,
        false,
    )?;
    place(
        t,
        Design::CasementWindow,
        walls[2],
        4000.0,
        900.0,
        true,
        false,
    )?;
    t.create_wall_opening(walls[3], ground, 6000.0, 500.0, [700.0, 800.0])?;

    let slab = |t: &mut Transaction<'_>, category, level, offset, loops: Boundary| {
        let kind = t.types_in(category)[0];
        t.create_slab(kind, level, offset, loops)
    };
    let floor = vec![round.clone(), rectangle(3000.0, 2000.0, 4000.0, 4000.0)];
    slab(t, Category::Floors, ground, 0.0, floor.into())?;
    let ceiling = vec![rectangle(200.0, 200.0, 7800.0, 5800.0)];
    slab(t, Category::Ceilings, ground, 2500.0, ceiling.into())?;
    let hips = Boundary {
        profile: None,
        loops: vec![rectangle(-500.0, -500.0, 8500.0, 6500.0)],
        slopes: vec![vec![Some(0.5), None, Some(0.5), Some(0.7)]],
        bulges: vec![],
    };
    let roof = slab(t, Category::Roofs, first, 0.0, hips)?;
    // One wall is under an eave, and the other under a gable.
    t.attach_top(walls[1], Some(roof))?;
    t.attach_top(walls[2], Some(roof))?;

    let stair = t.types_in(Category::Stairs)[0];
    let up = TopConstraint::Level {
        level: first,
        offset: 0.0,
    };
    t.create_stair(
        stair,
        ground,
        up,
        900.0,
        vec![line(1000.0, 1000.0, 6000.0, 1000.0)],
    )?;

    let chair = t.load_family("Chair", Category::Furniture)?;
    let seat = Solid {
        name: "Seat".into(),
        shape: SolidShape::Box {
            from: ["-200", "-250", "400"].map(String::from),
            to: ["200", "250", "450"].map(String::from),
        },
        color: Color {
            r: 10,
            g: 20,
            b: 30,
        },
        visible: String::new(),
        material: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    };
    t.set_solids(chair, vec![seat])?;
    let chair = t.create_type(chair, "Oak")?;
    for (i, turn) in [0.0, 0.5, 2.0].into_iter().enumerate() {
        let x = 5000.0 + 700.0 * i as f64;
        let placed = t.place_component(chair, ground, 20.0, at(x, 4500.0))?;
        t.set_rotation(placed, turn)?;
    }
    let room = t.create_room(ground, at(1000.0, 5000.0))?;
    t.set_parameter(room, BuiltIn::Name, Value::Text("Kitchen".into()))?;
    t.set_parameter(room, BuiltIn::Number, Value::Text("G01".into()))
}

fn there_and_back(doc: &Document) -> (String, Imported) {
    let text = write_ifc(doc, &BuildingModel::new(doc), "House", WHEN);
    let imported = read_ifc(&text).unwrap();
    (text, imported)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).max(1.0)
}

fn marked(doc: &Document, model: &BuildingModel) -> BTreeMap<String, Vec<String>> {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for wall in model.walls().values() {
        for o in wall.openings() {
            let mark = doc
                .parameter(o.id, BuiltIn::Mark)
                .ok()
                .and_then(|p| p.value);
            // Which way it opens, whichever way the wall runs.
            let (dx, dy) = wall.geometry.centerline.direction_at(o.from);
            let side = if o.opens_out { 1.0 } else { -1.0 };
            let hinge = wall
                .geometry
                .centerline
                .at(if o.hinge_far { o.to } else { o.from });
            let size = [
                o.to - o.from,
                o.top - o.bottom,
                o.bottom,
                -dy * side,
                dx * side,
            ];
            let size = size.into_iter().chain([hinge.x, hinge.y]);
            let size = size.map(|v| format!("{:.0}", v + 0.0).replace("-0", "0"));
            let text = format!("{:?} {:?}", o.design, size.collect::<Vec<_>>());
            all.entry(format!("{mark:?}")).or_default().push(text);
        }
    }
    all.values_mut().for_each(|v| v.sort());
    all
}

#[test]
fn a_house_comes_back_as_it_was() {
    let doc = house();
    let (_, imported) = there_and_back(&doc);
    let (before, after) = (BuildingModel::new(&doc), BuildingModel::new(&imported.doc));
    let new = &imported.doc;
    assert_eq!(new.project().name, "A “small” house");
    let levels = |doc: &Document| -> Vec<(String, f64)> {
        let levels = doc.levels().into_iter();
        levels
            .map(|l| (doc.name(l).unwrap().into(), doc.elevation(l).unwrap()))
            .collect()
    };
    assert_eq!(levels(new), levels(&doc));
    assert_eq!(new.grids().len(), 6);
    let turned = new.grids().into_iter().find(|g| new.name(g.0) == Ok("T"));
    let turned = new.grid_parts(turned.unwrap().0).unwrap();
    assert_eq!(turned.len(), 3, "{turned:?}");
    assert!((turned[2].bulge - 0.3).abs() < 1e-3 && !turned[1].is_arc());
    assert!((turned[1].end.y - 12_000.0).abs() < 0.1);
    let round = new.grids().into_iter().find(|g| new.name(g.0) == Ok("R"));
    let (centre, radius) = round.unwrap().1.circle().expect("it still curves");
    assert!(centre.x.hypot(centre.y) < 0.1 && (radius - 9000.0).abs() < 0.1);

    let walls = |m: &BuildingModel| -> Vec<[f64; 3]> {
        let mut walls: Vec<_> = m
            .walls()
            .values()
            .map(|w| {
                [
                    w.volume(),
                    w.geometry.length(),
                    w.geometry.centerline.sweep(),
                ]
            })
            .collect();
        walls.sort_by(|a, b| a[0].total_cmp(&b[0]));
        walls
    };
    assert_eq!(marked(&doc, &before), marked(new, &after));
    let (old_walls, new_walls) = (walls(&before), walls(&after));
    assert_eq!(new_walls.len(), 5);
    // The stair cannot be edited as what it was, but nothing of it is lost.
    assert!(imported.notes.is_empty(), "{:?}", imported.notes);
    for (a, b) in old_walls.iter().zip(&new_walls) {
        assert!(a.iter().zip(b).all(|(a, b)| near(*a, *b)), "{a:?} {b:?}");
    }
    assert_eq!(marked(&doc, &before), marked(new, &after));

    let slabs = |m: &BuildingModel| -> Vec<(String, f64, f64, f64)> {
        let slabs = m.slabs().values();
        let mut slabs: Vec<_> = slabs
            .map(|s| (format!("{:?}", s.category), s.bottom, s.top, s.volume()))
            .collect();
        slabs.sort_by(|a, b| a.0.cmp(&b.0));
        slabs
    };
    for (a, b) in slabs(&before).iter().zip(slabs(&after)) {
        assert!(
            a.0 == b.0 && near(a.1, b.1) && near(a.2, b.2) && near(a.3, b.3),
            "{a:?} {b:?}"
        );
    }
    assert_eq!(after.slabs().len(), 3);

    // The layers are still in the right order.
    let cavity = new.types_of(new.wall_family()).into_iter();
    let cavity = cavity.filter(|t| new.name(*t) == Ok("Cavity"));
    let cavity: Vec<_> = cavity.collect();
    let structure = new.wall_structure(cavity[0]).unwrap();
    assert_eq!(structure.exterior()[0].thickness, 100.0);
    assert_eq!(
        new.name(structure.exterior()[0].material.unwrap()),
        Ok("Brick")
    );
    assert_eq!(structure.core()[0].thickness, 190.0);
    assert_eq!(structure.interior()[0].thickness, 10.0);

    // What was already there is used again, rather than copied.
    assert_eq!(new.types_of(new.wall_family()).len(), 2);

    let room = after.rooms().values().next().unwrap();
    let old_room = before.rooms().values().next().unwrap();
    assert_eq!((&*room.name, &*room.number), ("Kitchen", "G01"));
    assert!(near(room.area(), old_room.area()) && room.area() > 0.0);
}

#[test]
fn things_that_are_alike_share_a_family() {
    let doc = house();
    let (_, imported) = there_and_back(&doc);
    let new = &imported.doc;
    let chairs = new.types_in(Category::Furniture);
    assert_eq!(chairs.len(), 1);
    assert_eq!(new.name(chairs[0]), Ok("Oak"));
    let family = new.family_of(chairs[0]).unwrap();
    assert_eq!(new.name(family), Ok("Chair"));
    assert_eq!(new.solids(family).unwrap()[0].color.b, 30);
    let placed = new.instances_of(chairs[0]);
    assert_eq!(placed.len(), 3);
    let model = BuildingModel::new(new);
    let old = BuildingModel::new(&doc);
    let corners = |m: &BuildingModel| -> Vec<Point2> {
        let chairs = m.components().values();
        let chairs = chairs.filter(|c| c.category == Category::Furniture);
        let mut all: Vec<_> = chairs.flat_map(|c| c.prisms[0].outline.clone()).collect();
        all.sort_by_key(|p| [p.x, p.y].map(|v| v.round() as i64));
        all
    };
    for (a, b) in corners(&old).iter().zip(corners(&model)) {
        assert!(line(a.x, a.y, b.x, b.y).length() < 0.1, "{a:?} {b:?}");
    }
    // The stair has come across as a lump, which is worth saying.
    assert_eq!(new.types_in(Category::GenericModels).len(), 1);
}

#[test]
fn curtain_walls_are_still_curtain_walls() {
    let mut doc = Document::new();
    doc.transact("Curtain", |t| {
        let level = t.create_level(None, 0.0)?;
        t.add_curtain_type()?;
        let types = t.types_of(t.wall_family()).into_iter();
        let mut curtain = types.filter(|k| t.curtain_grid(*k).is_some());
        let kind = curtain.next().unwrap();
        let up = WallExtent::Up(3000.0);
        let along = line(0.0, 0.0, 6000.0, 0.0);
        t.create_wall(&WallPlacement::new(kind, level, along, up))
    })
    .unwrap();
    let (_, imported) = there_and_back(&doc);
    let model = BuildingModel::new(&imported.doc);
    let wall = model.walls().values().next().unwrap();
    assert!(wall.curtain.is_some());
    assert!(near(wall.geometry.length(), 6000.0) && near(wall.geometry.height(), 3000.0));
    assert_eq!(model.walls().len(), 1);
    assert_eq!(model.components().len(), 1);
}

#[test]
fn services_go_out_in_their_systems() {
    let mut doc = Document::new();
    doc.transact("Run", |t| {
        let level = t.create_level(None, 0.0)?;
        let system = t.systems_for(RunKind::Pipe)[0];
        let kind = t.types_in(Category::Pipes)[0];
        let ends = [(at(0.0, 0.0), 300.0), (at(3000.0, 0.0), 300.0)];
        t.create_run(kind, level, system, ends, [22.0; 2])
    })
    .unwrap();
    let text = write_ifc(&doc, &BuildingModel::new(&doc), "Pipes", WHEN);
    let lines = text.lines().filter_map(entity);
    let of = |wanted: &str| -> Vec<_> {
        let found = lines.clone().filter(|(_, kind, _)| *kind == wanted);
        found.collect()
    };
    let (pipe, system) = (&of("IFCPIPESEGMENT")[0], &of("IFCDISTRIBUTIONSYSTEM")[0]);
    // Counts from the published schema.
    assert_eq!((pipe.2.len(), system.2.len()), (9, 7));
    assert_eq!(system.2[5], "'Domestic Cold Water'");
    let group = &of("IFCRELASSIGNSTOGROUP")[0].2;
    assert_eq!(group[4], format!("(#{})", pipe.0));
    assert_eq!(group[6], format!("#{}", system.0));
}

/// How many values each kind of entity has, from the published schema.
const COUNTS: &[(&str, usize)] = &[
    ("IFCRELDEFINESBYTYPE", 6),
    ("IFCDOORTYPE", 13),
    ("IFCFURNITURETYPE", 11),
    ("IFCREINFORCINGBARTYPE", 16),
    ("IFCSPACETYPE", 11),
    ("IFCWINDOWTYPE", 13),
    ("IFCAPPLICATION", 4),
    ("IFCARBITRARYCLOSEDPROFILEDEF", 3),
    ("IFCARBITRARYPROFILEDEFWITHVOIDS", 4),
    ("IFCAXIS2PLACEMENT3D", 3),
    ("IFCBUILDING", 12),
    ("IFCBUILDINGSTOREY", 10),
    ("IFCCARTESIANPOINT", 1),
    ("IFCCARTESIANPOINTLIST2D", 1),
    ("IFCCARTESIANPOINTLIST3D", 1),
    ("IFCCOLOURRGB", 4),
    ("IFCCOVERING", 9),
    ("IFCDIRECTION", 1),
    ("IFCDOOR", 13),
    ("IFCEXTRUDEDAREASOLID", 4),
    ("IFCFURNITURE", 9),
    ("IFCGEOMETRICCURVESET", 1),
    ("IFCGEOMETRICREPRESENTATIONCONTEXT", 6),
    ("IFCGEOMETRICREPRESENTATIONSUBCONTEXT", 10),
    ("IFCGRID", 11),
    ("IFCGRIDAXIS", 3),
    ("IFCINDEXEDPOLYCURVE", 3),
    ("IFCINDEXEDPOLYGONALFACE", 1),
    ("IFCLOCALPLACEMENT", 2),
    ("IFCMAPCONVERSION", 8),
    ("IFCMATERIAL", 3),
    ("IFCMATERIALLAYER", 7),
    ("IFCMATERIALLAYERSET", 3),
    ("IFCMATERIALLAYERSETUSAGE", 5),
    ("IFCOPENINGELEMENT", 9),
    ("IFCMEMBER", 9),
    ("IFCORGANIZATION", 5),
    ("IFCOWNERHISTORY", 8),
    ("IFCPERSON", 8),
    ("IFCPERSONANDORGANIZATION", 3),
    ("IFCPIPESEGMENT", 9),
    ("IFCPOLYGONALFACESET", 4),
    ("IFCPOLYLINE", 1),
    ("IFCPRODUCTDEFINITIONSHAPE", 3),
    ("IFCPROJECT", 9),
    ("IFCPROJECTEDCRS", 7),
    ("IFCPROPERTYSET", 5),
    ("IFCPROPERTYSINGLEVALUE", 4),
    ("IFCPROPERTYENUMERATEDVALUE", 4),
    ("IFCRELAGGREGATES", 6),
    ("IFCRELASSOCIATESMATERIAL", 6),
    ("IFCRELCONTAINEDINSPATIALSTRUCTURE", 6),
    ("IFCRELDEFINESBYPROPERTIES", 6),
    ("IFCRELFILLSELEMENT", 6),
    ("IFCRELVOIDSELEMENT", 6),
    ("IFCROOF", 9),
    ("IFCSHAPEREPRESENTATION", 4),
    ("IFCSITE", 14),
    ("IFCSIUNIT", 4),
    ("IFCSLAB", 9),
    ("IFCSPACE", 11),
    ("IFCSTAIR", 9),
    ("IFCSTYLEDITEM", 3),
    ("IFCSURFACESTYLE", 3),
    ("IFCSURFACESTYLESHADING", 2),
    ("IFCUNITASSIGNMENT", 1),
    ("IFCWALL", 9),
    ("IFCWINDOW", 13),
];

/// Splits a line into its number, its kind and its values.
fn entity(line: &str) -> Option<(u64, &str, Vec<String>)> {
    let (id, rest) = line.strip_prefix('#')?.split_once('=')?;
    let (kind, rest) = rest.split_once('(')?;
    let (mut depth, mut quoted) = (0, false);
    let mut values = vec![String::new()];
    for c in rest.strip_suffix(");")?.chars() {
        quoted ^= c == '\'';
        depth += i32::from(c == '(' && !quoted) - i32::from(c == ')' && !quoted);
        if c == ',' && depth == 0 && !quoted {
            values.push(String::new());
        } else {
            values.last_mut()?.push(c);
        }
    }
    Some((id.parse().ok()?, kind, values))
}

#[test]
fn what_is_written_fits_the_schema() {
    fits_the_schema(&house());
}

fn fits_the_schema(doc: &Document) {
    let (text, _) = there_and_back(doc);
    assert!(text.starts_with("ISO-10303-21;\nHEADER;") && text.is_ascii());
    assert!(text.trim_end().ends_with("END-ISO-10303-21;"));
    let lines = text.lines().filter(|l| l.starts_with('#'));
    let entities: Vec<_> = lines.map(|l| entity(l).expect(l)).collect();
    let mut guids = std::collections::BTreeSet::new();
    for (id, kind, values) in &entities {
        let expected = COUNTS.iter().find(|(k, _)| k == kind).map(|(_, n)| *n);
        // Most types have the same, and it is IfcOpenShell that checks them all.
        let expected = expected.or(kind.ends_with("TYPE").then_some(10));
        let expected = expected.unwrap_or_else(|| panic!("{kind} is unexpected"));
        assert_eq!(values.len(), expected, "{kind}: {values:?}");
        for part in values.join(",").split('#').skip(1) {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            // Only text has a # with no number.
            if let Ok(to) = digits.parse::<u64>() {
                assert!(to < *id, "#{id} refers forwards to #{to}");
            }
        }
        let rooted = values[0].len() == 24 && values[0].starts_with('\'') && values.len() > 4;
        if rooted {
            assert!(
                guids.insert(values[0].clone()),
                "{kind} shares its identifier"
            );
            assert!(('0'..='3').contains(&values[0].chars().nth(1).unwrap()));
        }
    }
    assert!(guids.len() > 50);
    // Saved again, everything keeps its identifier.
    let (again, _) = there_and_back(doc);
    assert_eq!(text, again);
}

#[test]
fn trims_go_out_and_reveals_are_part_of_their_wall() {
    let mut doc = house();
    let walls = doc.wall_shapes();
    let wall = *walls.keys().next().unwrap();
    doc.transact("Trim", |t| {
        let of = |t: &Transaction<'_>, c| t.types_in(c)[0];
        t.create_wall_trim(of(t, Category::WallSweeps), wall, true, 0.0)?;
        t.create_wall_trim(of(t, Category::WallReveals), wall, false, 500.0)?;
        let level = t.levels()[1];
        let outline = vec![rectangle(20_000.0, 0.0, 24_000.0, 3000.0)];
        let roof = t.create_slab(of(t, Category::Roofs), level, 0.0, outline)?;
        t.create_edging(of(t, Category::Fascias), roof, &[0, 2].into())?;
        t.create_edging(of(t, Category::Gutters), roof, &[0].into())
    })
    .unwrap();
    fits_the_schema(&doc);
    let (text, imported) = there_and_back(&doc);
    assert!(text.contains(".MOLDING.") && text.contains(".GUTTER."));
    // The wall comes back as thick as it is.
    let widths = |walls: &BTreeMap<ElementId, WallShape>| {
        let all = walls.values().map(|w| w.geometry.width.round() as i64);
        let mut all: Vec<_> = all.collect();
        all.sort_unstable();
        all
    };
    assert_eq!(widths(&walls), widths(&imported.doc.wall_shapes()));
}

#[test]
fn what_slopes_one_way_comes_back_sloping() {
    let mut doc = house();
    let made = doc.transact("Slopes", |t| {
        let level = t.levels()[0];
        let arrow = SlopeArrow {
            line: line(21_000.0, 1000.0, 23_000.0, 2000.0),
            tail: 0.0,
            head: 120.0,
        };
        let kinds = [Category::Floors, Category::Soffits, Category::Roofs];
        let made = kinds.map(|category| {
            let boundary = Boundary {
                profile: Some(arrow.into()),
                ..vec![rectangle(20_000.0, 0.0, 24_000.0, 3000.0)].into()
            };
            t.create_slab(t.types_in(category)[0], level, 2000.0, boundary)
        });
        made.into_iter().collect::<Result<Vec<_>>>()
    });
    fits_the_schema(&doc);
    let (_, imported) = there_and_back(&doc);
    let model = BuildingModel::new(&imported.doc);
    let place = Point2::new(23_000.0, 2000.0);
    for id in made.unwrap() {
        let was = doc.slab_shape(id).unwrap();
        let is = |s: &&SlabShape| s.category == was.category && s.covers(place);
        let now = model.slabs().values().find(is).unwrap();
        assert!((now.underside(place).unwrap() - was.underside(place).unwrap()).abs() < 0.1);
        assert!((now.volume() / was.volume() - 1.0).abs() < 1e-3);
        assert!((now.thickness - was.thickness).abs() < 1.0);
    }
}

#[test]
fn walls_go_out_with_their_profiles() {
    let mut doc = house();
    doc.transact("Notched", |t| {
        let line = line(20_000.0, 0.0, 25_000.0, 0.0);
        let level = t.levels()[0];
        let wall = WallPlacement::new(t.default_wall_type(), level, line, WallExtent::Up(3000.0));
        let wall = t.create_wall(&wall)?;
        // As high as it was in the middle, but not at one end.
        let outline = vec![
            at(0.0, 0.0),
            at(5000.0, 0.0),
            at(5000.0, 1234.5),
            at(4000.0, 1234.5),
            at(4000.0, 3000.0),
            at(0.0, 3000.0),
        ];
        t.set_wall_profile(wall, Some(vec![outline].into()))
    })
    .unwrap();
    fits_the_schema(&doc);
    let (text, _) = there_and_back(&doc);
    assert!(text.contains("1234.5"));
}

#[test]
fn rooms_go_out_as_high_as_they_are() {
    let mut doc = house();
    doc.transact("Higher", |t| {
        let rooms = t.types_in(Category::Rooms).into_iter();
        let rooms: Vec<_> = rooms.flat_map(|k| t.instances_of(k)).collect();
        for room in rooms {
            t.set_parameter(room, BuiltIn::LimitOffset, Value::Length(6000.0))?;
        }
        // The roof is all that is left over them.
        for ceiling in t.instances_of(t.types_in(Category::Ceilings)[0]) {
            t.delete(ceiling)?;
        }
        Ok(())
    })
    .unwrap();
    let model = BuildingModel::new(&doc);
    assert!(model.rooms().values().any(|r| r.lids.len() > 1));
    fits_the_schema(&doc);
    let (_, imported) = there_and_back(&doc);
    let back = BuildingModel::new(&imported.doc);
    assert_eq!(back.rooms().len(), model.rooms().len());
}

/// What another program might write: metres, the older schema, a wall whose
/// type is shared, a solid on its side, and openings drawn as faces.
const FOREIGN: &str = "ISO-10303-21;
HEADER;FILE_SCHEMA(('IFC2X3'));ENDSEC;
DATA;
#1=IFCPROJECT('a',$,'P',$,$,'Long name',$,(#9),#2);
#2=IFCUNITASSIGNMENT((#3));
#3=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);
#4=IFCCARTESIANPOINT((2000.,3000.,10.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('b',$,'Level 1',$,$,#6,$,$,.ELEMENT.,10.);
#9=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#5,$);
/* The wall is drawn from the side and pushed through its thickness. */
#20=IFCCARTESIANPOINT((0.,0.,0.));
#21=IFCDIRECTION((0.,-1.,0.));
#22=IFCDIRECTION((1.,0.,0.));
#23=IFCAXIS2PLACEMENT3D(#20,#21,#22);
#24=IFCCARTESIANPOINT((0.,0.));
#25=IFCCARTESIANPOINT((5.,0.));
#26=IFCCARTESIANPOINT((5.,2.5));
#27=IFCCARTESIANPOINT((0.,2.5));
#28=IFCPOLYLINE((#24,#25,#26,#27,#24));
#29=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#28);
#30=IFCDIRECTION((0.,0.,1.));
#31=IFCEXTRUDEDAREASOLID(#29,#23,#30,0.3);
#32=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#31));
#33=IFCPRODUCTDEFINITIONSHAPE($,$,(#32));
#34=IFCLOCALPLACEMENT(#6,$);
#35=IFCWALLSTANDARDCASE('c',$,'Basic Wall:Brick:1234',$,$,#34,#33,'1234');
#36=IFCRELCONTAINEDINSPATIALSTRUCTURE('d',$,$,$,(#35,#50,#51),#7);
/* Two columns from one shape, one of them turned. */
#40=IFCISHAPEPROFILEDEF(.AREA.,$,$,0.2,0.3,0.01,0.02,$);
#41=IFCEXTRUDEDAREASOLID(#40,$,#30,3.);
#42=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#41));
#43=IFCAXIS2PLACEMENT3D(#20,$,$);
#44=IFCREPRESENTATIONMAP(#43,#42);
#45=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#20,1.,$);
#46=IFCMAPPEDITEM(#44,#45);
#47=IFCSHAPEREPRESENTATION(#9,'Body','MappedRepresentation',(#46));
#48=IFCPRODUCTDEFINITIONSHAPE($,$,(#47));
#49=IFCAXIS2PLACEMENT3D(#52,#30,#53);
#50=IFCCOLUMN('e',$,'C',$,'UC',#54,#48,$);
#51=IFCCOLUMN('f',$,'C',$,'UC',#34,#48,$);
#52=IFCCARTESIANPOINT((3.,4.,0.));
#53=IFCDIRECTION((0.,1.,0.));
#54=IFCLOCALPLACEMENT(#6,#49);
ENDSEC;
END-ISO-10303-21;";

#[test]
fn files_from_other_programs_open() {
    let Imported { doc, notes } = read_ifc(FOREIGN).unwrap();
    assert_eq!(doc.project().name, "Long name");
    let model = BuildingModel::new(&doc);
    let level = doc.levels()[0];
    assert_eq!(doc.elevation(level), Ok(10_000.0));
    let wall = model.walls().values().next().unwrap();
    let g = &wall.geometry;
    assert!(near(g.length(), 5000.0) && near(g.height(), 2500.0));
    assert!(near(wall.volume(), 5000.0 * 2500.0 * 300.0));
    assert_eq!(
        doc.name(doc.type_of(*model.walls().keys().next().unwrap()).unwrap()),
        Ok("Brick")
    );
    let columns = doc.types_in(Category::Columns);
    assert_eq!(columns.len(), 1);
    let placed = doc.instances_of(columns[0]);
    let shape = &model.components()[&placed[0]];
    assert_eq!(shape.extent(), (10_000.0, 13_000.0));
    assert_eq!(shape.prisms[0].outline.len(), 12);
    // It was two kilometres away.
    assert!(shape.position.x.abs() < 5000.0, "{:?}", shape.position);
    assert_eq!(notes, ["moved near the origin from a long way off"]);
    // Where it was is still known.
    let there = doc.survey().of(shape.position);
    assert!(there.x.hypot(there.y) > 1e6, "{there:?}");
}

#[test]
fn where_a_project_is_goes_out_and_comes_back() {
    let mut doc = house();
    let point = SurveyPoint {
        at: at(1000.0, 2000.0),
        east: 531_234_567.0,
        north: 180_456_789.0,
        height: 12_345.0,
        grid: "EPSG:27700".into(),
    };
    doc.transact("Survey", |t| {
        let energy = t.energy();
        t.set_energy(EnergySettings {
            latitude: -33.5,
            longitude: -70.508_75,
            north: 30.0,
            ..energy
        })?;
        t.set_survey_point(Some(point))
    })
    .unwrap();
    fits_the_schema(&doc);
    let (text, back) = there_and_back(&doc);
    assert!(text.contains("IFCDIRECTION((0.5,0.866025))"));
    assert!(text.contains("(-33,-30,0,0),(-70,-30,-31,-500000)"));
    let (was, now) = (doc.survey(), back.doc.survey());
    assert_eq!(now.point.grid, "EPSG:27700");
    assert!((now.turn - 30.0).abs() < 1e-4, "{now:?}");
    assert!((now.height(0.0) - 12_345.0).abs() < 1e-3);
    for p in [at(0.0, 0.0), at(9000.0, -4000.0)] {
        let (a, b) = (was.of(p), now.of(p));
        assert!((a.x - b.x).hypot(a.y - b.y) < 0.1, "{a:?} {b:?}");
    }
    let place = back.doc.energy();
    assert!((place.latitude + 33.5).abs() < 1e-9 && (place.longitude + 70.508_75).abs() < 1e-9);
    // One that has not been told says nothing.
    let (text, back) = there_and_back(&house());
    assert!(!text.contains("IFCMAPCONVERSION") && back.doc.project().energy.is_none());
}

#[test]
fn files_that_are_not_ifc_are_refused() {
    assert!(read_ifc("").is_err());
    assert!(read_ifc("PK\u{3}\u{4}").is_err());
    assert!(read_ifc("ISO-10303-21;DATA;#1=IFCWALL();ENDSEC;").is_err());
    let (text, _) = there_and_back(&house());
    // Cut off part of the way through, or with bits missing, it must not panic.
    for end in (0..text.len()).step_by(text.len() / 20) {
        let _ = read_ifc(&text[..end]);
    }
    let lines: Vec<_> = text.lines().collect();
    for gap in 0..20 {
        let kept = lines.iter().enumerate().filter(|(i, _)| i % 20 != gap);
        let kept: Vec<_> = kept.map(|(_, l)| *l).collect();
        let _ = read_ifc(&kept.join("\n"));
    }
}

#[test]
fn an_empty_model_can_be_written() {
    let doc = Document::new();
    let (text, imported) = there_and_back(&doc);
    assert!(text.contains("IFCPROJECT"));
    assert_eq!(imported.doc.levels().len(), 1);
}

#[test]
fn slanted_walls_go_out_as_they_lean() {
    let mut doc = Document::new();
    doc.transact("Wall", |t| {
        let level = t.create_level(None, 0.0)?;
        let kind = t.default_wall_type();
        let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(5000.0, 0.0));
        let wall = WallPlacement::new(kind, level, line, WallExtent::Up(3000.0));
        let wall = t.create_wall(&wall)?;
        starter::load_families(t, Category::Doors)?;
        t.place_opening(&OpeningPlacement {
            type_id: t.types_in(Category::Doors)[0],
            host: wall,
            level,
            along: 2000.0,
            sill: 0.0,
            opens_out: true,
            hinge_far: false,
        })?;
        t.set_parameter(wall, BuiltIn::Slant, Value::Angle(0.1_f64.atan()))
    })
    .unwrap();
    let text = write_ifc(&doc, &BuildingModel::new(&doc), "Lean", "now");
    assert!(text.contains("IFCWALL(") && text.contains("IFCDOOR("));
    // The reader has no slanted walls, so it keeps the block that holds it.
    let back = read_ifc(&text).unwrap();
    let model = BuildingModel::new(&back.doc);
    let heights = model.walls().values().map(|w| w.highest());
    let parts = model.components().values().map(|c| c.extent().1);
    let top = heights.chain(parts).fold(f64::MIN, f64::max);
    assert!((top - 3000.0).abs() < 1.0, "{top}");
}

#[test]
fn crossing_walls_come_back_whole() {
    let mut doc = Document::new();
    doc.transact("Walls", |t| {
        let level = t.create_level(None, 0.0)?;
        let kind = t.default_wall_type();
        for line in [
            line(0.0, 0.0, 6000.0, 0.0),
            line(2000.0, -3000.0, 2500.0, 2000.0),
        ] {
            let wall = WallPlacement::new(kind, level, line, WallExtent::Up(3000.0));
            t.create_wall(&wall)?;
        }
        Ok(())
    })
    .unwrap();
    let volumes = |doc: &Document| -> Vec<f64> {
        let model = BuildingModel::new(doc);
        assert_eq!(model.walls().values().filter(|w| w.is_crossed()).count(), 1);
        let mut volumes: Vec<_> = model.walls().values().map(|w| w.volume()).collect();
        volumes.sort_by(f64::total_cmp);
        volumes
    };
    let (_, back) = there_and_back(&doc);
    let (before, after) = (volumes(&doc), volumes(&back.doc));
    assert_eq!(after.len(), 2);
    for (a, b) in before.iter().zip(after) {
        assert!((a / b - 1.0).abs() < 1e-3, "{a} came back as {b}");
    }
}

#[test]
fn solid_text_goes_out_as_it_is_built() {
    let mut doc = Document::new();
    let kind = doc.types_in(Category::ModelText)[0];
    doc.transact("Sign", |t| {
        t.create_level(None, 0.0)?;
        let wall = WorkPlane::Upright(line(0.0, 0.0, 5000.0, 0.0));
        let sign = ModelText::new(wall, at(2500.0, 2000.0), "EXIT");
        t.create_model_text(kind, sign)
    })
    .unwrap();
    let (text, back) = there_and_back(&doc);
    assert!(text.contains("IFCBUILDINGELEMENTPROXY"));
    let model = BuildingModel::new(&back.doc);
    let extents = model.components().values().map(ComponentShape::extent);
    let (low, high) = extents.fold((f64::MAX, f64::MIN), |(a, b), (c, d)| (a.min(c), b.max(d)));
    assert!(
        near(low, 2000.0) && near(high, 2150.0),
        "{low} {high} {:?}",
        back.notes
    );
}

#[test]
fn how_things_stand_goes_there_and_back() {
    let mut doc = house();
    let [existing, new] = doc.phases()[..] else {
        panic!()
    };
    let model = BuildingModel::new(&doc);
    let walls: Vec<_> = model.walls().keys().copied().collect();
    let [stays, goes] = walls[..2] else { panic!() };
    doc.transact("Phases", |t| {
        t.set_phases(stays, existing, None)?;
        t.set_phases(goes, existing, Some(new))
    })
    .unwrap();
    let written = |phase, demolition| {
        let moment = Moment {
            phase,
            demolition,
            options: Default::default(),
        };
        write_ifc(&doc, &BuildingModel::at(&doc, Some(moment)), "House", WHEN)
    };
    let standing = |text: &str| {
        let back = read_ifc(text).unwrap().doc;
        let [first, last] = back.phases()[..] else {
            panic!()
        };
        let moment = Moment {
            phase: last,
            demolition: true,
            options: Default::default(),
        };
        let all = BuildingModel::at(&back, Some(moment));
        let mut counts = [0; 3];
        for id in all.walls().keys().copied() {
            let of = |p| match back.parameter(id, p).unwrap().value {
                Some(Value::Element(phase)) => phase,
                _ => None,
            };
            let life = (of(BuiltIn::PhaseCreated), of(BuiltIn::PhaseDemolished));
            let which = [
                (Some(last), None),
                (Some(first), None),
                (Some(first), Some(last)),
            ];
            counts[which.iter().position(|w| *w == life).unwrap()] += 1;
        }
        counts
    };
    let all = written(new, true);
    assert!(all.contains("'Pset_WallCommon'") && all.contains("'DEMOLISH'"));
    assert!(all.contains("'Pset_DoorCommon'"));
    let n = walls.len();
    assert_eq!(standing(&all), [n - 2, 1, 1]);
    assert_eq!(standing(&written(new, false)), [n - 2, 1, 0]);
    // They were all new once.
    assert_eq!(standing(&written(existing, false)), [2, 0, 0]);
}

#[test]
fn every_design_of_door_and_window_comes_back() {
    let mut doc = starter::empty().unwrap();
    let placed = doc.transact("All", |t| {
        let level = t.levels()[0];
        let kind = t.default_wall_type();
        let line = line(0.0, 0.0, 60_000.0, 0.0);
        let host = t.create_wall(&WallPlacement::new(
            kind,
            level,
            line,
            WallExtent::Up(3000.0),
        ))?;
        let mut placed = BTreeMap::new();
        for (i, design) in Design::ALL.into_iter().enumerate() {
            let family = t.load_design(&format!("{} again", design.name()), design)?;
            let type_id = t.create_type(family, "Usual")?;
            let mark = Value::Text(design.name().into());
            let id = t.place_opening(&OpeningPlacement {
                type_id,
                host,
                level,
                along: 2000.0 + 3500.0 * i as f64,
                sill: 0.0,
                opens_out: false,
                hinge_far: false,
            })?;
            t.set_parameter(id, BuiltIn::Mark, mark)?;
            placed.insert(design.name(), design);
        }
        Ok(placed)
    });
    let placed = placed.unwrap();
    let back = there_and_back(&doc).1.doc;
    let model = BuildingModel::new(&back);
    let mut count = 0;
    for o in model.walls().values().flat_map(|w| w.openings()) {
        let Some(Value::Text(mark)) = back.parameter(o.id, BuiltIn::Mark).unwrap().value else {
            panic!()
        };
        assert_eq!(o.design, Some(placed[mark.as_str()]), "{mark}");
        count += 1;
    }
    assert_eq!(count, Design::ALL.len());
}

/// The wall of `FOREIGN` with an opening from one place to another along it and up it, in metres.
fn wall_cut(along: [f64; 2], up: [f64; 2], door: bool) -> Imported {
    wall_cuts(&[(along, up, door)])
}

/// The same with several openings, and whether there is a door in each.
fn wall_cuts(cuts: &[([f64; 2], [f64; 2], bool)]) -> Imported {
    let mut more = String::new();
    for (i, ([from, to], [low, high], door)) in cuts.iter().enumerate() {
        let n = 6 + i;
        more += &format!(
            "#{n}0=IFCCARTESIANPOINT(({from:?},{low:?}));
#{n}1=IFCCARTESIANPOINT(({to:?},{low:?}));
#{n}2=IFCCARTESIANPOINT(({to:?},{high:?}));
#{n}3=IFCCARTESIANPOINT(({from:?},{high:?}));
#{n}4=IFCPOLYLINE((#{n}0,#{n}1,#{n}2,#{n}3,#{n}0));
#{n}5=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{n}4);
#{n}6=IFCEXTRUDEDAREASOLID(#{n}5,#23,#30,0.3);
#{n}7=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#{n}6));
#{n}8=IFCPRODUCTDEFINITIONSHAPE($,$,(#{n}7));
#{n}9=IFCOPENINGELEMENT('g{i}',$,'O',$,$,#34,#{n}8,$);
#{n}00=IFCRELVOIDSELEMENT('h{i}',$,$,$,#35,#{n}9);
"
        );
        if *door {
            more += &format!(
                "#{n}01=IFCDOOR('i{i}',$,'D',$,$,#34,#{n}8,'D1',2.1,1.);
#{n}02=IFCRELFILLSELEMENT('j{i}',$,$,$,#{n}9,#{n}01);
"
            );
        }
    }
    let end = FOREIGN.rfind("ENDSEC;").unwrap();
    read_ifc(&format!("{}{more}{}", &FOREIGN[..end], &FOREIGN[end..])).unwrap()
}

/// How much of that wall is left, in cubic metres, out of 3.75.
fn left_of_wall(imported: &Imported) -> f64 {
    let model = BuildingModel::new(&imported.doc);
    model.walls().values().map(|w| w.volume()).sum::<f64>() / 1e9
}

#[test]
fn openings_past_the_end_of_a_wall_are_cut_to_it() {
    for (along, up, left) in [
        ([1.0, 2.0], [0.0, 2.0], 3.15),
        ([4.0, 6.0], [0.0, 2.0], 3.15),
        ([-1.0, 1.0], [0.0, 2.0], 3.15),
        // Further by less than sizes are rounded to.
        ([0.0, 5.000_006], [1.0, 1.5], 3.0),
        // There is none of the wall there to cut.
        ([6.0, 7.0], [0.0, 2.0], 3.75),
        ([-0.1, 0.0], [0.0, 2.5], 3.75),
        ([1.0, 2.0], [3.0, 4.0], 3.75),
    ] {
        let imported = wall_cut(along, up, false);
        let volume = left_of_wall(&imported);
        assert!((volume - left).abs() < 1e-3, "{along:?} {up:?}: {volume}");
        assert_eq!(imported.notes.len(), 1, "{:?}", imported.notes);
    }
}

#[test]
fn an_opening_as_large_as_its_wall_is_left_uncut() {
    let imported = wall_cut([-10.0, 5.2], [-1.2, 2.7], false);
    assert!((left_of_wall(&imported) - 3.75).abs() < 1e-3);
    let note = "1 opening not cut, as nothing would be left of the wall";
    assert!(
        imported.notes.iter().any(|n| n == note),
        "{:?}",
        imported.notes
    );
}

#[test]
fn openings_that_take_a_whole_wall_between_them_leave_some_of_it() {
    let note = "1 opening not cut, as nothing would be left of the wall";
    let all = [0.0, 2.5];
    for (cuts, left) in [
        // Overlapping, side by side, and one above the other.
        ([([0.0, 3.0], all, false), ([2.0, 6.0], all, false)], 1.5),
        ([([0.0, 3.0], all, false), ([3.0, 5.0], all, false)], 1.5),
        (
            [
                ([0.0, 5.0], [0.0, 1.0], false),
                ([0.0, 5.0], [1.0, 2.5], false),
            ],
            2.25,
        ),
        // The door stays, though it comes last.
        ([([0.0, 3.0], all, false), ([2.0, 5.0], all, true)], 1.5),
    ] {
        let imported = wall_cuts(&cuts);
        let volume = left_of_wall(&imported);
        assert!((volume - left).abs() < 1e-3, "{cuts:?}: {volume}");
        assert!(
            imported.notes.iter().any(|n| n == note),
            "{:?}",
            imported.notes
        );
    }
    // As large together, but some of the wall is left.
    let imported = wall_cuts(&[([0.0, 3.0], all, false), ([1.0, 4.0], all, false)]);
    assert!((left_of_wall(&imported) - 0.75).abs() < 1e-3);
    assert_eq!(imported.notes.len(), 1, "{:?}", imported.notes);
}

#[test]
fn a_wall_does_not_follow_a_roof_that_is_under_one_of_its_windows() {
    // The window is over the low end of the roof, or in the wall under its high end.
    for (along, follows) in [(700.0, false), (4300.0, true)] {
        let mut doc = Document::new();
        doc.transact("Shed", |t| {
            let level = t.create_level(None, 0.0)?;
            let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(5000.0, 0.0));
            let kind = t.default_wall_type();
            let wall = WallPlacement::new(kind, level, line, WallExtent::Up(5000.0));
            let wall = t.create_wall(&wall)?;
            // It goes up from 2 m at one end of the wall to 4.5 m at the other.
            let slopes = Boundary {
                profile: None,
                loops: vec![rectangle(0.0, -1000.0, 5000.0, 2000.0)],
                slopes: vec![vec![None, None, None, Some(0.5)]],
                bulges: vec![],
            };
            let kind = t.types_in(Category::Roofs)[0];
            let roof = t.create_slab(kind, level, 2000.0, slopes)?;
            t.attach_top(wall, Some(roof))?;
            t.create_wall_opening(wall, level, along, 3200.0, [600.0, 600.0])?;
            Ok(())
        })
        .unwrap();
        let back = there_and_back(&doc).1.doc;
        let model = BuildingModel::new(&back);
        let (id, wall) = model.walls().iter().next().unwrap();
        assert_eq!(back.attached_to(*id).unwrap().is_some(), follows, "{along}");
        assert_eq!(wall.openings().len(), 1);
    }
}

/// A shape made of faces, each with an outline and then its holes, as the lines
/// of a file from `n` on, and as the last of them.
fn faces(n: usize, points: &[[f64; 3]], faces: &[&[&[usize]]]) -> String {
    let points = points
        .iter()
        .map(|[x, y, z]| format!("({x:?},{y:?},{z:?})"));
    let points = points.collect::<Vec<_>>().join(",");
    let mut out = format!("#{n}=IFCCARTESIANPOINTLIST3D(({points}));\n");
    let one = |l: &&[usize]| {
        let corners = l.iter().map(|i| i.to_string());
        format!("({})", corners.collect::<Vec<_>>().join(","))
    };
    let mut all = vec![];
    for (i, face) in faces.iter().enumerate() {
        let at = n + 1 + i;
        let holes: Vec<_> = face[1..].iter().map(one).collect();
        out += &match holes.is_empty() {
            true => format!("#{at}=IFCINDEXEDPOLYGONALFACE({});\n", one(&face[0])),
            false => format!(
                "#{at}=IFCINDEXEDPOLYGONALFACEWITHVOIDS({},({}));\n",
                one(&face[0]),
                holes.join(",")
            ),
        };
        all.push(format!("#{at}"));
    }
    let (at, all) = (n + 50, all.join(","));
    out += &format!(
        "#{at}=IFCPOLYGONALFACESET(#{n},.T.,({all}),$);
#{}=IFCSHAPEREPRESENTATION(#9,'Body','Tessellation',(#{at}));
#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n",
        at + 1,
        at + 2,
        at + 1
    );
    out
}

/// A box with something cut through it, in the order that `BOX` has them.
fn box_with(
    all: [[f64; 3]; 2],
    hole: [[f64; 3]; 2],
    at: impl Fn([f64; 3]) -> [f64; 3],
) -> Vec<[f64; 3]> {
    let corners = [all, hole]
        .into_iter()
        .flat_map(|b| (0..8).map(move |i| [b[i & 1][0], b[i >> 1 & 1][1], b[i >> 2 & 1][2]]));
    corners.map(at).collect()
}

/// What Revit writes as IFC4 for a wall on the ground with a window, one over it with a gable, a
/// pitched roof with a small hole in one side, and the same grid twice.
fn from_revit() -> String {
    // Through from front to back.
    let wall = box_with(
        [[0.0, -100.0, 0.0], [6000.0, 100.0, 3000.0]],
        [[2000.0, -100.0, 1000.0], [3000.0, 100.0, 2000.0]],
        |p| p,
    );
    let through: &[&[&[usize]]] = &[
        &[&[1, 2, 6, 5], &[9, 13, 14, 10]],
        &[&[4, 3, 7, 8], &[12, 16, 15, 11]],
        &[&[1, 3, 4, 2]],
        &[&[5, 6, 8, 7]],
        &[&[1, 5, 7, 3]],
        &[&[2, 4, 8, 6]],
        &[&[9, 10, 12, 11]],
        &[&[13, 15, 16, 14]],
        &[&[9, 11, 15, 13]],
        &[&[10, 14, 16, 12]],
    ];
    let solid: &[&[&[usize]]] = &[
        &[&[1, 2, 6, 5]],
        &[&[4, 3, 7, 8]],
        &[&[1, 3, 4, 2]],
        &[&[5, 6, 8, 7]],
        &[&[1, 5, 7, 3]],
        &[&[2, 4, 8, 6]],
    ];
    let gable = [
        [0.0, 0.0],
        [6000.0, 0.0],
        [6000.0, 3000.0],
        [3000.0, 3600.0],
        [0.0, 3000.0],
    ];
    let gable: Vec<_> = [-100.0, 100.0]
        .into_iter()
        .flat_map(|y| gable.map(|[x, z]| [x, y, z + 3000.0]))
        .collect();
    let pointed: &[&[&[usize]]] = &[
        &[&[1, 2, 3, 4, 5]],
        &[&[10, 9, 8, 7, 6]],
        &[&[1, 6, 7, 2]],
        &[&[2, 7, 8, 3]],
        &[&[3, 8, 9, 4]],
        &[&[4, 9, 10, 5]],
        &[&[5, 10, 6, 1]],
    ];
    // Its ridge is over the middle of the gable, and the hole is halfway up the east side.
    let pitch = |x: f64| 6600.0 - (x - 3000.0).abs() * 0.2;
    let mut roof = vec![];
    for up in [0.0, 100.0] {
        for x in [-1000.0, 3000.0, 7000.0] {
            roof.extend([-3000.0, 3000.0].map(|y| [x, y, pitch(x) + up]));
        }
        for x in [4500.0, 5000.0] {
            roof.extend([1000.0, 1500.0].map(|y| [x, y, pitch(x) + up]));
        }
    }
    // A roof light on the west side is cut square to the slope.
    for (along, down) in [(100.0 / 5.2, 100.0 / 1.04), (0.0, 0.0)] {
        for x in [1000.0, 1500.0] {
            roof.extend([1000.0, 1500.0].map(|y| [x + along, y, pitch(x) + 100.0 - down]));
        }
    }
    let pitched: &[&[&[usize]]] = &[
        &[&[1, 2, 4, 3], &[21, 23, 24, 22]],
        &[&[21, 22, 26, 25]],
        &[&[23, 27, 28, 24]],
        &[&[21, 25, 27, 23]],
        &[&[22, 24, 28, 26]],
        &[&[3, 4, 6, 5], &[7, 9, 10, 8]],
        &[&[11, 13, 14, 12], &[25, 26, 28, 27]],
        &[&[13, 15, 16, 14], &[17, 18, 20, 19]],
        &[&[1, 11, 12, 2]],
        &[&[5, 6, 16, 15]],
        &[&[1, 3, 13, 11]],
        &[&[3, 5, 15, 13]],
        &[&[2, 12, 14, 4]],
        &[&[4, 14, 16, 6]],
        &[&[7, 8, 18, 17]],
        &[&[9, 19, 20, 10]],
        &[&[7, 17, 19, 9]],
        &[&[8, 10, 20, 18]],
    ];
    let grid = |n: usize| {
        format!(
            "#{n}=IFCGRIDAXIS('A',#82,.T.);
#{}=IFCGRIDAXIS('1',#83,.T.);
#{}=IFCGRID('g{n}',$,'Grid',$,$,#6,$,(#{n}),(#{}),$);\n",
            n + 1,
            n + 2,
            n + 1
        )
    };
    format!(
        "ISO-10303-21;
HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;
DATA;
#1=IFCPROJECT('a',$,'P',$,$,$,$,(#9),#2);
#2=IFCUNITASSIGNMENT((#3));
#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('b',$,'Ground',$,$,#6,$,$,.ELEMENT.,0.);
#8=IFCBUILDINGSTOREY('c',$,'First',$,$,#6,$,$,.ELEMENT.,3000.);
#9=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#5,$);
#80=IFCCARTESIANPOINT((0.,9000.));
#81=IFCCARTESIANPOINT((9000.,0.));
#79=IFCCARTESIANPOINT((0.,0.));
#82=IFCPOLYLINE((#79,#80));
#83=IFCPOLYLINE((#79,#81));
{}{}{}{}{}{}#401=IFCWALL('d',$,'Wall:Low',$,$,#6,#152,$,$);
#402=IFCWALL('e',$,'Wall:Gable',$,$,#6,#252,$,$);
#403=IFCROOF('f',$,'Roof:Pitched',$,$,#6,#352,$,$);
#404=IFCRELCONTAINEDINSPATIALSTRUCTURE('h',$,$,$,(#401),#7);
#405=IFCRELCONTAINEDINSPATIALSTRUCTURE('i',$,$,$,(#402,#403),#8);
#406=IFCOPENINGELEMENT('j',$,'Window',$,$,#6,#472,$,$);
#407=IFCRELVOIDSELEMENT('k',$,$,$,#401,#406);
ENDSEC;
END-ISO-10303-21;",
        grid(84),
        grid(87),
        faces(100, &wall, through),
        faces(200, &gable, pointed),
        faces(300, &roof, pitched),
        faces(420, &wall[8..], solid),
    )
}

#[test]
fn what_revit_writes_comes_back_the_same_size() {
    let first = read_ifc(&from_revit()).unwrap();
    assert_eq!(first.notes, Vec::<String>::new());
    let again = there_and_back(&first.doc).1;
    for doc in [first.doc, again.doc] {
        let model = BuildingModel::new(&doc);
        let mut tops = vec![];
        for (id, wall) in model.walls() {
            let g = &wall.geometry;
            let follows = doc.attached_to(*id).unwrap().is_some();
            tops.push((g.base_elevation.round(), follows, wall.volume() / 1e9));
        }
        // The one on the ground is as high as it was, and only the gable goes up to the roof.
        assert_eq!(tops.len(), 2);
        let [low, gable] = [tops[0], tops[1]];
        assert_eq!((low.0, low.1, gable.0, gable.1), (0.0, false, 3000.0, true));
        assert!((low.2 - 3.4).abs() < 0.01, "{low:?}");
        assert!((gable.2 - 3.96).abs() < 0.01, "{gable:?}");
        let roof = model.slabs().values().next().unwrap();
        // It is there right up to its hole on every side, and not in it.
        let there = |x: f64, y: f64| roof.underside(at(x, y));
        assert_eq!(there(4750.0, 1250.0), None);
        assert_eq!(there(1250.0, 1250.0), None);
        for (x, y) in [
            (4400.0, 1250.0),
            (5100.0, 1250.0),
            (4750.0, 900.0),
            (4750.0, 1600.0),
        ] {
            let z = there(x, y).expect("roof");
            assert!(
                (z - (6600.0 - (x - 3000.0) * 0.2)).abs() < 1.0,
                "{x} {y}: {z}"
            );
        }
        assert_eq!(doc.grids().len(), 2);
    }
}

#[test]
fn a_hole_that_is_only_in_the_faces_of_a_wall_is_not_lost_quietly() {
    let text = from_revit();
    let without = text.lines().filter(|l| !l.contains("IFCRELVOIDSELEMENT"));
    let notes = read_ifc(&without.collect::<Vec<_>>().join("\n"))
        .unwrap()
        .notes;
    assert_eq!(
        notes,
        ["only shapes, as no wall here has that shape: 1 wall"]
    );
}

#[test]
fn assemblies_go_out_as_their_members() {
    let doc = wider();
    let (text, imported) = there_and_back(&doc);
    let lines: Vec<_> = text.lines().filter_map(entity).collect();
    let model = BuildingModel::new(&doc);
    let mut wholes = 0;
    for (id, kind, values) in &lines {
        if *kind != "IFCELEMENTASSEMBLY" {
            continue;
        }
        wholes += 1;
        assert_eq!(values[6], "$");
        let whole = format!("#{id}");
        let parts = lines
            .iter()
            .find(|l| l.1 == "IFCRELAGGREGATES" && l.2[4] == whole)
            .expect("parts");
        assert!(parts.2[5].split(',').count() > 5, "{parts:?}");
    }
    assert_eq!(wholes, 3);
    for (id, shape) in model.components() {
        if matches!(shape.category, Category::Trusses | Category::BeamSystems) {
            let members: usize = doc.members_of(*id).iter().map(|m| m.0).sum();
            assert_eq!(members, shape.real_parts().count());
        }
    }
    // Each is still one thing here.
    let back = BuildingModel::new(&imported.doc);
    assert_eq!(back.components().len(), model.components().len());
}

#[test]
fn a_door_that_does_not_fit_its_wall_is_a_block() {
    let imported = wall_cut([4.5, 5.5], [0.0, 2.1], true);
    assert!(imported.doc.types_in(Category::Doors).iter().all(|t| {
        let placed = imported.doc.instances_of(*t);
        placed.is_empty()
    }));
    let note = "only shapes, as it does not fit in a wall: 1 door";
    assert!(
        imported.notes.iter().any(|n| n == note),
        "{:?}",
        imported.notes
    );
    // One that fits is still a door.
    let imported = wall_cut([1.0, 2.0], [0.0, 2.1], true);
    let kinds = imported.doc.types_in(Category::Doors);
    let doors = kinds.iter().map(|t| imported.doc.instances_of(*t).len());
    assert_eq!(doors.sum::<usize>(), 1);
    assert_eq!(imported.notes.len(), 1, "{:?}", imported.notes);
}

/// One of nearly everything that the starter house has none of, set apart from each other.
fn wider() -> Document {
    let mut doc = starter::empty().unwrap();
    doc.transact("Wider", |t| {
        structure(t)?;
        services(t)?;
        ways_up(t)?;
        site(t)
    })
    .unwrap();
    doc
}

fn structure(t: &mut Transaction<'_>) -> Result<()> {
    let (ground, first) = (t.levels()[0], t.levels()[1]);
    let up = TopConstraint::Level {
        level: first,
        offset: 0.0,
    };
    let connections = t.types_in(Category::Connections);
    let bars = t.types_in(Category::Rebar);
    // Every section there is, upright, level and sloping.
    for (i, kind) in t
        .types_in(Category::StructuralColumns)
        .into_iter()
        .enumerate()
    {
        let post = t.create_post(kind, ground, up, at(2000.0 * i as f64, 0.0), 0.3)?;
        let concrete = matches!(
            t.structural_type(kind),
            Some(StructuralType::Member {
                stuff: Stuff::Concrete,
                ..
            })
        );
        if concrete {
            t.create_rebar(bars[i % bars.len()], post, 200.0, 40.0)?;
        }
    }
    for (i, kind) in t
        .types_in(Category::StructuralFraming)
        .into_iter()
        .enumerate()
    {
        let y = 3000.0 + 1000.0 * i as f64;
        t.create_beam(kind, first, line(0.0, y, 5000.0, y), [0.0; 2])?;
        t.create_beam(kind, first, line(6000.0, y, 9000.0, y), [0.0, 1500.0])?;
    }
    // A bay of steel with joists in it, joined to its columns.
    let steel = |kinds: Vec<ElementId>, t: &Transaction<'_>| {
        kinds.into_iter().find(|k| {
            matches!(
                t.structural_type(*k),
                Some(StructuralType::Member {
                    profile: Profile::I { .. },
                    ..
                })
            )
        })
    };
    let column = steel(t.types_in(Category::StructuralColumns), t).unwrap();
    let beam = steel(t.types_in(Category::StructuralFraming), t).unwrap();
    let bay = rectangle(20_000.0, 0.0, 26_000.0, 5000.0);
    let (plates, others): (Vec<_>, Vec<_>) = connections.into_iter().partition(|k| {
        matches!(
            t.structural_type(*k),
            Some(StructuralType::Connection {
                kind: ConnectionKind::BasePlate,
                ..
            })
        )
    });
    for corner in &bay {
        let post = t.create_post(column, ground, up, *corner, 0.0)?;
        t.create_connection(plates[0], post, 0)?;
    }
    for i in 0..4 {
        let side = Line2::new(bay[i], bay[(i + 1) % 4]);
        let beam = t.create_beam(beam, first, side, [0.0; 2])?;
        for end in 0..2 {
            t.create_connection(others[(2 * i + end) % others.len()], beam, end)?;
        }
    }
    let joist = t.types_in(Category::BeamSystems)[0];
    t.create_beam_system(joist, first, at(23_000.0, 2500.0), 0.0, 400.0)?;
    for (i, kind) in t.types_in(Category::Trusses).into_iter().enumerate() {
        let y = 8000.0 + 1500.0 * i as f64;
        t.create_truss(kind, first, line(20_000.0, y, 30_000.0, y))?;
    }
    let wall = line(20_000.0, -4000.0, 26_000.0, -4000.0);
    let wall = WallPlacement::new(t.default_wall_type(), ground, wall, WallExtent::Up(2500.0));
    let wall = t.create_wall(&wall)?;
    for (i, kind) in t.types_in(Category::Foundations).into_iter().enumerate() {
        let footing = match t.structural_type(kind) {
            Some(StructuralType::Strip { .. }) => t.create_strip(kind, wall)?,
            _ => t.create_pad(kind, ground, at(30_000.0 + 3000.0 * i as f64, 0.0))?,
        };
        t.create_rebar(bars[0], footing, 200.0, 50.0)?;
    }
    let sweep = t.types_in(Category::WallSweeps)[0];
    t.create_wall_trim(sweep, wall, true, 900.0)?;
    Ok(())
}

fn services(t: &mut Transaction<'_>) -> Result<()> {
    let ground = t.levels()[0];
    let mut y = 40_000.0;
    let kinds = [
        (Category::Ducts, [400.0, 250.0]),
        (Category::Pipes, [54.0; 2]),
        (Category::CableTrays, [300.0, 50.0]),
        (Category::Conduits, [25.0; 2]),
    ];
    for (category, size) in kinds {
        for kind in t.types_in(category) {
            let system = t.systems_for(t.run_kind(kind).unwrap())[0];
            // Along, round a corner and up, so that there are fittings too.
            let way = [
                (at(0.0, y), 2500.0),
                (at(4000.0, y), 2500.0),
                (at(4000.0, y + 2000.0), 2500.0),
                (at(4000.0, y + 2000.0), 500.0),
            ];
            for ends in way.windows(2) {
                t.create_run(kind, ground, system, [ends[0], ends[1]], size)?;
            }
            y += 4000.0;
        }
    }
    // Everything that comes with the program.
    for (i, entry) in starter::LIBRARY.iter().enumerate() {
        let family = t.load_family_file(entry.file)?;
        let category = t.category(family)?;
        let kind = t.types_of(family)[0];
        if category.is_hosted() || category.is_for_drawings() {
            continue;
        }
        let place = at(
            10_000.0 + 3000.0 * (i % 10) as f64,
            40_000.0 + 3000.0 * (i / 10) as f64,
        );
        // Some, such as title blocks, do not stand anywhere.
        let _ = t.place_component(kind, ground, 0.0, place);
    }
    Ok(())
}

fn ways_up(t: &mut Transaction<'_>) -> Result<()> {
    let (ground, first) = (t.levels()[0], t.levels()[1]);
    let up = TopConstraint::Level {
        level: first,
        offset: 0.0,
    };
    let mut y = -20_000.0;
    for kind in t.types_in(Category::Stairs) {
        let straight = vec![line(0.0, y, 4500.0, y)];
        t.create_stair(kind, ground, up, 1000.0, straight)?;
        let turning = vec![
            line(8000.0, y, 10_250.0, y),
            line(11_000.0, y + 750.0, 11_000.0, y + 3000.0),
        ];
        t.create_stair(kind, ground, up, 1000.0, turning)?;
        let round = [at(15_000.0, y), at(16_000.0, y)];
        t.create_spiral_stair(kind, ground, up, 1000.0, round, true)?;
        y -= 5000.0;
    }
    for kind in t.types_in(Category::Ramps) {
        let low = TopConstraint::Unconnected { height: 500.0 };
        t.create_stair(kind, ground, low, 1200.0, vec![line(0.0, y, 6000.0, y)])?;
        y -= 3000.0;
    }
    let path = vec![at(20_000.0, y), at(23_000.0, y), at(23_000.0, y + 2000.0)];
    t.create_railing(ground, path)?;
    Ok(())
}

fn site(t: &mut Transaction<'_>) -> Result<()> {
    let ground = t.levels()[0];
    let land = rectangle(-60_000.0, 0.0, -30_000.0, 20_000.0);
    let spots = vec![
        (at(-55_000.0, 5000.0), 800.0),
        (at(-45_000.0, 12_000.0), -600.0),
        (at(-35_000.0, 15_000.0), 1500.0),
    ];
    let terrain = t.create_terrain(ground, land.clone(), spots)?;
    let path = rectangle(-50_000.0, 2000.0, -48_000.0, 18_000.0);
    let gravel = t.add_material("Gravel")?;
    t.create_ground_area(terrain, path, Some(gravel))?;
    t.create_property_line(ground, land)?;
    let block = rectangle(-60_000.0, 30_000.0, -50_000.0, 38_000.0);
    let mass = t.create_mass(ground, block, 6000.0)?;
    t.set_parameter(mass, BuiltIn::TopSize, Value::Number(50.0))?;
    let shed = rectangle(-45_000.0, 30_000.0, -40_000.0, 34_000.0);
    for (category, height, edges) in [
        (
            Category::Roofs,
            3000.0,
            vec![(Category::Fascias, 0), (Category::Gutters, 2)],
        ),
        (Category::Floors, 0.0, vec![(Category::SlabEdges, 1)]),
    ] {
        let slab = t.types_in(category)[0];
        let slab = t.create_slab(slab, ground, height, vec![shed.clone()])?;
        for (category, edge) in edges {
            t.create_edging(t.types_in(category)[0], slab, &[edge].into())?;
        }
    }
    Ok(())
}

/// An office from Revit 2027 in both versions of IFC, with Revit's own schedule of it.
fn office(version: &str) -> Imported {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples");
    let path = format!("{folder}/Sample-Two-Storey-Office-{version}.ifc");
    read_ifc(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Volumes in cubic metres that Revit gives for one category, smallest first.
fn scheduled(category: &str) -> Vec<f64> {
    let schedule = include_str!("samples/Sample-Two-Storey-Office-Schedule.csv");
    let rows = schedule.lines().map(|l| l.split(',').collect::<Vec<_>>());
    let rows = rows.filter(|r| r[1] == category);
    let mut all: Vec<f64> = rows.map(|r| r[10].parse().unwrap_or(0.0)).collect();
    all.sort_by(f64::total_cmp);
    all
}

#[test]
fn an_office_from_revit_comes_back_the_size_revit_says() {
    for version in ["IFC4", "IFC2x3"] {
        let first = office(version);
        let again = there_and_back(&first.doc).1;
        for (doc, trip) in [(&first.doc, "read"), (&again.doc, "back")] {
            let model = BuildingModel::new(doc);
            let sorted = |mut all: Vec<f64>| {
                all.sort_by(f64::total_cmp);
                all
            };
            let walls = model.walls().values().map(|w| w.volume() / 1e9);
            let roofs = model.slabs().values();
            let roofs = roofs.filter(|s| s.category == Category::Roofs);
            for (category, ours) in [
                ("Walls", sorted(walls.collect())),
                ("Roofs", sorted(roofs.map(|s| s.volume() / 1e9).collect())),
            ] {
                let theirs = scheduled(category);
                assert_eq!(ours.len(), theirs.len(), "{version} {trip} {category}");
                let near = |a: f64, b: f64, by: f64| (a / b - 1.0).abs() < by;
                let mut left = ours;
                let mut other = vec![];
                for b in theirs {
                    match left.iter().position(|a| near(*a, b, 0.002)) {
                        Some(i) => _ = left.remove(i),
                        None => other.push(b),
                    }
                }
                // From IFC4, two walls of each storey stop at the partition they meet: 3% small.
                let known = (version, trip, category) == ("IFC4", "read", "Walls");
                let known = if known { 4 } else { 0 };
                let what = format!("{version} {trip} {category}: {left:?} for {other:?}");
                assert_eq!(other.len(), known, "{what}");
                let mut pairs = left.iter().zip(&other);
                assert!(pairs.all(|(a, b)| near(*a, *b, 0.035)), "{what}");
            }
            assert_eq!(doc.grids().len(), scheduled("Grids").len());
            assert_eq!(doc.levels().len(), scheduled("Levels").len());
        }
    }
}

/// How many columns a file says are load-bearing, and how many it says are not.
fn load_bearing(text: &str) -> [usize; 2] {
    let read = Read::new(text);
    let columns: Vec<_> = read.known(|k| k == "IFCCOLUMN").into_keys().collect();
    let data = read.data(false);
    ["T", "F"].map(|is| {
        let said = format!("'Pset_ColumnCommon'/'LoadBearing'=IFCBOOLEAN(.{is}.)");
        let says = |c: &&String| data.get(*c).is_some_and(|d| d.contains(&said));
        columns.iter().filter(says).count()
    })
}

#[test]
fn columns_say_whether_they_are_load_bearing() {
    // Revit says so of 36, and says nothing of the two that are only for show.
    for version in ["IFC4", "IFC2x3"] {
        let mut doc = office(version).doc;
        for _ in 0..2 {
            let (text, again) = there_and_back(&doc);
            assert_eq!(load_bearing(&text), [36, 0], "{version}");
            doc = again.doc;
        }
    }
}

/// How many corners the outline of each column of a file has.
fn column_corners(text: &str) -> Vec<usize> {
    let all: Vec<_> = text.lines().filter_map(entity).collect();
    let find = |id: &str| {
        let id = id.trim_matches(['(', ')', '#']).parse::<u64>().unwrap();
        &all.iter().find(|e| e.0 == id).unwrap().2
    };
    let columns = all.iter().filter(|e| e.1 == "IFCCOLUMN");
    columns
        .map(|(_, _, column)| {
            let body = find(&find(&column[6])[2]);
            let mut solid = find(&body[3]);
            if body[2] == "'MappedRepresentation'" {
                solid = find(&find(&find(&solid[0])[1])[3]);
            }
            let line = find(&find(&solid[0])[2]);
            // It ends where it starts.
            line[0].split(',').count() - 1
        })
        .collect()
}

#[test]
fn columns_for_show_have_an_outline_of_their_own() {
    // Revit makes one family of columns with the same outline, in one category. Two in
    // the office are for show, and as large as two that hold up its canopy.
    for version in ["IFC4", "IFC2x3"] {
        let mut doc = office(version).doc;
        // Reading takes the extra corner away, so they do not add up.
        for _ in 0..2 {
            let (text, again) = there_and_back(&doc);
            let corners = column_corners(&text);
            let count = |n| corners.iter().filter(|c| **c == n).count();
            assert_eq!((corners.len(), count(5)), (38, 2), "{version} {corners:?}");
            doc = again.doc;
        }
    }
}

#[test]
fn a_column_may_have_corners_on_top_of_each_other() {
    let mut doc = office("IFC4").doc;
    let ids = doc.families().into_iter();
    let ids = ids.filter(|f| doc.category(*f) == Ok(Category::Columns));
    let family = ids
        .into_iter()
        .find(|f| !doc.solids(*f).unwrap().is_empty());
    let family = family.unwrap();
    let mut solids = doc.solids(family).unwrap().to_vec();
    if let SolidShape::Extrusion { corners, .. } = &mut solids[0].shape {
        corners.insert(0, corners[0].clone());
    }
    doc.transact("Twice", |t| t.set_solids(family, solids))
        .unwrap();
    let text = write_ifc(&doc, &BuildingModel::new(&doc), "Column", WHEN);
    assert!(!text.contains("NaN"));
}

#[test]
fn load_bearing_is_found_wherever_a_file_says_it() {
    let mut doc = Document::new();
    doc.transact("Column", |t| {
        let level = t.create_level(None, 0.0)?;
        let kind = t.types_in(Category::StructuralColumns)[0];
        let up = TopConstraint::Unconnected { height: 3000.0 };
        t.create_post(kind, level, up, at(0.0, 0.0), 0.0).map(drop)
    })
    .unwrap();
    let text = there_and_back(&doc).0;
    assert_eq!(load_bearing(&text), [1, 0]);
    let columns = |e: &(u64, &str, Vec<String>)| e.1 == "IFCCOLUMN";
    let column = text.lines().filter_map(entity).find(columns).unwrap().0;
    let common = text.lines().find(|l| l.contains("'Pset_ColumnCommon'"));
    let common = common.and_then(entity).unwrap().0;
    let related = format!("(#{column}),#{common})");
    assert!(text.contains(&related));
    let and = |more: &str| text.replacen("ENDSEC;\nEND-ISO", &format!("{more}ENDSEC;\nEND-ISO"), 1);
    let back = |text: &str| {
        let doc = read_ifc(text).unwrap().doc;
        load_bearing(&there_and_back(&doc).0)
    };
    // In a set of someone else's, which does not count.
    let other = and(&format!(
        "#900001=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.F.),$);
#900002=IFCPROPERTYSET('0000000000000000000001',$,'Mine',$,(#900001));
#900003=IFCRELDEFINESBYPROPERTIES('0000000000000000000002',$,$,$,(#{column}),#900002);\n"
    ));
    assert_ne!(other, text);
    assert_eq!(back(&other), [1, 0]);
    // Among several sets together.
    let together = format!("(#{column}),IFCPROPERTYSETDEFINITIONSET((#{common})))");
    assert_eq!(back(&text.replace(&related, &together)), [1, 0]);
    // Only on its type, and nowhere.
    let nowhere = |text: &str| text.replace(&related, &format!("(),#{common})"));
    let on_type = and(&format!(
        "#900001=IFCCOLUMNTYPE('0000000000000000000001',$,'Post',$,$,(#{common}),$,$,$,.COLUMN.);
#900002=IFCRELDEFINESBYTYPE('0000000000000000000002',$,$,$,(#{column}),#900001);\n"
    ));
    assert_eq!(back(&nowhere(&on_type)), [1, 0]);
    assert_eq!(back(&nowhere(&text)), [0, 0]);

    // On the type of a column that was made here.
    let mut doc = read_ifc(&nowhere(&text)).unwrap().doc;
    doc.transact("Say so", |t| {
        let scope = ParameterScope::Type;
        let new = NewParameter::new("Load Bearing", DataType::YesNo, scope);
        let parameter = t.add_project_parameter(new, &[Category::Columns])?;
        let kind = t.types_in(Category::Columns);
        for kind in kind {
            t.set_parameter(kind, parameter, Value::YesNo(true))?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(load_bearing(&there_and_back(&doc).0), [1, 0]);
}

/// A value with its number, if it is one, to nine figures and in radians.
fn alike(value: &str, degrees: bool) -> String {
    let parts = value.split_once('(').zip(value.strip_suffix(')'));
    let number = parts.and_then(|((kind, rest), _)| {
        let number: f64 = rest.trim_end_matches(')').parse().ok()?;
        Some((kind, number))
    });
    let bare = value.parse::<f64>().ok().map(|n| ("", n));
    match number.or(bare) {
        Some((kind, n)) if degrees && kind.contains("PLANEANGLE") => {
            format!("{kind} {:.8e}", n.to_radians())
        }
        Some((kind, n)) => format!("{kind} {n:.8e}"),
        None => value.into(),
    }
}

/// A file's entities by number, and what each says with those in it written out.
struct Read(BTreeMap<u64, (String, Vec<String>)>);

impl Read {
    fn new(text: &str) -> Self {
        let joined = text.replace("\r\n", "\n").replace(";\n", ";\u{1}");
        let joined = joined.replace('\n', "");
        let lines = joined.split('\u{1}').map(|l| l.replacen("= ", "=", 1));
        let all = lines.filter_map(|l| {
            let (id, kind, values) = entity(l.trim())?;
            Some((id, (kind.trim().to_string(), values)))
        });
        Self(all.collect())
    }

    fn ids(text: &str) -> Vec<u64> {
        let parts = text.split('#').skip(1);
        let digits = |p: &str| {
            p.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        };
        parts.filter_map(|p| digits(p).parse().ok()).collect()
    }

    /// The identifiers of everything of the kinds wanted.
    fn known(&self, wanted: impl Fn(&str) -> bool) -> BTreeMap<String, u64> {
        let all = self.0.iter().filter(|(_, (kind, _))| wanted(kind));
        all.map(|(id, (_, v))| (v[0].clone(), *id)).collect()
    }

    /// A value, with whatever it refers to written out.
    fn said(&self, value: &str, degrees: bool) -> String {
        let inner = Self::ids(value).into_iter().map(|id| {
            let (kind, values) = &self.0[&id];
            let values = values.iter().map(|v| self.said(v, degrees));
            format!("{kind}{:?}", values.collect::<Vec<_>>())
        });
        match value.contains('#') {
            true => inner.collect(),
            false => alike(value, degrees),
        }
    }

    /// `Set/Property=value` for all that is said of each thing, by its identifier.
    fn data(&self, quantities: bool) -> BTreeMap<String, BTreeSet<String>> {
        let mut all: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut units = self.0.values();
        let degrees =
            units.any(|(k, v)| k == "IFCCONVERSIONBASEDUNIT" && v[1] == ".PLANEANGLEUNIT.");
        let mut give = |to: u64, set: u64| {
            let (kind, set) = &self.0[&set];
            let ours = set[2] == "'Paramaxis'";
            if ours || (kind == "IFCELEMENTQUANTITY") != quantities {
                return;
            }
            let own = all.entry(self.0[&to].1[0].clone()).or_default();
            if kind.starts_with("IFCCLASSIFICATION") {
                own.insert(format!("{}={}", set[1], set[0]));
                return;
            }
            if !(kind == "IFCPROPERTYSET" || quantities) {
                return;
            }
            for id in Self::ids(set.last().unwrap()) {
                let (kind, p) = &self.0[&id];
                let at = if kind.starts_with("IFCQUANTITY") {
                    3
                } else {
                    2
                };
                let value = self.said(&p[at], degrees);
                own.insert(format!("{}/{}={value}", set[2], p[0]));
            }
        };
        for (kind, v) in self.0.values() {
            match kind.as_str() {
                "IFCRELDEFINESBYPROPERTIES" | "IFCRELASSOCIATESCLASSIFICATION" => {
                    for to in Self::ids(&v[4]) {
                        Self::ids(&v[5]).into_iter().for_each(|set| give(to, set));
                    }
                }
                _ => {}
            }
        }
        for (id, (kind, v)) in &self.0 {
            if (kind.ends_with("TYPE") || kind.ends_with("STYLE")) && v.len() > 8 {
                Self::ids(&v[5]).into_iter().for_each(|set| give(*id, set));
            }
        }
        all
    }
}

/// Elements that are written with their storey, but not their parts.
fn is_element(kind: &str) -> bool {
    [
        "IFCWALL",
        "IFCDOOR",
        "IFCWINDOW",
        "IFCSLAB",
        "IFCROOF",
        "IFCCOLUMN",
        "IFCCOVERING",
        "IFCOPENINGELEMENT",
        "IFCCURTAINWALL",
        "IFCBUILDINGELEMENTPROXY",
        "IFCFURNITURE",
        "IFCSANITARYTERMINAL",
        "IFCLIGHTFIXTURE",
        "IFCSPACE",
        "IFCBUILDINGSTOREY",
        "IFCPROJECT",
        "IFCSITE",
        "IFCBUILDING",
        "IFCGRID",
        "IFCBEAM",
        "IFCMEMBER",
        "IFCPLATE",
        "IFCRAILING",
        "IFCSTAIR",
        "IFCSTAIRFLIGHT",
        "IFCRAMP",
        "IFCELEMENTASSEMBLY",
        "IFCGEOGRAPHICELEMENT",
        "IFCFURNISHINGELEMENT",
        "IFCFLOWTERMINAL",
        "IFCFLOWSEGMENT",
        "IFCFLOWFITTING",
        "IFCPIPESEGMENT",
        "IFCDUCTSEGMENT",
    ]
    .contains(&kind)
}

#[test]
fn what_is_not_edited_goes_back_as_it_came() {
    for version in ["IFC4", "IFC2x3"] {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples");
        let path = format!("{folder}/Sample-Two-Storey-Office-{version}.ifc");
        let came = Read::new(&std::fs::read_to_string(path).unwrap());
        let imported = office(version);
        // Saved and opened again on the way.
        let doc = Document::from_file(&imported.doc.to_file()).unwrap();
        let (text, again) = there_and_back(&doc);
        let went = Read::new(&text);
        let theirs = came.known(|k| k.starts_with("IFC"));
        let ours = went.known(is_element);
        assert!(ours.len() > 300, "{version}: {}", ours.len());
        let new = ours.iter().filter(|(g, _)| !theirs.contains_key(*g));
        let new: Vec<_> = new.map(|(_, id)| &went.0[id]).collect();
        // One floor is in two parts, which are two floors here. One of them is new.
        let is_floor = new.iter().all(|(kind, _)| kind == "IFCSLAB");
        assert!(is_floor && new.len() <= 1, "{version} {new:?}");
        // All are of the kind they were, or of the kind that their type said.
        for (id, at) in ours.iter().filter(|(id, _)| theirs.contains_key(*id)) {
            let [was, now] = [&came.0[&theirs[id]].0, &went.0[at].0];
            let is_same = was.trim_end_matches("STANDARDCASE") == now;
            let was_vague = was.starts_with("IFCFLOW") || was == "IFCFURNISHINGELEMENT";
            assert!(is_same || was_vague, "{version} {id}: {was} is now {now}");
        }
        // The same for types, and nothing has two.
        let types = went.known(|k| k.ends_with("TYPE") && !k.starts_with("IFCREL"));
        let new = types.iter().filter(|(g, _)| !theirs.contains_key(*g));
        let new: Vec<_> = new.map(|(_, id)| &went.0[id]).collect();
        assert!(new.is_empty(), "{version} {new:?}");
        let rooted = went
            .0
            .values()
            .filter(|(_, v)| v[0].len() == 24 && v.len() > 3 && v[1] == "#6");
        let rooted: Vec<_> = rooted.map(|(_, v)| &v[0]).collect();
        let different: BTreeSet<_> = rooted.iter().collect();
        assert_eq!(rooted.len(), different.len());

        let is_whole = |g: &String| {
            let kind = &went.0[&ours[g]].0;
            [
                "IFCPROJECT",
                "IFCSITE",
                "IFCBUILDING",
                "IFCBUILDINGSTOREY",
                "IFCGRID",
            ]
            .contains(&kind.as_str())
        };
        for quantities in [false, true] {
            let (was, now) = (came.data(quantities), went.data(quantities));
            let (mut count, mut in_parts) = (0, 0);
            // The older file was made without any.
            let no_sums = quantities && version == "IFC2x3";
            for id in ours.keys().chain(types.keys()) {
                if !theirs.contains_key(id) {
                    continue;
                }
                // Those of a whole building are not looked into.
                if quantities && ours.contains_key(id) && is_whole(id) {
                    continue;
                }
                let none = BTreeSet::new();
                let (was, now) = (was.get(id).unwrap_or(&none), now.get(id).unwrap_or(&none));
                // Quantities of the floor in two parts are of neither.
                if quantities && now.is_empty() && !was.is_empty() {
                    assert_eq!(went.0[&ours[id]].0, "IFCSLAB");
                    in_parts += 1;
                    continue;
                }
                count += was.len();
                let gone: Vec<_> = was.difference(now).collect();
                let added: Vec<_> = now.difference(was).collect();
                assert!(
                    gone.is_empty() && added.is_empty(),
                    "{version} {id}: {gone:?} {added:?}"
                );
            }
            assert!(
                (count > 100 || no_sums) && in_parts <= 1,
                "{version} {quantities} {count} {in_parts}"
            );
        }
        // And once more is no different.
        let (text, _) = there_and_back(&again.doc);
        let twice = Read::new(&text);
        assert_eq!(twice.known(is_element).len(), ours.len());
        assert!(twice.known(is_element).keys().eq(ours.keys()));
        assert_eq!(twice.data(false), went.data(false));
    }
}

#[test]
fn only_what_is_new_has_a_new_identifier() {
    let mut doc = office("IFC4").doc;
    let before = Read::new(&there_and_back(&doc).0);
    let id_of = |doc: &Document, id| doc.received(id).unwrap().global_id.clone();
    let walls = BuildingModel::new(&doc);
    let has_no_doors = walls
        .walls()
        .iter()
        .filter(|(_, w)| w.openings().is_empty());
    let mut plain = has_no_doors.map(|(id, _)| *id);
    let (split, copied, moved) = (plain.next(), plain.next(), plain.next());
    let [split, copied, moved] = [split, copied, moved].map(Option::unwrap);
    let (rest, copies) = doc
        .transact("Edit", |t| {
            let line = t.wall_geometry(split)?.centerline;
            let rest = t.split_wall(split, line.at(line.length() / 2.0))?;
            let by = Transform::translation(50_000.0, 0.0);
            let copies = t.copy(&[copied].into(), &by)?;
            t.transform(&[moved].into(), &by)?;
            Ok((rest, copies))
        })
        .unwrap();
    for id in [split, copied, moved] {
        assert!(id_of(&doc, id).is_some());
    }
    assert_eq!(id_of(&doc, rest), None);
    assert_eq!(id_of(&doc, copies[0]), None);
    assert_eq!(
        doc.received(rest).unwrap().data,
        doc.received(split).unwrap().data
    );

    let after = Read::new(&there_and_back(&doc).0);
    // A room can be left open by a wall that has gone.
    let wanted = |k: &str| is_element(k) && k != "IFCSPACE";
    let (was, now) = (before.known(wanted), after.known(wanted));
    let gone: Vec<_> = was.iter().filter(|(g, _)| !now.contains_key(*g)).collect();
    let gone: Vec<_> = gone.iter().map(|(_, id)| &before.0[id]).collect();
    assert!(gone.is_empty(), "{gone:?}");
    assert_eq!(now.len(), was.len() + 2);
    // Data stays, but quantities only for what is as it was.
    let quoted = |id| format!("'{}'", id_of(&doc, id).unwrap());
    let (data, sums) = (after.data(false), after.data(true));
    for id in [split, moved] {
        assert_eq!(data[&quoted(id)], before.data(false)[&quoted(id)]);
        assert!(!sums.contains_key(&quoted(id)));
    }
    assert_eq!(sums[&quoted(copied)], before.data(true)[&quoted(copied)]);

    // Undone, it is as it was.
    doc.undo(1);
    let undone = Read::new(&there_and_back(&doc).0);
    assert_eq!(undone.data(true), before.data(true));
}

fn walls_of(doc: &Document) -> Vec<ElementId> {
    BuildingModel::new(doc).walls().keys().copied().collect()
}

/// Where the lowest corner of the first wall is in a file, by its placements.
fn first_wall(text: &str) -> [f64; 3] {
    let read = Read::new(text);
    let numbers = |v: &str| {
        let v = v.trim_matches(['(', ')']).split(',');
        v.map(|n| n.parse::<f64>().unwrap()).collect::<Vec<_>>()
    };
    let wall = read.0.values().find(|(k, _)| k == "IFCWALL").unwrap();
    let shape = &read.0[&Read::ids(&wall.1[6])[0]];
    let body = &read.0[Read::ids(&shape.1[2]).last().unwrap()];
    let solid = &read.0[&Read::ids(&body.1[3])[0]];
    let outline = &read.0[&Read::ids(&read.0[&Read::ids(&solid.1[0])[0]].1[2])[0]];
    let corner = numbers(&read.0[&Read::ids(&outline.1[0])[0]].1[0]);
    let mut p = [corner[0], corner[1], 0.0];
    let mut at = Read::ids(&wall.1[5]).first().copied();
    while let Some(id) = at {
        let placed = &read.0[&id].1;
        let axes = &read.0[&Read::ids(&placed[1])[0]].1;
        let o = numbers(&read.0[&Read::ids(&axes[0])[0]].1[0]);
        let x = match Read::ids(&axes[2]).first() {
            Some(x) => numbers(&read.0[x].1[0]),
            None => vec![1.0, 0.0],
        };
        p = [
            o[0] + p[0] * x[0] - p[1] * x[1],
            o[1] + p[0] * x[1] + p[1] * x[0],
            o[2] + p[2],
        ];
        at = Read::ids(&placed[0]).first().copied();
    }
    p
}

#[test]
fn a_site_far_away_goes_back_where_it_was() {
    let near = there_and_back(&house()).0;
    // As Revit writes shared coordinates: the site itself is there, and turned.
    let site = near.lines().find(|l| l.contains("=IFCSITE(")).unwrap();
    let place = entity(site).unwrap().2[5].clone();
    let line = near
        .lines()
        .find(|l| l.starts_with(&format!("{place}=")))
        .unwrap();
    let far = near.replacen(
        line,
        &format!(
            "#900001=IFCCARTESIANPOINT((530000000.,180000000.,25000.));
#900002=IFCDIRECTION((0.,0.,1.));
#900003=IFCDIRECTION((0.939692620785908,0.342020143325669,0.));
#900004=IFCAXIS2PLACEMENT3D(#900001,#900002,#900003);
{place}=IFCLOCALPLACEMENT($,#900004);"
        ),
        1,
    );
    let first = read_ifc(&far).unwrap();
    // It is upright on the plan, with its levels as they were.
    let (doc, plain) = (&first.doc, read_ifc(&near).unwrap().doc);
    let heights = |doc: &Document| {
        let levels = doc.levels().into_iter();
        levels
            .map(|l| doc.elevation(l).unwrap())
            .collect::<Vec<_>>()
    };
    for (a, b) in heights(doc).iter().zip(heights(&plain)) {
        assert!((a - b).abs() < 1e-3, "{a} {b}");
    }
    for (a, b) in walls_of(doc).into_iter().zip(walls_of(&plain)) {
        let (a, b) = (
            doc.wall_geometry(a).unwrap(),
            plain.wall_geometry(b).unwrap(),
        );
        let (a, b) = (a.centerline, b.centerline);
        assert!((a.start.x - b.start.x).hypot(a.start.y - b.start.y) < 0.01);
    }
    let survey = doc.survey();
    assert!((survey.turn - 20.0).abs() < 1e-5 && (survey.height(0.0) - 25_000.0).abs() < 0.01);
    let there = survey.of(at(0.0, 0.0));
    assert!((there.x - 530e6).hypot(there.y - 180e6) < 0.01);
    // Twice, as errors could add up.
    let (once, again) = there_and_back(doc);
    let twice = there_and_back(&again.doc).0;
    for text in [&once, &twice] {
        assert!(!text.contains("IFCMAPCONVERSION"));
        let (a, b) = (first_wall(&far), first_wall(text));
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.01), "{a:?} {b:?}");
    }
    // Once there is more to say of where that is, it is said of the file's origin.
    let mut doc = first.doc;
    doc.transact("Survey", |t| {
        let point = t.survey_point().unwrap();
        t.set_survey_point(Some(SurveyPoint {
            east: point.east + 5000.0,
            grid: "EPSG:27700".into(),
            ..point
        }))
    })
    .unwrap();
    let (text, back) = there_and_back(&doc);
    assert!(text.contains("IFCMAPCONVERSION") && text.contains(",5.,0.,0.,1.,0.,0.001)"));
    let there = back.doc.survey().of(at(0.0, 0.0));
    assert!(
        (there.x - 530_005_000.0).hypot(there.y - 180e6) < 0.1,
        "{there:?}"
    );
}

#[test]
fn received_values_are_in_the_units_written() {
    let text = there_and_back(&house()).0;
    let wall = text
        .lines()
        .filter_map(entity)
        .find(|e| e.1 == "IFCWALL")
        .unwrap()
        .0;
    let mm = "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)";
    let more = format!(
        "#900001=IFCPROPERTYSINGLEVALUE('Long',$,IFCLENGTHMEASURE(2.5),$);
#900002=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(7),$);
#900003=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#900004=IFCPROPERTYSINGLEVALUE('Own',$,IFCLENGTHMEASURE(4.),#900003);
#900005=IFCPROPERTYSINGLEVALUE('Small',$,IFCREAL(0.00000012),$);
#900006=IFCPROPERTYREFERENCEVALUE('Odd',$,$,#{wall});
#900007=IFCPROPERTYSET('0000000000000000000001',$,'It''s \\X2\\00E9\\X0\\',$,(#900001,#900002,#900004,#900005,#900006));
#900008=IFCRELDEFINESBYPROPERTIES('0000000000000000000002',$,$,$,(#{wall}),#900007);
ENDSEC;\nEND-ISO"
    );
    // The shapes become a thousand times larger, which does not matter here.
    let metres = text.replacen(mm, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)", 1);
    for (file, long) in [(&text, "2.5"), (&metres, "2500.")] {
        let read = read_ifc(&file.replacen("ENDSEC;\nEND-ISO", &more, 1)).unwrap();
        assert!(
            read.notes.iter().any(|n| n == "1 property value not kept"),
            "{:?}",
            read.notes
        );
        let out = there_and_back(&read.doc).0;
        for property in [
            format!("('Long',$,IFCLENGTHMEASURE({long}),$)"),
            "('Count',$,IFCINTEGER(7),$)".into(),
            "('Own',$,IFCLENGTHMEASURE(4.),#".into(),
            "('Small',$,IFCREAL(0.00000012),$)".into(),
        ] {
            assert!(out.contains(&property), "{property}");
        }
        assert!(out.contains(",'It''s \\X2\\00E9\\X0\\',$,("));
        let mut walls = walls_of(&read.doc).into_iter();
        let id = walls.find(|w| !read.doc.received_shown(*w).is_empty());
        let shown = read.doc.received_shown(id.unwrap());
        let set = shown.iter().find(|(name, _)| name == "It's é").unwrap();
        assert_eq!(set.1[1], ("Count".to_string(), "7".to_string()));
    }
}

#[test]
fn an_identifier_used_twice_is_only_kept_once() {
    let text = there_and_back(&house()).0;
    let walls = Read::new(&text).known(|k| k == "IFCWALL");
    let ids: Vec<_> = walls.keys().collect();
    let same = text.replace(ids[1].as_str(), ids[0]);
    let read = read_ifc(&same.replace(ids[2].as_str(), "'not one'")).unwrap();
    let wanted = "1 identifier used more than once, so given new ones";
    assert!(read.notes.iter().any(|n| n == wanted), "{:?}", read.notes);
    let out = there_and_back(&read.doc).0;
    let out = Read::new(&out).known(|k| k == "IFCWALL");
    assert!(out.len() == walls.len() && out.contains_key(ids[0]));

    // An element keeps one that its type has as well.
    let types = Read::new(&text).known(|k| k == "IFCWALLTYPE");
    let same = types
        .keys()
        .fold(text.clone(), |text, id| text.replace(id.as_str(), ids[0]));
    let out = there_and_back(&read_ifc(&same).unwrap().doc).0;
    assert!(
        Read::new(&out)
            .known(|k| k == "IFCWALL")
            .contains_key(ids[0])
    );
}

#[test]
fn a_type_says_which_of_its_kind_it_is_in_any_project() {
    let text = there_and_back(&house()).0.replace("\r\n", "\n");
    let kind = text.lines().find(|l| l.contains("=IFCWALLTYPE(")).unwrap();
    let text = text.replace(kind, &kind.replace(".NOTDEFINED.", ".SHEAR."));
    for (schema, wanted) in [("IFC4", true), ("IFC2X3", false)] {
        let text = text.replace(
            "FILE_SCHEMA(('IFC4'))",
            &format!("FILE_SCHEMA(('{schema}'))"),
        );
        let mut doc = read_ifc(&text).unwrap().doc;
        // As in a project that did not come from IFC, once pasted there.
        doc.transact("Forget", |t| {
            t.set_project(ProjectInfo {
                received: None,
                ..t.project()
            })
        })
        .unwrap();
        assert_eq!(
            there_and_back(&doc).0.contains(".SHEAR."),
            wanted,
            "{schema}"
        );
    }
}

/// A house with more in its file, which can be of its first wall.
fn house_with(more: impl Fn(u64) -> String) -> String {
    let text = there_and_back(&house()).0;
    let mut all = text.lines().filter_map(entity);
    let wall = all.find(|e| e.1 == "IFCWALL").unwrap().0;
    let more = more(wall) + "\nENDSEC;\nEND-ISO";
    text.replacen("ENDSEC;\nEND-ISO", &more, 1)
}

/// The same with a set of properties, #900000, on that wall.
fn house_with_set(properties: &str, more: &str) -> String {
    house_with(|wall| {
        format!(
            "#900000=IFCPROPERTYSET('0000000000000000000001',$,'Theirs',$,({properties}));
#899999=IFCRELDEFINESBYPROPERTIES('0000000000000000000002',$,$,$,(#{wall}),#900000);
{more}"
        )
    })
}

#[test]
fn received_areas_and_volumes_are_in_the_units_written() {
    let text = house_with_set(
        "#900001,#900002",
        "#900001=IFCPROPERTYSINGLEVALUE('A',$,IFCAREAMEASURE(3000000.),$);
#900002=IFCPROPERTYSINGLEVALUE('V',$,IFCVOLUMEMEASURE(4000000000.),$);",
    );
    let text = text
        .replace(".AREAUNIT.,$,", ".AREAUNIT.,.MILLI.,")
        .replace(".VOLUMEUNIT.,$,", ".VOLUMEUNIT.,.MILLI.,");
    let read = Read::new(&there_and_back(&read_ifc(&text).unwrap().doc).0);
    for (name, wanted) in [("'A'", 3.0), ("'V'", 4.0)] {
        let mut all = read.0.values();
        let found = all.find(|(k, v)| k == "IFCPROPERTYSINGLEVALUE" && v[0] == name);
        let value = &found.unwrap().1[2];
        let value = value.split(['(', ')']).nth(1).unwrap();
        assert!(near(value.parse().unwrap(), wanted), "{name} {value}");
    }
}

#[test]
fn tables_and_choices_are_in_units_of_their_own() {
    let text = house_with_set(
        "#900001,#900002",
        "#900001=IFCPROPERTYTABLEVALUE('T',$,(IFCLENGTHMEASURE(2.)),(IFCLENGTHMEASURE(3.)),$,#900003,$,$);
#900002=IFCPROPERTYENUMERATEDVALUE('E',$,(IFCLENGTHMEASURE(4.)),#900004);
#900003=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#900004=IFCPROPERTYENUMERATION('Sizes',(IFCLENGTHMEASURE(4.),IFCLENGTHMEASURE(5.)),#900003);",
    );
    let mm = "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)";
    let text = text.replacen(mm, "IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)", 1);
    let read = read_ifc(&text).unwrap().doc;
    let out = there_and_back(&read).0;
    // Only the second column goes by the units of the project.
    for wanted in [
        "('T',$,(IFCLENGTHMEASURE(2.)),(IFCLENGTHMEASURE(3000.)),$,#",
        "('E',$,(IFCLENGTHMEASURE(4.)),#",
        "('Sizes',(IFCLENGTHMEASURE(4.),IFCLENGTHMEASURE(5.)),#",
    ] {
        assert!(out.contains(wanted), "{wanted}");
    }
    let mut shown = walls_of(&read)
        .into_iter()
        .flat_map(|w| read.received_shown(w));
    let set = shown.find(|(name, _)| name == "Theirs").unwrap();
    assert_eq!(set.1[0], ("T".to_string(), "2: 3000".to_string()));
}

#[test]
fn data_that_cannot_be_kept_is_left_out_and_said() {
    let said = |text: &str, wanted: &str| {
        let read = read_ifc(text).unwrap();
        assert!(
            read.notes.iter().any(|n| n.contains(wanted)),
            "{:?}",
            read.notes
        );
        // What is saved can be opened, and written.
        let again = Document::from_file(&read.doc.to_file()).unwrap();
        there_and_back(&again);
    };
    // Each refers to the next, down to lists in lists.
    let mut deep = String::new();
    for i in 1..14 {
        deep += &format!(
            "#{}=IFCCOMPLEXPROPERTY('C',$,'',(#{}));\n",
            900_000 + i,
            900_001 + i
        );
    }
    let lists = format!("{}1{}", "(".repeat(25), ")".repeat(25));
    deep += &format!("#900014=IFCPROPERTYLISTVALUE('L',$,{lists},$);");
    said(
        &house_with_set("#900001", &deep),
        "data not kept: 1 propertyset",
    );

    // Eight to the power of twelve, if it were all kept.
    let mut wide = String::new();
    for layer in 1..13 {
        let next: Vec<_> = (0..8)
            .map(|i| format!("#{}", 900_010 + layer * 10 + i))
            .collect();
        for i in 0..8 {
            let id = 900_000 + layer * 10 + i;
            wide += &format!("#{id}=IFCCOMPLEXPROPERTY('C',$,'',({}));\n", next.join(","));
        }
    }
    for i in 0..8 {
        let id = 900_130 + i;
        wide += &format!("#{id}=IFCPROPERTYSINGLEVALUE('S',$,IFCREAL(1.),$);\n");
    }
    said(
        &house_with_set("#900010", &wide),
        "data not kept: 1 propertyset",
    );

    let empty = house_with(|_| "#900001=IFCSIUNIT();".into());
    let empty = empty.replacen("IFCUNITASSIGNMENT((", "IFCUNITASSIGNMENT((#900001,", 1);
    said(&empty, "data not kept: 1 siunit");

    let typed = there_and_back(&house()).0;
    let typed = typed.replace("IFCWALLTYPE(", "IFCWALLTYPE (");
    let odd = typed.replace(".NOTDEFINED.);", ".NOT-DEFINED.);");
    assert_ne!(typed, odd);
    let read = read_ifc(&odd).unwrap().doc;
    Document::from_file(&read.to_file()).unwrap();
}

#[test]
fn new_things_are_not_given_an_identifier_that_came_back() {
    let mut doc = house();
    let walls = walls_of(&doc);
    let ids = |doc: &Document| {
        let text = there_and_back(doc).0;
        let known = Read::new(&text).known(|k| k == "IFCWALL");
        known.into_keys().collect::<Vec<_>>()
    };
    let before = ids(&doc);
    // One is now known by what each of the others was going to be.
    for id in &before {
        let received = Received {
            global_id: Some(id.trim_matches('\'').into()),
            ..Received::default()
        };
        doc.transact("Received", |t| t.set_received(walls[0], received))
            .unwrap();
        let now = ids(&doc);
        assert!(now.contains(id) && now.len() == before.len(), "{now:?}");
    }
}

#[test]
fn a_wall_that_came_without_a_type_goes_back_with_the_one_it_is_given() {
    let text = there_and_back(&house()).0;
    let untyped: Vec<_> = text
        .lines()
        .filter(|l| !l.contains("IFCRELDEFINESBYTYPE"))
        .collect();
    let mut doc = read_ifc(&untyped.join("\n")).unwrap().doc;
    let types = |doc: &Document| {
        let read = Read::new(&there_and_back(doc).0);
        read.known(|k| k == "IFCWALLTYPE").len()
    };
    assert_eq!(types(&doc), 0);
    let wall = walls_of(&doc)[0];
    doc.transact("Type", |t| {
        let other = t.duplicate_type(t.type_of(wall)?, "Other")?;
        t.change_type(wall, other)
    })
    .unwrap();
    assert_eq!(types(&doc), 1);
}

#[test]
fn quantities_of_a_room_go_once_its_ceiling_is_lower() {
    let text = there_and_back(&house()).0;
    let mut all = text.lines().filter_map(entity);
    let room = all.find(|e| e.1 == "IFCSPACE").unwrap().0;
    let more = format!(
        "#900001=IFCQUANTITYVOLUME('Net',$,$,70.,$);
#900002=IFCELEMENTQUANTITY('0000000000000000000001',$,'Theirs',$,$,(#900001));
#900003=IFCRELDEFINESBYPROPERTIES('0000000000000000000002',$,$,$,(#{room}),#900002);
ENDSEC;\nEND-ISO"
    );
    let mut doc = read_ifc(&text.replacen("ENDSEC;\nEND-ISO", &more, 1))
        .unwrap()
        .doc;
    let is_kept = |doc: &Document| there_and_back(doc).0.contains("IFCQUANTITYVOLUME('Net'");
    assert!(is_kept(&doc));
    let level = doc.levels()[0];
    doc.transact("Ceiling", |t| {
        let kind = t.types_in(Category::Ceilings)[0];
        t.create_slab(
            kind,
            level,
            2000.0,
            vec![rectangle(200.0, 200.0, 7800.0, 5800.0)],
        )
    })
    .unwrap();
    assert!(!is_kept(&doc));
}

/// A model from Revit with one of nearly everything.
const DETAILS: &str = include_str!("samples/Sample-Details-IFC4.ifc");

#[test]
fn one_of_nearly_everything_loses_no_more_than_is_known() {
    let came = Read::new(DETAILS);
    // Saved and opened again on the way.
    let doc = read_ifc(DETAILS).unwrap().doc;
    let doc = Document::from_file(&doc.to_file()).unwrap();
    let went = Read::new(&there_and_back(&doc).0);
    // Things and their types, but not what is said of them.
    let is_said = |k: &str| {
        let said = ["IFCREL", "IFCPROPERTY", "IFCPHYSICAL", "IFCELEMENTQ"];
        said.iter().any(|s| k.starts_with(s)) || k.ends_with("PROPERTIES")
    };
    let ours = went.known(|k| !is_said(k));
    let mut gone: BTreeMap<&str, usize> = BTreeMap::new();
    for (id, at) in came.known(|k| !is_said(k)) {
        let (kind, values) = &came.0[&at];
        // Only what has an identifier has an owner next to it.
        if values.get(1).is_none_or(|v| v != "#6") {
            continue;
        }
        match ours.get(&id) {
            Some(at) => assert_eq!(&went.0[at].0, kind, "{id}"),
            None => *gone.entry(kind).or_default() += 1,
        }
    }
    // Take these down as more is kept: ports and systems, and the parts of
    // stairs, ramps, curtain walls and trusses.
    let known = [
        ("IFCBEAM", 3),
        ("IFCBEAMTYPE", 1),
        ("IFCCOVERING", 1),
        ("IFCCOVERINGTYPE", 1),
        ("IFCDISTRIBUTIONELEMENTTYPE", 2),
        ("IFCDISTRIBUTIONPORT", 129),
        ("IFCDISTRIBUTIONSYSTEM", 17),
        ("IFCDOOR", 1),
        ("IFCDOORTYPE", 1),
        ("IFCGRID", 2),
        ("IFCGROUP", 3),
        ("IFCMEMBER", 77),
        ("IFCMEMBERTYPE", 26),
        ("IFCOPENINGELEMENT", 2),
        ("IFCPLATE", 15),
        ("IFCPLATETYPE", 7),
        ("IFCRAILING", 14),
        ("IFCRAILINGTYPE", 1),
        ("IFCRAMPFLIGHT", 3),
        ("IFCSLAB", 11),
        ("IFCSLABTYPE", 3),
        ("IFCSTAIRFLIGHT", 7),
        ("IFCSTAIRFLIGHTTYPE", 5),
    ];
    assert_eq!(gone, BTreeMap::from(known));
    // Bars and other round things that are swept are still described so.
    let swept = |r: &Read| r.0.values().filter(|v| v.0 == "IFCSWEPTDISKSOLID").count();
    assert_eq!([swept(&came), swept(&went)], [67, 67]);
}

/// Files for `ci/validate_ifc.py`, which CI runs on them after the tests.
#[test]
fn samples_are_written_for_the_validator() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ifc");
    std::fs::create_dir_all(&folder).unwrap();
    let mut all = String::new();
    // Revit gives a slope of nothing as a kind of number that is more than that,
    // and it goes back so. The validator would only find Revit's mistake.
    let details = DETAILS.replace("IFCPOSITIVERATIOMEASURE(0.)", "IFCRATIOMEASURE(0.)");
    for (name, doc) in [
        ("starter", starter::house().unwrap()),
        ("house", house()),
        ("wider", wider()),
        ("odd", read_ifc(ODD).unwrap().doc),
        ("office-ifc4", office("IFC4").doc),
        ("office-ifc2x3", office("IFC2x3").doc),
        ("details", read_ifc(&details).unwrap().doc),
    ] {
        let text = write_ifc(&doc, &BuildingModel::new(&doc), name, WHEN);
        std::fs::write(folder.join(name).with_extension("ifc"), &text).unwrap();
        all += &text;
    }
    let made: std::collections::BTreeSet<_> = all.lines().filter_map(entity).collect();
    let made: std::collections::BTreeSet<_> = made.iter().map(|e| e.1).collect();
    // Without these there would be nothing of them to validate.
    for kind in [
        "IFCAIRTERMINAL",
        "IFCBEAM",
        "IFCBUILDINGELEMENTPROXY",
        "IFCCABLECARRIERSEGMENT",
        "IFCCOLUMN",
        "IFCCOVERING",
        "IFCDISCRETEACCESSORY",
        "IFCDISTRIBUTIONSYSTEM",
        "IFCDOOR",
        "IFCDUCTSEGMENT",
        "IFCELECTRICDISTRIBUTIONBOARD",
        "IFCELEMENTASSEMBLY",
        "IFCFIRESUPPRESSIONTERMINAL",
        "IFCFOOTING",
        "IFCFURNITURE",
        "IFCGEOGRAPHICELEMENT",
        "IFCLIGHTFIXTURE",
        "IFCMEMBER",
        "IFCOPENINGELEMENT",
        "IFCOUTLET",
        "IFCPIPESEGMENT",
        "IFCRAILING",
        "IFCRAMP",
        "IFCREINFORCINGBAR",
        "IFCROOF",
        "IFCSANITARYTERMINAL",
        "IFCSLAB",
        "IFCSPACE",
        "IFCSTAIR",
        "IFCTANK",
        "IFCUNITARYEQUIPMENT",
        "IFCWALL",
        "IFCWINDOW",
    ] {
        assert!(made.contains(kind), "no {kind}");
    }
}

/// A bent bar, a wall that leans, a room with nothing round it, a fitting that widens upwards and
/// a note.
const ODD: &str = "ISO-10303-21;
HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;
DATA;
#1=IFCPROJECT('0kQjEKvCj50gtVfaj0aF01',$,'P',$,$,$,$,(#9),#2);
#2=IFCUNITASSIGNMENT((#3,#10));
#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#10=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);
#4=IFCCARTESIANPOINT((0.,0.,0.));
#5=IFCAXIS2PLACEMENT3D(#4,$,$);
#6=IFCLOCALPLACEMENT($,#5);
#7=IFCBUILDINGSTOREY('0kQjEKvCj50gtVfaj0aF02',$,'Ground',$,$,#6,$,$,.ELEMENT.,0.);
#9=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#5,$);
#20=IFCCARTESIANPOINTLIST3D(((0.,0.,500.),(1000.,0.,500.),(1070.7107,0.,529.2893),(1100.,0.,600.),(1100.,0.,900.)));
#21=IFCINDEXEDPOLYCURVE(#20,(IFCLINEINDEX((1,2)),IFCARCINDEX((2,3,4)),IFCLINEINDEX((4,5))),.F.);
#22=IFCSWEPTDISKSOLID(#21,10.,$,$,$);
#23=IFCSHAPEREPRESENTATION(#9,'Body','AdvancedSweptSolid',(#22));
#24=IFCPRODUCTDEFINITIONSHAPE($,$,(#23));
#25=IFCREINFORCINGBAR('0kQjEKvCj50gtVfaj0aF03',$,'Bar',$,$,#6,#24,$,$,20.,$,$,.MAIN.,$);
#26=IFCMATERIAL('Rebar',$,$);
#27=IFCRELASSOCIATESMATERIAL('0kQjEKvCj50gtVfaj0aF04',$,$,$,(#25),#26);
#30=IFCCARTESIANPOINT((2000.,3000.));
#31=IFCAXIS2PLACEMENT2D(#30,$);
#32=IFCRECTANGLEPROFILEDEF(.AREA.,$,#31,4000.,200.);
#33=IFCDIRECTION((0.,0.28,0.96));
#34=IFCEXTRUDEDAREASOLID(#32,#5,#33,3000.);
#35=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#34));
#36=IFCPRODUCTDEFINITIONSHAPE($,$,(#35));
#37=IFCWALL('0kQjEKvCj50gtVfaj0aF05',$,'Leaning',$,$,#6,#36,$,$);
#40=IFCCARTESIANPOINT((9000.,3000.));
#41=IFCAXIS2PLACEMENT2D(#40,$);
#42=IFCCIRCLEPROFILEDEF(.AREA.,$,#41,1500.);
#43=IFCDIRECTION((0.,0.,1.));
#44=IFCEXTRUDEDAREASOLID(#42,#5,#43,2500.);
#45=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#44));
#46=IFCPRODUCTDEFINITIONSHAPE($,$,(#45));
#47=IFCSPACE('0kQjEKvCj50gtVfaj0aF06',$,'1',$,$,#6,#46,'Round',.ELEMENT.,.INTERNAL.,$);
#48=IFCRELAGGREGATES('0kQjEKvCj50gtVfaj0aF07',$,$,$,#7,(#47));
#49=IFCANNOTATION('0kQjEKvCj50gtVfaj0aF08',$,'Note',$,$,#6,$);
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('0kQjEKvCj50gtVfaj0aF09',$,$,$,(#25,#37,#69),#7);
#60=IFCCARTESIANPOINTLIST3D(((-100.,-100.,0.),(100.,-100.,0.),(100.,100.,0.),(-100.,100.,0.),(-200.,-200.,300.),(200.,-200.,300.),(200.,200.,300.),(-200.,200.,300.)));
#61=IFCINDEXEDPOLYGONALFACE((4,3,2,1));
#62=IFCINDEXEDPOLYGONALFACE((5,6,7,8));
#63=IFCINDEXEDPOLYGONALFACE((1,2,6,5));
#64=IFCINDEXEDPOLYGONALFACE((2,3,7,6));
#65=IFCINDEXEDPOLYGONALFACE((3,4,8,7));
#66=IFCINDEXEDPOLYGONALFACE((4,1,5,8));
#67=IFCPOLYGONALFACESET(#60,.T.,(#61,#62,#63,#64,#65,#66),$);
#68=IFCSHAPEREPRESENTATION(#9,'Body','Tessellation',(#67));
#70=IFCPRODUCTDEFINITIONSHAPE($,$,(#68));
#69=IFCDUCTFITTING('0kQjEKvCj50gtVfaj0aF0A',$,'Wider on top',$,$,#6,#70,$,$);
ENDSEC;
END-ISO-10303-21;";

#[test]
fn odd_shapes_go_back_as_they_were_described() {
    let imported = read_ifc(ODD).unwrap();
    assert_eq!(
        imported.notes,
        [
            "only shapes, as no wall here has that shape: 1 wall",
            "left out: 1 annotation"
        ]
    );
    let mut doc = imported.doc;
    // As people see them.
    let model = BuildingModel::new(&doc);
    let volumes = model.components().values().map(|c| {
        let parts = c.prisms.iter().map(Prism::volume);
        parts.sum::<f64>()
    });
    let volumes: Vec<_> = volumes.collect();
    let pi = std::f64::consts::PI;
    let bar = pi * 100.0 * (1300.0 + 50.0 * pi);
    let wall = 4000.0 * 200.0 * 3000.0 * 0.96;
    // Round bars are drawn with twelve sides, which have a little less in them.
    let there = |v: f64| volumes.iter().any(|w| (w / v - 1.0).abs() < 0.05);
    let fitting = 300.0 / 3.0 * (200.0 * 200.0 + 400.0 * 400.0 + 200.0 * 400.0);
    assert!(there(bar) && there(wall) && there(fitting), "{volumes:?}");

    let kinds = |doc: &Document| {
        let text = write_ifc(doc, &BuildingModel::new(doc), "Odd", WHEN);
        let all: Vec<_> = text.lines().filter_map(entity).collect();
        let of = |kind: &str| -> Vec<Vec<String>> {
            let some = all.iter().filter(|e| e.1 == kind);
            some.map(|e| e.2.clone()).collect()
        };
        [
            "IFCSWEPTDISKSOLID",
            "IFCREINFORCINGBAR",
            "IFCCIRCLEPROFILEDEF",
            "IFCSPACE",
            "IFCWALL",
            "IFCMATERIAL",
        ]
        .map(of)
    };
    let [disks, bars, circles, rooms, walls, materials] = kinds(&doc);
    assert_eq!([disks.len(), circles.len()], [1, 1]);
    assert_eq!(bars[0][0], "'0kQjEKvCj50gtVfaj0aF03'");
    assert_eq!(bars[0][9..], ["20.", "$", "$", ".MAIN.", "$"]);
    assert_eq!(rooms[0][0], "'0kQjEKvCj50gtVfaj0aF06'");
    assert_eq!(walls[0][0], "'0kQjEKvCj50gtVfaj0aF05'");
    assert!(materials.iter().any(|m| m[0] == "'Rebar'"));

    // Once its shape is edited, the description is no longer of it.
    let ids = model.components().keys();
    let mut bars = ids.filter(|id| {
        doc.received(**id)
            .unwrap()
            .class
            .as_ref()
            .unwrap()
            .is("IFCREINFORCINGBAR")
    });
    let bar = *bars.next().unwrap();
    let family = doc.family_of(doc.type_of(bar).unwrap()).unwrap();
    let mut solids = doc.solids(family).unwrap().to_vec();
    solids[0].shape = SolidShape::Box {
        from: ["0", "0", "0"].map(String::from),
        to: ["500", "20", "20"].map(String::from),
    };
    let room = *BuildingModel::new(&doc).rooms().keys().next().unwrap();
    doc.transact("Edit", |t| {
        t.set_solids(family, solids)?;
        t.move_joined(&BTreeSet::from([room]), 500.0, 0.0)
    })
    .unwrap();
    let [disks, bars, circles, rooms, ..] = kinds(&doc);
    assert!(disks.is_empty() && circles.is_empty() && rooms.is_empty());
    // It is still the same bar, of the same kind.
    assert_eq!(bars[0][0], "'0kQjEKvCj50gtVfaj0aF03'");
}

fn made_of(doc: &Document, class: &str) -> ElementId {
    let model = BuildingModel::new(doc);
    let mut all = model.components().keys();
    let is_it = |id: &&ElementId| {
        let class_of = doc.received(**id).and_then(|r| r.class.as_ref());
        class_of.is_some_and(|c| c.is(class))
    };
    *all.find(is_it).unwrap()
}

#[test]
fn a_material_made_of_itself_is_no_material() {
    let text = ODD
        .replace(
            "#33=IFCDIRECTION((0.,0.28,0.96));",
            "#33=IFCDIRECTION((0.,0.,1.));",
        )
        .replace(
            "ENDSEC;\nEND-ISO",
            "#200=IFCMATERIALCONSTITUENTSET('Round',$,(#201));
#201=IFCMATERIALCONSTITUENT('Again',$,#200,$,$);
#202=IFCRELASSOCIATESMATERIAL('0kQjEKvCj50gtVfaj0aF0F',$,$,$,(#37),#200);
ENDSEC;\nEND-ISO",
        );
    let doc = read_ifc(&text).unwrap().doc;
    assert_eq!(BuildingModel::new(&doc).walls().len(), 1);
}

#[test]
fn a_shape_as_large_as_the_one_that_came_is_still_another() {
    let mut doc = read_ifc(ODD).unwrap().doc;
    let fitting = made_of(&doc, "IFCREINFORCINGBAR");
    let family = doc.family_of(doc.type_of(fitting).unwrap()).unwrap();
    let mut solids = doc.solids(family).unwrap().to_vec();
    let SolidShape::Mesh(mesh) = &solids[0].shape else {
        panic!("{:?}", solids[0].shape);
    };
    // Turned end for end, so that its box and volume stay.
    let x = || mesh.points().iter().map(|p| p[0]);
    let ends = x().fold(f64::MAX, f64::min) + x().fold(f64::MIN, f64::max);
    let points = mesh.points().iter().map(|p| [ends - p[0], p[1], p[2]]);
    let mut faces = mesh.faces().to_vec();
    faces.iter_mut().flatten().for_each(|l| l.reverse());
    let turned = Mesh::new(points.collect(), faces).unwrap();
    solids[0].shape = SolidShape::Mesh(turned.into());
    // What was saved and opened is still the same.
    let same = Document::from_file(&doc.to_file()).unwrap();
    assert!(there_and_back(&same).0.contains("=IFCSWEPTDISKSOLID("));
    doc.transact("Edit", |t| t.set_solids(family, solids))
        .unwrap();
    assert!(!there_and_back(&doc).0.contains("=IFCSWEPTDISKSOLID("));
}

#[test]
fn a_part_given_the_colour_of_the_next_is_edited() {
    let colors = "#200=IFCCOLOURRGB($,1.,0.,0.);
#201=IFCCOLOURRGB($,0.,0.,1.);
#202=IFCSURFACESTYLESHADING(#200,0.);
#203=IFCSURFACESTYLESHADING(#201,0.);
#204=IFCSURFACESTYLE($,.BOTH.,(#202));
#205=IFCSURFACESTYLE($,.BOTH.,(#203));
#206=IFCSTYLEDITEM(#22,(#204),$);
#207=IFCSTYLEDITEM(#44,(#204),$);
#208=IFCSTYLEDITEM(#34,(#205),$);
ENDSEC;\nEND-ISO";
    let text = ODD
        .replace("'AdvancedSweptSolid',(#22)", "'SweptSolid',(#22,#44,#34)")
        .replace("ENDSEC;\nEND-ISO", colors);
    let mut doc = read_ifc(&text).unwrap().doc;
    assert!(there_and_back(&doc).0.contains("=IFCSWEPTDISKSOLID("));
    let bar = made_of(&doc, "IFCREINFORCINGBAR");
    let family = doc.family_of(doc.type_of(bar).unwrap()).unwrap();
    let mut solids = doc.solids(family).unwrap().to_vec();
    assert!(solids[0].color == solids[1].color && solids[1].color != solids[2].color);
    solids[1].color = solids[2].color;
    doc.transact("Paint", |t| t.set_solids(family, solids))
        .unwrap();
    assert!(!there_and_back(&doc).0.contains("=IFCSWEPTDISKSOLID("));
}

#[test]
fn a_block_that_differs_from_its_type_is_edited() {
    let mut doc = read_ifc(ODD).unwrap().doc;
    let bar = made_of(&doc, "IFCREINFORCINGBAR");
    let family = doc.family_of(doc.type_of(bar).unwrap()).unwrap();
    let mut solids = doc.solids(family).unwrap().to_vec();
    solids[0].visible = "Shown".into();
    let shown = doc.transact("Shown", |t| {
        let shown = NewParameter::new("Shown", DataType::YesNo, ParameterScope::Instance);
        let shown = t.add_family_parameter(family, shown, Value::YesNo(true))?;
        t.set_solids(family, solids)?;
        Ok(shown)
    });
    assert!(there_and_back(&doc).0.contains("=IFCSWEPTDISKSOLID("));
    doc.transact("Hide", |t| {
        t.set_parameter(bar, shown.unwrap(), Value::YesNo(false))
    })
    .unwrap();
    assert!(
        !write_ifc(&doc, &BuildingModel::new(&doc), "Odd", WHEN).contains("=IFCSWEPTDISKSOLID(")
    );
}

#[test]
fn a_curve_of_no_real_degree_is_left_out() {
    let text = ODD.replace("(#21,10.,", "(#200,10.,").replace(
        "ENDSEC;\nEND-ISO",
        "#200=IFCBSPLINECURVEWITHKNOTS(1.E100,(#4,#4),.UNSPECIFIED.,.F.,.F.,(2,2),(0.,1.),.UNSPECIFIED.);
ENDSEC;\nEND-ISO",
    );
    assert!(read_ifc(&text).is_ok());
}

#[test]
fn a_place_that_cannot_be_is_said_to_be_lost() {
    let text = ODD.replace(
        "ENDSEC;\nEND-ISO",
        "#200=IFCSITE('0kQjEKvCj50gtVfaj0aF0G',$,'Site',$,$,#6,$,$,.ELEMENT.,(95,0,0),(0,0,0),0.,$,$);
ENDSEC;\nEND-ISO",
    );
    let lost = read_ifc(&text)
        .unwrap()
        .doc
        .project()
        .received
        .unwrap()
        .lost;
    let is_said = |l: &String| l.starts_with("where it is in the world was left out");
    assert!(lost.iter().any(is_said), "{lost:?}");
}

#[test]
fn a_room_made_higher_is_not_as_it_came() {
    let mut doc = read_ifc(ODD).unwrap().doc;
    let model = BuildingModel::new(&doc);
    assert_eq!(left_out(&doc, &model), None);
    let room = *model.rooms().keys().next().unwrap();
    doc.transact("Raise", |t| {
        t.set_parameter(room, BuiltIn::BaseOffset, Value::Length(500.0))
    })
    .unwrap();
    assert!(!there_and_back(&doc).0.contains("=IFCSPACE("));
    let said = left_out(&doc, &BuildingModel::new(&doc)).unwrap();
    assert!(said.ends_with(": 1 Round"), "{said}");
}

#[test]
fn bars_round_a_circle_are_closed_or_go_as_far_as_they_say() {
    let volume = |limits: &str| {
        let text = ODD
            .replace("(#21,10.,$,$,$)", &format!("(#200,10.,$,{limits})"))
            .replace(
                "ENDSEC;\nEND-ISO",
                "#200=IFCCIRCLE(#5,1000.);\nENDSEC;\nEND-ISO",
            );
        let doc = read_ifc(&text).unwrap().doc;
        let bar = made_of(&doc, "IFCREINFORCINGBAR");
        let model = BuildingModel::new(&doc);
        let parts = &model.components()[&bar].prisms;
        let faces = parts[0].mesh.as_ref().unwrap().mesh.faces().len();
        (parts.iter().map(Prism::volume).sum::<f64>(), faces)
    };
    let pi = std::f64::consts::PI;
    let whole = pi * 100.0 * 2000.0 * pi;
    let ((all, faces), (quarter, _)) = (volume("$,$"), volume("0.,1.5707963"));
    assert!((all / whole - 1.0).abs() < 0.05, "{all}");
    assert_eq!(faces % 12, 0, "it has ends");
    assert!((quarter / whole - 0.25).abs() < 0.02, "{quarter}");
}

#[test]
fn shapes_too_large_to_describe_are_kept_as_they_look() {
    // Two to the power of 25, if it were all kept.
    let mut wide = String::from("#200=IFCBOOLEANRESULT(.INTERSECTION.,#44,#44);\n");
    for i in 201..225 {
        let last = i - 1;
        wide += &format!("#{i}=IFCBOOLEANRESULT(.INTERSECTION.,#{last},#{last});\n");
    }
    wide += "#225=IFCBOOLEANRESULT(.INTERSECTION.,#22,#224);\nENDSEC;\nEND-ISO";
    let text = ODD
        .replace("'AdvancedSweptSolid',(#22)", "'CSG',(#225)")
        .replace("20.,$,$,.MAIN.,$", "20.,$,$,.MA-IN.,$")
        .replace("ENDSEC;\nEND-ISO", &wide);
    let doc = read_ifc(&text).unwrap().doc;
    // What is saved can be opened, and the bar is still there.
    let doc = Document::from_file(&doc.to_file()).unwrap();
    let out = there_and_back(&doc).0;
    assert!(out.contains("'0kQjEKvCj50gtVfaj0aF03'"));
    assert!(!out.contains("IFCBOOLEANRESULT"));
}

/// The same file with more in it, and what is in it on the storey.
fn odd_with(more: &str, there: &str) -> String {
    ODD.replace("(#25,#37,#69)", &format!("(#25,#37,#69,{there})"))
        .replace("ENDSEC;\nEND-ISO", &format!("{more}\nENDSEC;\nEND-ISO"))
}

#[test]
fn a_floor_with_its_end_cut_off_is_still_a_floor() {
    let text = odd_with(
        "#200=IFCEXTRUDEDAREASOLID(#32,#5,#43,300.);
#201=IFCCARTESIANPOINT((2000.,0.,0.));
#202=IFCDIRECTION((1.,0.,0.));
#203=IFCDIRECTION((0.,1.,0.));
#204=IFCAXIS2PLACEMENT3D(#201,#202,#203);
#205=IFCPLANE(#204);
#206=IFCHALFSPACESOLID(#205,.F.);
#207=IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#200,#206);
#208=IFCSHAPEREPRESENTATION(#9,'Body','Clipping',(#207));
#209=IFCPRODUCTDEFINITIONSHAPE($,$,(#208));
#210=IFCSLAB('0kQjEKvCj50gtVfaj0aF0B',$,'Floor',$,$,#6,#209,$,.FLOOR.);",
        "#210",
    );
    let doc = read_ifc(&text).unwrap().doc;
    let model = BuildingModel::new(&doc);
    let volumes: Vec<_> = model.slabs().values().map(|s| s.volume()).collect();
    assert!(
        volumes.len() == 1 && near(volumes[0], 2000.0 * 200.0 * 300.0),
        "{volumes:?}"
    );
}

#[test]
fn shapes_that_only_start_alike_are_told_apart() {
    let mut more = String::new();
    for i in 0..3 {
        let radius = 111 * (i + 1);
        more += &format!(
            "#20{i}=IFCCIRCLEPROFILEDEF(.AREA.,$,#41,{radius}.);
#21{i}=IFCEXTRUDEDAREASOLID(#20{i},#5,#43,500.);\n"
        );
    }
    for (i, other) in [(1, 1), (2, 2)] {
        more += &format!(
            "#22{i}=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#210,#21{other}));
#23{i}=IFCPRODUCTDEFINITIONSHAPE($,$,(#22{i}));
#24{i}=IFCDUCTFITTING('0kQjEKvCj50gtVfaj0aF1{i}',$,'Two',$,$,#6,#23{i},$,$);\n"
        );
    }
    let doc = read_ifc(&odd_with(&more, "#241,#242")).unwrap().doc;
    let out = there_and_back(&doc).0;
    for radius in [111, 222, 333] {
        let wanted = format!(",{radius}.)");
        let mut all = out.lines().filter(|l| l.contains("IFCCIRCLEPROFILEDEF"));
        assert!(all.any(|l| l.contains(&wanted)), "{radius}");
    }
}

#[test]
fn a_block_made_into_something_else_is_no_longer_what_it_came_as() {
    let mut doc = read_ifc(ODD).unwrap().doc;
    let bars = |doc: &Document| there_and_back(doc).0.matches("=IFCREINFORCINGBAR(").count();
    let is_bar = |doc: &Document, id| {
        let class = doc.received(id).and_then(|r| r.class.as_ref());
        class.is_some_and(|c| c.is("IFCREINFORCINGBAR"))
    };
    let model = BuildingModel::new(&doc);
    let bar = *model
        .components()
        .keys()
        .find(|id| is_bar(&doc, **id))
        .unwrap();
    let kind = doc.type_of(bar).unwrap();
    let family = doc.family_of(kind).unwrap();
    let solids = doc.solids(family).unwrap().to_vec();
    // Another type of the same family is still a bar.
    doc.transact("Type", |t| {
        let other = t.duplicate_type(kind, "Other")?;
        t.change_type(bar, other)
    })
    .unwrap();
    assert_eq!(bars(&doc), 1);
    let category = doc.category(bar).unwrap();
    doc.transact("Family", |t| {
        let family = t.load_family("Something else", category)?;
        t.set_solids(family, solids)?;
        let other = t.create_type(family, "Usual")?;
        t.change_type(bar, other)
    })
    .unwrap();
    assert_eq!(bars(&doc), 0);
}

#[test]
fn types_of_no_kind_in_particular_keep_their_data() {
    let text = odd_with(
        "#200=IFCFURNISHINGELEMENT('0kQjEKvCj50gtVfaj0aF0B',$,'Desk',$,$,#6,#70,$);
#201=IFCPROPERTYSINGLEVALUE('Maker',$,IFCLABEL('Someone'),$);
#202=IFCPROPERTYSET('0kQjEKvCj50gtVfaj0aF0C',$,'Theirs',$,(#201));
#203=IFCFURNISHINGELEMENTTYPE('0kQjEKvCj50gtVfaj0aF0D',$,'Desk type',$,$,(#202),$,$,$);
#204=IFCRELDEFINESBYTYPE('0kQjEKvCj50gtVfaj0aF0E',$,$,$,(#200),#203);",
        "#200",
    );
    let out = there_and_back(&read_ifc(&text).unwrap().doc).0;
    let mut types = out.lines().filter_map(entity);
    let kind = types.find(|e| e.1 == "IFCFURNISHINGELEMENTTYPE").unwrap();
    assert_eq!(kind.2.len(), 9);
    assert_eq!(kind.2[0], "'0kQjEKvCj50gtVfaj0aF0D'");
    assert!(out.contains("('Maker',$,IFCLABEL('Someone'),$)"));
}

#[test]
fn a_curve_that_asks_for_too_much_is_left_out() {
    let times = vec!["65536"; 40_000].join(",");
    let knots = vec!["0."; 40_000].join(",");
    let text = ODD
        .replace("IFCSWEPTDISKSOLID(#21,", "IFCSWEPTDISKSOLID(#200,")
        .replace(
            "ENDSEC;\nEND-ISO",
            &format!(
                "#200=IFCBSPLINECURVEWITHKNOTS(3,(#4,#4,#4,#4,#4),.UNSPECIFIED.,.F.,.F.,({times}),({knots}),.UNSPECIFIED.);
ENDSEC;\nEND-ISO"
            ),
        );
    assert!(read_ifc(&text).is_ok());
}

#[test]
fn only_what_a_block_really_is_goes_out() {
    let mut doc = read_ifc(ODD).unwrap().doc;
    let model = BuildingModel::new(&doc);
    let mut all = model.components().keys();
    let fitting = all.find(|id| {
        let class = doc.received(**id).and_then(|r| r.class.as_ref());
        class.is_some_and(|c| c.is("IFCDUCTFITTING"))
    });
    let family = doc
        .family_of(doc.type_of(*fitting.unwrap()).unwrap())
        .unwrap();
    let mut solids = doc.solids(family).unwrap().to_vec();
    let mut simple = solids[0].clone();
    simple.name = "Simple".into();
    simple.shape = SolidShape::Box {
        from: ["0", "0", "0"].map(String::from),
        to: ["777", "20", "20"].map(String::from),
    };
    simple.levels = Levels::new([DetailLevel::Coarse]);
    solids.push(simple);
    doc.transact("Edit", |t| t.set_solids(family, solids))
        .unwrap();
    assert!(!there_and_back(&doc).0.contains("777."));
}
