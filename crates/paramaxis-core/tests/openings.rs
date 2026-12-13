//! Doors and windows set into walls.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

struct House {
    p: Project,
    /// 5 m long and 3 m high, along the x axis.
    wall: ElementId,
    /// 1000 × 2000 mm.
    door: ElementId,
    /// 1200 × 1000 mm.
    window: ElementId,
}

fn house() -> House {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(3000.0)));
    let (door, window) = p
        .doc
        .transact("Families", |t| {
            let size = |t: &mut Transaction<'_>, id, w, h| {
                t.set_parameter(id, BuiltIn::Width, Value::Length(w))?;
                t.set_parameter(id, BuiltIn::Height, Value::Length(h))
            };
            let doors = t.load_family("Door", Category::Doors)?;
            let door = t.create_type(doors, "1000")?;
            size(t, door, 1000.0, 2000.0)?;
            let windows = t.load_family("Window", Category::Windows)?;
            let window = t.create_type(windows, "1200")?;
            size(t, window, 1200.0, 1000.0)?;
            Ok((door, window))
        })
        .unwrap();
    House {
        p,
        wall,
        door,
        window,
    }
}

impl House {
    fn placement(&self, type_id: ElementId, along: f64, sill: f64) -> OpeningPlacement {
        OpeningPlacement {
            type_id,
            host: self.wall,
            level: self.p.l1,
            along,
            sill,
            opens_out: false,
            hinge_far: false,
        }
    }

    fn try_place(&mut self, type_id: ElementId, along: f64, sill: f64) -> Result<ElementId> {
        let placement = self.placement(type_id, along, sill);
        self.p
            .doc
            .transact("Place", |t| t.place_opening(&placement))
    }

    fn place(&mut self, type_id: ElementId, along: f64, sill: f64) -> ElementId {
        self.try_place(type_id, along, sill).unwrap()
    }

    fn shape(&self, wall: ElementId) -> WallShape {
        let one = self.p.doc.wall_shape(wall).unwrap();
        assert_eq!(self.p.doc.wall_shapes()[&wall], one);
        one
    }

    /// Where an opening is in the model, as its two ends' x coordinates.
    fn span(&self, opening: ElementId) -> (f64, f64) {
        let host = self.p.doc.host_of(opening).unwrap();
        let shape = self.shape(host);
        let o = shape.openings().iter().find(|o| o.id == opening).unwrap();
        (shape.across(o.from)[0].x, shape.across(o.to)[0].x)
    }
}

#[test]
fn openings_reduce_area_and_volume() {
    let mut h = house();
    h.place(h.door, 1000.0, 0.0);
    h.place(h.window, 3500.0, 900.0);
    let area = 5000.0 * 3000.0 - 1000.0 * 2000.0 - 1200.0 * 1000.0;
    let close = |a: Value, b: f64| match a {
        Value::Area(v) | Value::Volume(v) => assert!((v - b).abs() < 1.0, "{v} {b}"),
        other => panic!("{other:?}"),
    };
    close(h.p.value(h.wall, BuiltIn::Area), area);
    close(h.p.value(h.wall, BuiltIn::Volume), area * 200.0);
}

#[test]
fn the_wall_divides_around_its_openings() {
    let mut h = house();
    h.place(h.door, 1000.0, 0.0);
    h.place(h.window, 3500.0, 900.0);
    let pieces = h.shape(h.wall).pieces();
    let solid: Vec<_> = pieces.iter().map(|p| p.solid.clone()).collect();
    assert_eq!(
        solid,
        [
            vec![(0.0, 3000.0)],
            vec![(2000.0, 3000.0)],
            vec![(0.0, 3000.0)],
            vec![(0.0, 900.0), (1900.0, 3000.0)],
            vec![(0.0, 3000.0)],
        ]
    );
    // Cut at 500 mm it is split by the door alone, and at 1200 mm by both.
    let shape = h.shape(h.wall);
    let counts = [500.0, 1200.0, 2500.0].map(|z| shape.outlines_at(z).len());
    assert_eq!(counts, [2, 3, 1]);
    assert_eq!(shape.outlines_at(2500.0), [shape.outline()]);
    assert_eq!(
        shape.outlines_at(500.0)[0],
        [(0.0, 100.0), (500.0, 100.0), (500.0, -100.0), (0.0, -100.0)]
            .map(|(x, y)| Point2::new(x, y))
    );
}

