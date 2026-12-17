//! Rooms, and the walls and separators that bound them.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

struct Plan {
    p: Project,
    walls: Vec<ElementId>,
    model: BuildingModel,
}

/// 8 × 4 m to wall centrelines, 200 mm thick, divided at x = 3 m.
fn plan() -> Plan {
    let mut p = project();
    let walls = [
        (0.0, 0.0, 8000.0, 0.0),
        (8000.0, 0.0, 8000.0, 4000.0),
        (8000.0, 4000.0, 0.0, 4000.0),
        (0.0, 4000.0, 0.0, 0.0),
        (3000.0, 0.0, 3000.0, 4000.0),
    ];
    let walls = walls.map(|(a, b, c, d)| {
        let mut placement = p.placement(WallExtent::UpToLevel(p.l2));
        placement.line = line(a, b, c, d);
        p.wall(&placement)
    });
    let model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    Plan {
        p,
        walls: walls.to_vec(),
        model,
    }
}

const LEFT: f64 = 2800.0 * 3800.0;
const RIGHT: f64 = 4800.0 * 3800.0;

impl Plan {
    fn edit<T>(&mut self, edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> T {
        let made = self.p.doc.transact("Edit", edit).unwrap();
        self.follow();
        made
    }

    /// Updates the model, checking it against one made from nothing.
    fn follow(&mut self) {
        let changes = self.p.doc.take_changes();
        self.model.update(&self.p.doc, Some(&changes));
        assert_eq!(self.model.rooms(), BuildingModel::new(&self.p.doc).rooms());
    }

    fn room(&mut self, x: f64, y: f64) -> ElementId {
        let level = self.p.l1;
        self.edit(|t| t.create_room(level, Point2::new(x, y)))
    }

    fn area(&self, room: ElementId) -> f64 {
        self.model.rooms()[&room].area().round()
    }
}

#[test]
fn rooms_fill_to_the_faces_of_their_walls() {
    let mut h = plan();
    let (left, right) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    assert_eq!((h.area(left), h.area(right)), (LEFT, RIGHT));
    let p = &h.p;
    assert_eq!(p.value(left, BuiltIn::Perimeter), Value::Length(13_200.0));
    assert_eq!(p.value(left, BuiltIn::Volume), Value::Volume(LEFT * 2700.0));
    assert_eq!(p.value(right, BuiltIn::Number), Value::Text("2".into()));
    let l1 = h.p.l1;
    assert_eq!(
        h.model.regions_on(&h.p.doc, l1, None).len(),
        2,
        "not the insides of walls"
    );
}

#[test]
fn rooms_follow_their_walls() {
    let mut h = plan();
    let (left, right) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    let divider = BTreeSet::from([h.walls[4]]);
    h.edit(|t| t.move_joined(&divider, 500.0, 0.0));
    assert_eq!(
        (h.area(left), h.area(right)),
        (3300.0 * 3800.0, 4300.0 * 3800.0)
    );
    // Without the divider both are in one space, which the first keeps.
    let wall = h.walls[4];
    h.edit(|t| t.delete(wall));
    assert_eq!(h.area(left), 7800.0 * 3800.0);
    assert_eq!(h.model.rooms()[&right].space, RoomSpace::Taken);
    let outer = h.walls[1];
    h.edit(|t| t.delete(outer));
    assert_eq!(h.model.rooms()[&left].space, RoomSpace::Open);
    assert_eq!(h.p.value(left, BuiltIn::Area), Value::Area(0.0));
    h.p.doc.undo(3);
    h.follow();
    assert_eq!((h.area(left), h.area(right)), (LEFT, RIGHT));
}

#[test]
fn doors_do_not_open_a_room_but_unbounding_walls_do() {
    let mut h = plan();
    let left = h.room(1000.0, 1000.0);
    let (level, host) = (h.p.l1, h.walls[4]);
    h.edit(|t| {
        let family = t.load_family("Door", Category::Doors)?;
        let type_id = t.create_type(family, "A")?;
        t.place_opening(&OpeningPlacement {
            type_id,
            host,
            level,
            along: 2000.0,
            sill: 0.0,
            opens_out: false,
            hinge_far: false,
        })
    });
    assert_eq!(h.area(left), LEFT);
    h.edit(|t| t.set_parameter(host, BuiltIn::RoomBounding, Value::YesNo(false)));
    assert_eq!(h.area(left), 7800.0 * 3800.0);
}

#[test]
fn separators_bound_rooms_on_their_own_level() {
    let mut h = plan();
    let right = h.room(5000.0, 1000.0);
    let (l1, l2) = (h.p.l1, h.p.l2);
    let cut = line(6000.0, 0.0, 6000.0, 4000.0);
    h.edit(|t| t.create_separator(l2, cut));
    assert_eq!(h.area(right), RIGHT);
    let separator = h.edit(|t| t.create_separator(l1, cut));
    assert_eq!(h.area(right), 2900.0 * 3800.0);
    h.edit(|t| t.delete(separator));
    assert_eq!(h.area(right), RIGHT);
}

#[test]
fn columns_of_wall_are_taken_out() {
    let mut h = plan();
    let right = h.room(4000.0, 1000.0);
    let mut placement = h.p.placement(WallExtent::Up(2500.0));
    placement.line = line(5000.0, 2000.0, 6000.0, 2000.0);
    h.edit(|t| t.create_wall(&placement));
    assert_eq!(h.area(right), RIGHT - 1000.0 * 200.0);
}

#[test]
fn rooms_share_names_and_number_themselves() {
    let mut h = plan();
    let (a, b) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    for room in [a, b] {
        h.p.set(room, BuiltIn::Name, Value::Text("Bedroom".into()))
            .unwrap();
    }
    h.p.set(b, BuiltIn::Number, Value::Text("101".into()))
        .unwrap();
    h.follow();
    let c = h.room(5000.0, 9000.0);
    assert_eq!(h.model.rooms()[&c].number, "102");
    assert_eq!(h.model.rooms()[&c].space, RoomSpace::Open);
    assert!(
        h.p.set(a, BuiltIn::Name, Value::Text(String::new()))
            .is_err()
    );
    let up = Transform::translation(0.0, 100.0);
    let copy = h.edit(|t| t.copy(&BTreeSet::from([a]), &up))[0];
    assert_eq!(h.p.doc.name(copy), Ok("Bedroom"));
    assert_eq!(h.model.rooms()[&copy].number, "103");
    // Levels take their rooms with them.
    let l1 = h.p.l1;
    h.edit(|t| t.delete(l1));
    assert!(h.model.rooms().is_empty());
}

#[test]
fn areas_belong_to_schemes_and_ignore_walls() {
    let mut h = plan();
    let l1 = h.p.l1;
    let schemes = h.p.doc.area_schemes();
    let outline = h.model.footprint(&h.p.doc, l1);
    assert_eq!(outline.len(), 1);
    assert_eq!(outline[0].len(), 4, "{outline:?}");
    let view = h.edit(|t| t.create_area_plan(l1, schemes[0], &outline));
    let middle = Point2::new(5000.0, 2000.0);
    let area = h.edit(|t| t.create_space(l1, Some(schemes[0]), middle));
    let other = h.edit(|t| t.create_space(l1, Some(schemes[1]), middle));
    let room = h.room(5000.0, 1000.0);
    assert_eq!(h.area(area), 8200.0 * 4200.0);
    assert_eq!(
        (h.area(other), h.area(room)),
        (0.0, RIGHT),
        "each to its own"
    );
    assert_eq!(h.p.value(room, BuiltIn::Number), Value::Text("1".into()));
    assert_eq!(h.p.doc.category(area), Ok(Category::Areas));
    let cut = line(3000.0, -100.0, 3000.0, 4100.0);
    h.edit(|t| t.create_boundary(l1, Some(schemes[0]), cut));
    assert_eq!(h.area(area), 5100.0 * 4200.0);
    assert_eq!(h.area(room), RIGHT);

    let again =
        h.p.doc
            .transact("Again", |t| t.create_area_plan(l1, schemes[0], &[]));
    assert!(matches!(again, Err(Error::DuplicateName(_))));
    h.edit(|t| t.delete(l1));
    assert!(h.p.doc.view_kind(view).is_err());
}

#[test]
fn views_colour_rooms_by_what_they_have_in_common() {
    let mut h = plan();
    let (a, b) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    let view = h.p.doc.views()[0].0;
    assert!(h.p.doc.color_groups(view, &h.model).is_empty());
    let by = Some(BuiltIn::Department.into());
    h.edit(|t| t.set_view_color(view, by));
    let groups = |h: &Plan| h.p.doc.color_groups(view, &h.model);
    assert_eq!(groups(&h).len(), 1);
    h.p.set(b, BuiltIn::Department, Value::Text("Ward".into()))
        .unwrap();
    h.follow();
    let found: Vec<_> = groups(&h).into_iter().map(|(_, ids)| ids).collect();
    assert_eq!(found, [vec![a], vec![b]]);
}

#[test]
fn colour_schemes_give_each_value_its_own() {
    let mut h = plan();
    let (a, b) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    let view = h.p.doc.views()[0].0;
    let set = |h: &mut Plan, id, name: &str| {
        let value = Value::Text(name.into());
        h.p.set(id, BuiltIn::Department, value).unwrap();
        h.follow();
    };
    set(&mut h, a, "Ward");
    set(&mut h, b, "Stores");
    let mut scheme = ColorScheme {
        name: "Departments".into(),
        title: "Who has it".into(),
        areas: None,
        by: BuiltIn::Department.into(),
        ranges: false,
        rows: vec![],
    };
    h.p.doc.add_values(&mut scheme, &h.model);
    let says = |h: &Plan, s: &ColorScheme| -> Vec<String> {
        (0..s.rows.len()).map(|i| h.p.doc.row_says(s, i)).collect()
    };
    assert_eq!(says(&h, &scheme), ["Stores", "Ward"]);
    let red = Color::read_hex("#FF0000").unwrap();
    (scheme.rows[0].color, scheme.rows[0].hatch) = (red, Hatch::Diagonal);
    let id = h.edit(|t| {
        let id = t.add_color_scheme(scheme.clone())?;
        t.set_view_scheme(view, Some(id))?;
        Ok(id)
    });
    let key = |h: &Plan| {
        let rooms = h.model.rooms().values();
        h.p.doc.color_key(view, rooms, &h.model)
    };
    let found = key(&h);
    assert_eq!(found.title, "Who has it");
    let first = &found.fills[0];
    assert_eq!((first.says.as_str(), first.color), ("Stores", red));
    assert_eq!((first.hatch, &first.ids), (Hatch::Diagonal, &vec![b]));

    // One that is not listed has a colour all the same, until it is.
    set(&mut h, a, "Theatre");
    let found = key(&h);
    assert_eq!(
        (found.fills[1].says.as_str(), &found.fills[1].ids),
        ("Theatre", &vec![a])
    );
    let (uses, missing) = h.p.doc.scheme_uses(&scheme, &h.model);
    assert_eq!((uses, missing.len()), (vec![1, 0], 1));
    // One that is not shown has none, nor a place in the key.
    scheme.rows[0].hidden = true;
    h.edit(|t| t.set_color_scheme(id, scheme.clone()));
    assert_eq!(key(&h).fills.len(), 1);

    // No two alike, nor values of another kind.
    let mut twice = scheme.clone();
    twice.rows.push(twice.rows[1].clone());
    let made = h.p.doc.transact("No", |t| t.set_color_scheme(id, twice));
    assert!(
        made.unwrap_err()
            .to_string()
            .contains("Ward is there twice")
    );
    let mut odd = scheme.clone();
    odd.rows[1].value = Some(Value::Integer(2));
    assert!(
        h.p.doc
            .transact("No", |t| t.set_color_scheme(id, odd))
            .is_err()
    );
    let mut words = scheme.clone();
    (words.ranges, words.rows) = (true, vec![]);
    let made = h.p.doc.transact("No", |t| t.set_color_scheme(id, words));
    assert!(made.unwrap_err().to_string().contains("not a number"));

    // It is for rooms, until it is for areas, and then the plan has it no more.
    let areas = h.p.doc.area_schemes()[0];
    scheme.areas = Some(areas);
    scheme.by = BuiltIn::Name.into();
    h.edit(|t| t.set_color_scheme(id, scheme.clone()));
    assert_eq!(h.p.doc.view_scheme(view), None);
    let made =
        h.p.doc
            .transact("No", |t| t.set_view_scheme(view, Some(id)));
    assert!(made.is_err());
    let copy = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(copy.color_scheme(id).unwrap(), &scheme);
}

#[test]
fn colour_schemes_have_ranges() {
    let mut h = plan();
    let (a, b) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    let view = h.p.doc.views()[0].0;
    let mut scheme = ColorScheme {
        name: "Sizes".into(),
        title: String::new(),
        areas: None,
        by: BuiltIn::Area.into(),
        ranges: true,
        rows: vec![],
    };
    // From 10.64 to 18.24 m².
    h.p.doc.usual_ranges(&mut scheme, &h.model);
    let says: Vec<_> = (0..scheme.rows.len())
        .map(|i| h.p.doc.row_says(&scheme, i))
        .collect();
    let wanted = [
        "Less than 12 m²",
        "12 m² to 14 m²",
        "14 m² to 16 m²",
        "16 m² to 18 m²",
        "18 m² or more",
    ];
    assert_eq!(says, wanted);
    // Given in any order, and with one that is just where a room is.
    scheme.rows[0].value = Some(Value::Area(RIGHT));
    scheme.rows[1].value = None;
    let id = h.edit(|t| {
        let id = t.add_color_scheme(scheme)?;
        t.set_view_scheme(view, Some(id))?;
        Ok(id)
    });
    let key = h.p.doc.color_key(view, h.model.rooms().values(), &h.model);
    let found: Vec<_> = key
        .fills
        .iter()
        .map(|f| (f.says.as_str(), &f.ids))
        .collect();
    assert_eq!(
        found,
        [
            ("Less than 14 m²", &vec![a]),
            ("18.24 m² or more", &vec![b])
        ]
    );
    // Its key goes in a corner of the plan, the lower left being usual.
    assert_eq!(key.corner, KeyCorner::LowerLeft);
    h.edit(|t| t.set_key_corner(view, KeyCorner::UpperLeft));
    let key = h.p.doc.color_key(view, h.model.rooms().values(), &h.model);
    assert_eq!(key.corner, KeyCorner::UpperLeft);
    let level = h.p.doc.view_kind(view).unwrap().level();
    let ceiling = h.p.doc.view_of(ViewKind::CeilingPlan { level }).unwrap();
    let refused =
        h.p.doc
            .transact("Key", |t| t.set_key_corner(ceiling, KeyCorner::UpperLeft));
    assert!(refused.is_err(), "ceiling plans are not coloured");
    h.edit(|t| t.delete(id));
    assert_eq!(h.p.doc.view_scheme(view), None);
}

/// A slab over all of the plan, sloping up along x if it is given a rise.
fn over(h: &mut Plan, category: Category, at: f64, rise: f64) -> ElementId {
    let level = h.p.l1;
    h.edit(|t| {
        let corners = [
            (-500.0, -500.0),
            (8500.0, -500.0),
            (8500.0, 4500.0),
            (-500.0, 4500.0),
        ];
        let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
        let arrow = SlopeArrow {
            line: line(0.0, 0.0, 8000.0, 0.0),
            tail: 0.0,
            head: rise,
        };
        let boundary = Boundary {
            profile: (rise != 0.0).then(|| arrow.into()),
            ..vec![outline].into()
        };
        t.create_slab(t.types_in(category)[0], level, at, boundary)
    })
}

fn volume(h: &Plan, room: ElementId) -> f64 {
    let shape = &h.model.rooms()[&room];
    let found = h.p.value(room, BuiltIn::Volume);
    assert_eq!(found, Value::Volume(shape.volume()));
    shape.volume()
}

#[track_caller]
fn about(a: f64, b: f64) {
    assert!((a / b - 1.0).abs() < 1e-6, "{a} is not {b}");
}

#[test]
fn volumes_stop_at_what_is_over_a_room() {
    let mut h = plan();
    let (left, right) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    about(volume(&h, left), LEFT * 2700.0);
    // A platform is in the room, and a ceiling higher than its limit is no matter.
    over(&mut h, Category::Floors, 300.0, 0.0);
    over(&mut h, Category::Ceilings, 2800.0, 0.0);
    about(volume(&h, left), LEFT * 2700.0);
    let ceiling = over(&mut h, Category::Ceilings, 2400.0, 0.0);
    about(volume(&h, left), LEFT * 2400.0);
    assert_eq!(h.area(left), LEFT);

    // Only over part of it, and lower there.
    let half = h.edit(|t| {
        let corners = [
            (1000.0, 0.0),
            (2000.0, 0.0),
            (2000.0, 4000.0),
            (1000.0, 4000.0),
        ];
        let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
        let kind = t.types_in(Category::Ceilings)[0];
        t.create_slab(kind, t.levels()[0], 2000.0, vec![outline])
    });
    about(volume(&h, left), LEFT * 2400.0 - 1000.0 * 3800.0 * 400.0);
    h.edit(|t| t.delete(half));
    h.edit(|t| t.delete(ceiling));
    about(volume(&h, left), LEFT * 2700.0);

    // Under a roof that goes from 1000 over x = 0 to 4000 over x = 8000, which
    // is past the limit of 2700 from x = 4533.
    over(&mut h, Category::Roofs, 1000.0, 3000.0);
    let up = |x: f64| 1000.0 + x * 0.375;
    about(volume(&h, left), LEFT * up(1500.0));
    let reach: f64 = (2700.0 - 1000.0) / 0.375;
    let under = 3800.0 * (reach - 3100.0) * up((reach + 3100.0) / 2.0);
    about(
        volume(&h, right),
        under + 3800.0 * (7900.0 - reach) * 2700.0,
    );
    // Unless volumes are not wanted.
    let sums = RoomSums {
        areas_only: true,
        ..Default::default()
    };
    h.edit(|t| t.set_room_sums(sums));
    about(volume(&h, left), LEFT * 2700.0);
}

#[test]
fn areas_can_go_into_the_walls() {
    let mut h = plan();
    let room = h.room(1000.0, 1000.0);
    // 100 of brick outside, 80 of core and 20 of plaster inside.
    h.edit(|t| {
        let layer = |function, thickness| vec![Layer::new(function, thickness)];
        let structure = WallStructure::new(
            layer(LayerFunction::Finish, 100.0),
            layer(LayerFunction::Structure, 80.0),
            layer(LayerFunction::Finish, 20.0),
        )?;
        t.set_structure(t.default_wall_type(), structure)
    });
    let measured = |h: &mut Plan, edge| {
        h.edit(|t| {
            t.set_room_sums(RoomSums {
                edge,
                ..Default::default()
            })
        });
        about(volume(h, room), LEFT * 2700.0);
        h.area(room)
    };
    assert_eq!(measured(&mut h, RoomEdge::Centre), 3000.0 * 4000.0);
    assert_eq!(measured(&mut h, RoomEdge::Finish), LEFT);
    // Walls drawn this way round have their insides in the room or out of it.
    let shapes = h.model.walls();
    let depth = |wall: ElementId, plaster: f64, brick: f64| {
        let g = shapes[&wall].geometry;
        let away = |l: Line2| {
            let at = Point2::new(1500.0, 2000.0);
            Line2::new(l.nearest(at), at).length()
        };
        match away(g.interior_face) < away(g.exterior_face) {
            true => plaster,
            false => brick,
        }
    };
    let sides = |plaster: f64, brick: f64| {
        let of = |i: usize| depth(h.walls[i], plaster, brick);
        (2800.0 + of(3) + of(4)) * (3800.0 + of(0) + of(2))
    };
    let (core, centre) = (sides(20.0, 100.0), sides(60.0, 140.0));
    assert_eq!(measured(&mut h, RoomEdge::Core), core);
    assert_eq!(measured(&mut h, RoomEdge::CoreCentre), centre);
}

#[test]
fn area_schemes_come_and_go() {
    let mut h = plan();
    let first = h.p.doc.area_schemes()[0];
    let made = h.edit(|t| t.create_area_scheme("Lettable"));
    let level = h.p.l1;
    let area = h.edit(|t| {
        t.rename(made, "Let")?;
        let corners = [(0.0, 0.0), (5000.0, 0.0), (5000.0, 5000.0), (0.0, 5000.0)];
        let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
        t.create_area_plan(level, made, &[outline])?;
        t.create_space(level, Some(made), Point2::new(1000.0, 1000.0))
    });
    assert_eq!(h.area(area), 25e6);
    let doc = &mut h.p.doc;
    let again = doc.transact("Again", |t| t.create_area_scheme("Let"));
    assert!(again.is_err());
    assert!(doc.transact("Delete", |t| t.delete(first)).is_err());
    doc.transact("Delete", |t| t.delete(made)).unwrap();
    assert!(doc.area_schemes().len() == 2 && doc.category(area).is_err());
    let plans = doc.views().into_iter().map(|(_, kind)| kind);
    assert!(plans.filter_map(ViewKind::scheme).all(|s| s != made));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn sections_have_tags_of_the_rooms_that_they_go_through() {
    let mut h = plan();
    let (left, right) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    let cut = h.edit(|t| t.create_section(line(-1000.0, 2000.0, 9000.0, 2000.0), 1000.0));
    let side = Side::Section(cut);
    let rooms = h.p.doc.rooms_cut(side, &h.model);
    assert_eq!(rooms.len(), 2);
    // From face to face, measured along the section.
    let [a, b] = rooms.iter().find(|(id, _)| *id == left).unwrap().1[0];
    assert!((a.x - 1100.0).abs() < 1e-6 && (b.x - 3900.0).abs() < 1e-6);
    assert_eq!((a.y, b.y), (0.0, 2700.0));
    assert!(
        h.p.doc
            .rooms_cut(Side::Facing(Facing::South), &h.model)
            .is_empty()
    );

    let at = Point2::new(2000.0, 1500.0);
    h.edit(|t| {
        let (target, leader) = (left, true);
        t.create_draft_on(
            side,
            Draft::Tag {
                target,
                at,
                leader,
                turn: TagTurn::Horizontal,
                line: TagLine::default(),
                also: vec![],
            },
        )
    });
    let tag = |h: &Plan| {
        let mut all = h.p.doc.written_on(side, 100.0, &h.model).into_iter();
        all.find_map(|(_, a)| match a {
            Annotation::Tag { value, target, .. } => Some((value.unwrap(), target)),
            _ => None,
        })
    };
    let (value, target) = tag(&h).unwrap();
    assert_eq!(value, Value::Text("Room\n1\n10.6 m²".into()));
    assert!((target.x - 2500.0).abs() < 1e-6 && (target.y - 1350.0).abs() < 1e-6);
    // It follows the wall between them, and what the room is called.
    let wall = h.walls[4];
    h.edit(|t| {
        t.transform(&[wall].into(), &Transform::translation(1000.0, 0.0))?;
        t.set_parameter(left, BuiltIn::Name, Value::Text("Hall".into()))
    });
    let (value, target) = tag(&h).unwrap();
    assert_eq!(value, Value::Text("Hall\n1\n14.4 m²".into()));
    assert!((target.x - 3000.0).abs() < 1e-6);
    // A section along the wall goes through neither.
    let along = h.edit(|t| t.create_section(line(4000.0, 0.0, 4000.0, 4000.0), 500.0));
    assert!(h.p.doc.rooms_cut(Side::Section(along), &h.model).is_empty());
    h.edit(|t| t.delete(left));
    assert!(tag(&h).is_none());
    assert_eq!(h.p.doc.rooms_cut(side, &h.model)[0].0, right);
}

#[test]
fn rooms_go_up_to_another_level_and_follow_it() {
    let mut h = plan();
    let room = h.room(1000.0, 1000.0);
    let (l1, l2) = (h.p.l1, h.p.l2);
    let set = |b, v: Value| move |t: &mut Transaction<'_>| t.set_parameter(room, b, v);
    let top = |h: &Plan| h.model.rooms()[&room].top;
    let upper = |h: &Plan| h.p.value(room, BuiltIn::UpperLimit);
    let base = h.p.doc.elevation(l1).unwrap();
    assert_eq!(upper(&h), Value::Element(Some(l1)));
    let l3 = h.edit(|t| t.create_level(None, 6000.0));
    h.edit(set(BuiltIn::UpperLimit, Value::Element(Some(l3))));
    assert_eq!((top(&h), upper(&h)), (6000.0, Value::Element(Some(l3))));
    h.edit(set(BuiltIn::LimitOffset, Value::Length(-300.0)));
    assert_eq!(top(&h), 5700.0);
    assert_eq!(
        h.p.value(room, BuiltIn::Volume),
        Value::Volume(LEFT * 5700.0)
    );
    h.edit(|t| t.move_level(l3, 6500.0));
    assert_eq!(top(&h), 6200.0);
    // A floor on the way up is where it stops.
    let slab = h.edit(|t| {
        let kind = t.types_in(Category::Floors)[0];
        let at = |x, y| Point2::new(x, y);
        let outline = vec![at(0.0, 0.0), at(8e3, 0.0), at(8e3, 4e3), at(0.0, 4e3)];
        t.create_slab(kind, l2, 0.0, vec![outline])
    });
    let under = h.model.slabs()[&slab].bottom - base;
    assert_eq!(
        h.model.rooms()[&room].volume().round(),
        (LEFT * under).round()
    );
    h.edit(|t| t.delete(slab));
    // Not below its own floor.
    let low = set(BuiltIn::LimitOffset, Value::Length(-7000.0));
    assert!(h.p.doc.transact("Low", low).is_err());
    // It stays as tall as it was, with or without its level.
    h.edit(|t| t.delete(l3));
    assert_eq!((top(&h), upper(&h)), (6200.0, Value::Element(Some(l1))));
    h.edit(set(BuiltIn::UpperLimit, Value::Element(Some(l2))));
    let there = top(&h);
    h.edit(set(BuiltIn::UpperLimit, Value::Element(Some(l1))));
    assert_eq!(top(&h), there);
    Document::from_file(&h.p.doc.to_file()).unwrap();
}

#[test]
fn rooms_go_through_gaps_in_the_profile_of_a_wall() {
    let mut h = plan();
    let (left, right) = (h.room(1000.0, 1000.0), h.room(5000.0, 1000.0));
    let both = |h: &Plan| [left, right].map(|r| h.model.rooms()[&r].enclosure().is_some());
    let middle = h.walls[4];
    let shape = |points: &[(f64, f64)]| -> Boundary {
        let points = points.iter().map(|(x, y)| Point2::new(*x, *y));
        vec![points.collect::<Vec<_>>()].into()
    };
    // An arch from the floor up leaves only its piers, and so one space.
    let arch = [
        (0.0, 0.0),
        (1000.0, 0.0),
        (1000.0, 2000.0),
        (3000.0, 2000.0),
        (3000.0, 0.0),
        (4000.0, 0.0),
        (4000.0, 3000.0),
        (0.0, 3000.0),
    ];
    h.edit(|t| t.set_wall_profile(middle, Some(shape(&arch))));
    assert_eq!(both(&h), [true, false]);
    // 7.8 × 3.8 m, but for what is left of the wall on each side.
    let whole = 7800.0 * 3800.0;
    let area = h.area(left);
    assert!((area - (whole - 2.0 * 900.0 * 200.0)).abs() < 1.0, "{area}");
    // A notch in the top is over their heads, and they are two again.
    let notch = [
        (0.0, 0.0),
        (4000.0, 0.0),
        (4000.0, 3000.0),
        (3000.0, 3000.0),
        (3000.0, 2000.0),
        (1000.0, 2000.0),
        (1000.0, 3000.0),
        (0.0, 3000.0),
    ];
    h.edit(|t| t.set_wall_profile(middle, Some(shape(&notch))));
    assert_eq!(both(&h), [true, true]);
    assert_eq!((h.area(left), h.area(right)), (LEFT, RIGHT));
}

#[test]
fn rooms_in_a_loft_find_the_gables() {
    let mut h = plan();
    let gable = |t: &mut Transaction<'_>, wall| {
        let points = [
            (0.0, 0.0),
            (4000.0, 0.0),
            (4000.0, 5000.0),
            (2000.0, 6000.0),
            (0.0, 5000.0),
        ];
        let points = points.map(|(x, y)| Point2::new(x, y));
        t.set_wall_profile(wall, Some(vec![points.to_vec()].into()))
    };
    let (ends, l2) = ([h.walls[1], h.walls[3]], h.p.l2);
    h.edit(|t| ends.into_iter().try_for_each(|wall| gable(t, wall)));
    // Low walls along the eaves, on the floor above.
    for y in [0.0, 4000.0] {
        let mut low = h.p.placement(WallExtent::Up(1000.0));
        (low.line, low.level) = (line(0.0, y, 8000.0, y), l2);
        h.edit(|t| t.create_wall(&low));
    }
    let loft = h.edit(|t| t.create_room(l2, Point2::new(5000.0, 2000.0)));
    assert!(h.model.rooms()[&loft].enclosure().is_some());
    assert!(h.area(loft) > 7500.0 * 3700.0, "{}", h.area(loft));
}

#[test]
fn rooms_that_go_up_past_a_floor_are_on_the_plans_above() {
    let mut h = plan();
    let l2 = h.p.l2;
    let up = h.p.doc.elevation(l2).unwrap();
    // The walls of the hall go on up, with another room beside its upper part.
    let walls = h.walls.clone();
    h.edit(|t| {
        let l3 = t.create_level(None, 2.0 * up)?;
        let mut walls = walls.iter();
        walls
            .try_for_each(|w| t.set_parameter(*w, BuiltIn::TopConstraint, Value::Element(Some(l3))))
    });
    let room = h.room(5000.0, 1000.0);
    let shown = |h: &Plan| h.model.rooms_shown(l2, None, up + 1200.0);
    assert!(shown(&h).is_empty());
    assert_eq!(h.model.free_regions(&h.p.doc, l2, None).len(), 2);
    h.edit(|t| t.set_parameter(room, BuiltIn::UpperLimit, Value::Element(Some(l2))));
    assert!(shown(&h).is_empty());
    h.edit(|t| t.set_parameter(room, BuiltIn::LimitOffset, Value::Length(2500.0)));
    let [seen] = &shown(&h)[..] else { panic!() };
    assert_eq!((seen.id, seen.area()), (room, RIGHT));
    assert_eq!(seen.enclosure(), h.model.rooms()[&room].enclosure());
    // That space is not for another room, and nor is it an area.
    assert_eq!(h.model.free_regions(&h.p.doc, l2, None).len(), 1);
    // A gallery over the part with its name leaves the rest of it open.
    h.edit(|t| {
        let kind = t.types_in(Category::Floors)[0];
        let at = |x, y| Point2::new(x, y);
        let outline = vec![at(3e3, 0.0), at(5.5e3, 0.0), at(5.5e3, 4e3), at(3e3, 4e3)];
        t.create_slab(kind, l2, 0.0, vec![outline])
    });
    let [seen] = &shown(&h)[..] else { panic!() };
    assert_eq!(seen.area(), RIGHT);
    let open = seen.enclosure().unwrap();
    assert!(
        (open.area() - 2400.0 * 3800.0).abs() < 1.0,
        "{}",
        open.area()
    );
    assert!(open.contains(seen.position));
    // So there can be a room on the gallery.
    assert_eq!(h.model.free_regions(&h.p.doc, l2, None).len(), 2);
}

#[test]
fn boundaries_of_areas_follow_their_walls() {
    let mut h = plan();
    let l1 = h.p.l1;
    let scheme = h.p.doc.area_schemes()[0];
    let outline = h.model.footprint(&h.p.doc, l1);
    h.edit(|t| t.create_area_plan(l1, scheme, &outline));
    // One across, along the middle of the wall between the rooms.
    let cut = h.edit(|t| t.create_boundary(l1, Some(scheme), line(3000.0, -100.0, 3000.0, 4100.0)));
    assert!(h.p.doc.separator_walls(cut).contains(&h.walls[4]));
    let area = h.edit(|t| t.create_space(l1, Some(scheme), Point2::new(6000.0, 2000.0)));
    assert_eq!(h.area(area), 5100.0 * 4200.0);
    let slide = |h: &mut Plan, wall: usize, dx: f64, dy: f64| {
        let ids = BTreeSet::from([h.walls[wall]]);
        h.edit(|t| t.move_joined(&ids, dx, dy));
    };
    slide(&mut h, 4, -500.0, 0.0);
    assert_eq!(h.area(area), 5600.0 * 4200.0);
    // An outer wall takes its own boundary, and those that end on it.
    slide(&mut h, 2, 0.0, 800.0);
    assert_eq!(h.area(area), 5600.0 * 5000.0);
    slide(&mut h, 1, 250.0, 0.0);
    assert_eq!(h.area(area), 5850.0 * 5000.0);
    h.p.doc.undo(3);
    h.follow();
    assert_eq!(h.area(area), 5100.0 * 4200.0);
    h.p.doc.redo(3);
    h.follow();
    // Files keep which walls they follow.
    h.p.doc = Document::from_file(&h.p.doc.to_file()).unwrap();
    h.model = BuildingModel::new(&h.p.doc);
    slide(&mut h, 4, 500.0, 0.0);
    assert_eq!(h.area(area), 5350.0 * 5000.0);

    // One that is pinned stays, as does one whose wall has gone.
    h.edit(|t| t.set_pinned(&BTreeSet::from([cut]), true));
    slide(&mut h, 4, 500.0, 0.0);
    assert_eq!(h.area(area), 5350.0 * 5000.0);
    h.edit(|t| t.set_pinned(&BTreeSet::from([cut]), false));
    let wall = h.walls[4];
    h.edit(|t| t.delete(wall));
    assert!(!h.p.doc.separator_walls(cut).contains(&wall));
    assert!(Document::from_file(&h.p.doc.to_file()).is_ok());
}

#[test]
fn room_lines_reach_the_walls_that_they_end_on() {
    let mut h = plan();
    let l1 = h.p.l1;
    // From the face of one wall to that of another.
    let cut = h.edit(|t| t.create_separator(l1, line(5000.0, 100.0, 5000.0, 3900.0)));
    let room = h.room(7000.0, 1000.0);
    assert_eq!(h.area(room), 2900.0 * 3800.0);
    assert_eq!(h.p.doc.separator_walls(cut).len(), 2);
    let top = BTreeSet::from([h.walls[2]]);
    h.edit(|t| t.move_joined(&top, 0.0, 1000.0));
    // It would leak round the end otherwise, into the other side.
    assert_eq!(h.area(room), 2900.0 * 4800.0);
    // A wall that only gets thicker pushes nothing about, and all still meet.
    h.edit(|t| t.move_joined(&top, 0.0, -2000.0));
    assert_eq!(h.area(room), 2900.0 * 2800.0);
    // Moved by hand, it follows what it is at then.
    let one = BTreeSet::from([cut]);
    h.edit(|t| t.transform(&one, &Transform::translation(500.0, 0.0)));
    h.edit(|t| t.move_joined(&top, 0.0, 1000.0));
    assert_eq!(h.area(room), 2400.0 * 3800.0);
    h.edit(|t| t.transform(&one, &Transform::translation(20_000.0, 0.0)));
    assert!(h.p.doc.separator_walls(cut).is_empty());
}
