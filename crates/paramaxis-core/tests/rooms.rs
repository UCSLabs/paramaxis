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