#[test]
fn overlapping_openings_make_one_hole() {
    let mut h = house();
    h.place(h.door, 1000.0, 0.0);
    h.place(h.door, 1400.0, 0.0);
    let shape = h.shape(h.wall);
    assert!((shape.area() - (15_000_000.0 - 1400.0 * 2000.0)).abs() < 1.0);
}

#[test]
fn openings_must_fit_their_wall() {
    let mut h = house();
    let before = h.p.doc.clone();
    let (door, window) = (h.door, h.window);
    for (kind, along, sill) in [
        (door, 400.0, 0.0),
        (door, 4600.0, 0.0),
        (window, 2000.0, 3000.0),
    ] {
        let refused = h.try_place(kind, along, sill);
        assert!(
            matches!(refused, Err(Error::Unsatisfiable { .. })),
            "{along} {sill}"
        );
    }
    assert!(
        h.try_place(h.p.doc.default_wall_type(), 2000.0, 0.0)
            .is_err()
    );
    assert!(h.p.doc.same_contents(&before));

    // Nor can the wall be taken from around them.
    let placed = h.place(door, 4000.0, 0.0);
    let wall = h.wall;
    let shrink = line(0.0, 0.0, 4200.0, 0.0);
    let result =
        h.p.doc
            .transact("Shrink", |t| t.set_wall_line(wall, shrink));
    assert!(matches!(result, Err(Error::Unsatisfiable { elements, .. }) if elements == [placed]));
    let wider = h.p.set(door, BuiltIn::Width, Value::Length(2200.0));
    assert!(matches!(wider, Err(Error::Unsatisfiable { .. })));
}

#[test]
fn sill_and_head_heights_move_together() {
    let mut h = house();
    let window = h.place(h.window, 2000.0, 900.0);
    let p = &mut h.p;
    assert_eq!(p.value(window, BuiltIn::HeadHeight), Value::Length(1900.0));
    p.set(window, BuiltIn::HeadHeight, Value::Length(2100.0))
        .unwrap();
    assert_eq!(p.value(window, BuiltIn::SillHeight), Value::Length(1100.0));
    // A taller type keeps the sill.
    p.set(h.window, BuiltIn::Height, Value::Length(1300.0))
        .unwrap();
    assert_eq!(p.value(window, BuiltIn::HeadHeight), Value::Length(2400.0));
    let l1 = p.l1;
    p.doc
        .transact("Level", |t| t.move_level(l1, 100.0))
        .unwrap();
    assert_eq!(p.doc.elevation(window), Ok(1200.0));
    for bad in [0.0, -5.0, f64::NAN] {
        assert!(p.set(h.window, BuiltIn::Width, Value::Length(bad)).is_err());
    }
}

#[test]
fn openings_stay_put_when_their_wall_grows() {
    let mut h = house();
    let door = h.place(h.door, 1000.0, 0.0);
    assert_eq!(h.span(door), (500.0, 1500.0));
    let wall = h.wall;
    for (x1, x2) in [(-2000.0, 5000.0), (300.0, 9000.0)] {
        h.p.doc
            .transact("Stretch", |t| t.set_wall_line(wall, line(x1, 0.0, x2, 0.0)))
            .unwrap();
        assert_eq!(h.span(door), (500.0, 1500.0));
    }
    // Moved elsewhere, the door goes too.
    let up = Transform::translation(1000.0, 4000.0);
    h.p.doc
        .transact("Move", |t| t.transform(&BTreeSet::from([wall, door]), &up))
        .unwrap();
    assert_eq!(h.span(door), (1500.0, 2500.0));
}

#[test]
fn moving_an_opening_slides_it_along_its_wall() {
    let mut h = house();
    let door = h.place(h.door, 1000.0, 0.0);
    let shift = Transform::translation(700.0, 5000.0);
    let ids = BTreeSet::from([door]);
    h.p.doc
        .transact("Move", |t| t.transform(&ids, &shift))
        .unwrap();
    assert_eq!(h.span(door), (1200.0, 2200.0));
    let copy = h.p.doc.transact("Copy", |t| t.copy(&ids, &shift)).unwrap();
    assert_eq!(h.span(copy[0]), (1900.0, 2900.0));
    let mirror = Transform::mirror(line(2500.0, 0.0, 2500.0, 1.0)).unwrap();
    h.p.doc
        .transact("Mirror", |t| t.transform(&ids, &mirror))
        .unwrap();
    assert_eq!(h.span(door), (2800.0, 3800.0));
    assert!(
        h.shape(h.wall)
            .openings()
            .iter()
            .any(|o| o.id == door && o.hinge_far)
    );
}

#[test]
fn copied_and_split_walls_keep_their_openings() {
    let mut h = house();
    let door = h.place(h.door, 1000.0, 0.0);
    let window = h.place(h.window, 3500.0, 900.0);
    h.p.set(door, BuiltIn::Mark, Value::Text("D1".into()))
        .unwrap();
    let up = Transform::translation(0.0, 4000.0);
    // Choosing the door as well must not copy it twice.
    let both = BTreeSet::from([h.wall, door]);
    let copies = h.p.doc.transact("Copy", |t| t.copy(&both, &up)).unwrap();
    assert_eq!(copies.len(), 3);
    assert_eq!(h.shape(copies[0]).openings().len(), 2);
    assert_eq!(
        h.p.value(copies[1], BuiltIn::Mark),
        Value::Text(String::new())
    );

    let wall = h.wall;
    let mut split = |x| {
        let at = Point2::new(x, 0.0);
        h.p.doc.transact("Split", |t| t.split_wall(wall, at))
    };
    assert!(split(1100.0).is_err(), "through the door");
    let rest = split(2000.0).unwrap();
    assert_eq!(h.p.doc.host_of(window), Ok(rest));
    assert_eq!(h.span(window), (2900.0, 4100.0));
    assert_eq!(h.span(door), (500.0, 1500.0));
}

#[test]
fn deleting_a_wall_or_level_takes_its_openings() {
    let mut h = house();
    let door = h.place(h.door, 1000.0, 0.0);
    let impact = h.p.doc.deletion_impact(h.wall).unwrap();
    assert_eq!(impact.deleted, [h.wall, door]);
    let impact = h.p.doc.deletion_impact(door).unwrap();
    assert_eq!(impact.deleted, [door]);
}

#[test]
fn doors_flip_and_only_stand_in_walls() {
    let mut h = house();
    let door = h.place(h.door, 1000.0, 0.0);
    h.p.doc
        .transact("Flip", |t| {
            t.flip_facing(door)?;
            t.flip_hand(door)
        })
        .unwrap();
    let opening = h.shape(h.wall).openings()[0];
    assert!(opening.opens_out && opening.hinge_far);
    let (kind, l1) = (h.door, h.p.l1);
    let loose = h.p.doc.transact("Loose", |t| {
        t.place_component(kind, l1, 0.0, Point2::new(0.0, 0.0))
    });
    assert!(loose.is_err());
}

#[test]
fn single_layer_wall_types_take_a_width() {
    let mut h = house();
    let ty = h.p.doc.default_wall_type();
    h.p.set(ty, BuiltIn::Width, Value::Length(150.0)).unwrap();
    assert_eq!(h.shape(h.wall).geometry.width, 150.0);
    assert!(h.p.set(ty, BuiltIn::Width, Value::Length(0.0)).is_err());
    h.p.doc
        .transact("Layers", |t| {
            let finish = Layer::new(LayerFunction::Finish, 10.0);
            let core = Layer::new(LayerFunction::Structure, 100.0);
            t.set_structure(ty, WallStructure::new(vec![finish], vec![core], vec![])?)
        })
        .unwrap();
    assert!(h.p.doc.parameter(ty, BuiltIn::Width).unwrap().read_only);
}

#[test]
fn files_keep_openings() {
    let mut h = house();
    h.place(h.door, 1000.0, 0.0);
    h.place(h.window, 3500.0, 900.0);
    let text = h.p.doc.to_file();
    let opened = Document::from_file(&text).unwrap();
    assert!(opened.same_contents(&h.p.doc));
    let wall = h.wall;
    for (from, to) in [
        (format!("\"host\":{wall}"), "\"host\":1".to_string()),
        ("\"along\":1000.0".into(), "\"along\":9000.0".into()),
        (
            ",\"size\":{\"width\":1000.0,\"height\":2000.0}".into(),
            String::new(),
        ),
    ] {
        assert!(text.contains(&from), "{from}");
        let damaged = text.replacen(&from, &to, 1);
        assert!(matches!(
            Document::from_file(&damaged),
            Err(Error::BadFile(_))
        ));
    }
}

#[test]
fn plain_openings_have_their_own_size() {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(3000.0)));
    let l1 = p.l1;
    let length = p.doc.wall_geometry(wall).unwrap().length();
    let solid = p.doc.wall_shape(wall).unwrap().area();
    let hole = p
        .doc
        .transact("Hole", |t| {
            t.create_wall_opening(wall, l1, length / 2.0, 0.0, [800.0, 2000.0])
        })
        .unwrap();
    assert_eq!(p.doc.category(hole), Ok(Category::WallOpenings));
    assert_eq!(
        p.doc.wall_shape(wall).unwrap().area(),
        solid - 800.0 * 2000.0
    );
    assert_eq!(p.doc.wall_shape(wall).unwrap().openings()[0].design, None);
    p.set(hole, BuiltIn::OpeningWidth, Value::Length(1000.0))
        .unwrap();
    p.set(hole, BuiltIn::OpeningHeight, Value::Length(1000.0))
        .unwrap();
    p.set(hole, BuiltIn::HeadHeight, Value::Length(2500.0))
        .unwrap();
    assert_eq!(p.value(hole, BuiltIn::SillHeight), Value::Length(1500.0));
    assert_eq!(p.doc.wall_shape(wall).unwrap().area(), solid - 1e6);
    assert!(
        p.set(hole, BuiltIn::OpeningWidth, Value::Length(length * 2.0))
            .is_err()
    );
    assert!(
        p.set(hole, BuiltIn::OpeningWidth, Value::Length(0.0))
            .is_err()
    );
    p.doc.transact("Delete", |t| t.delete(wall)).unwrap();
    assert!(p.doc.category(hole).is_err());
}

#[test]
fn families_say_what_they_look_like() {
    let mut p = project();
    let load = |t: &mut Transaction<'_>| {
        Ok([
            t.load_design("Pair", Design::DoubleDoor)?,
            t.load_family("Plain", Category::Windows)?,
        ])
    };
    let [pair, plain] = p.doc.transact("Load", load).unwrap();
    assert_eq!(p.doc.category(pair), Ok(Category::Doors));
    assert_eq!(p.doc.design_of(pair), Some(Design::DoubleDoor));
    assert_eq!(p.doc.design_of(plain), Some(Design::FixedWindow));
    assert_eq!(p.doc.design_of(p.doc.wall_family()), None);
}

#[test]
fn a_door_where_walls_cross_keeps_its_wall_whole() {
    let mut h = house();
    let length = h.shape(h.wall).geometry.length();
    let g = h.shape(h.wall).geometry.location_line;
    let middle = g.at(length / 2.0);
    let (dx, dy) = (
        (g.end.x - g.start.x) / length,
        (g.end.y - g.start.y) / length,
    );
    let mut placement = h.p.placement(WallExtent::Up(9000.0));
    placement.line = line(
        middle.x - dy * 2000.0,
        middle.y + dx * 2000.0,
        middle.x + dy * 2000.0,
        middle.y - dx * 2000.0,
    );
    h.p.wall(&placement);
    assert!(h.shape(h.wall).is_crossed());
    let door = h.place(h.door, length / 2.0, 0.0);
    assert!(!h.shape(h.wall).is_crossed());
    h.p.doc.transact("Delete", |t| t.delete(door)).unwrap();
    assert!(h.shape(h.wall).is_crossed());
}
