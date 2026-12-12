//! Spec 2.3: levels, and elements that follow them.

mod common;
use common::*;
use paramaxis_core::*;

#[test]
fn new_levels_continue_the_naming_sequence() {
    let mut doc = Document::new();
    let mut t = doc.begin("Levels");
    let mut add = |name: Option<&str>, z| {
        let id = t.create_level(name, z).unwrap();
        t.name(id).unwrap().to_string()
    };
    assert_eq!(add(None, 0.0), "L1");
    assert_eq!(add(None, 3000.0), "L2");
    assert_eq!(add(Some("Floor 09"), 6000.0), "Floor 09");
    assert_eq!(add(None, 9000.0), "Floor 10");
    assert_eq!(add(Some("Roof"), 12000.0), "Roof");
    assert_eq!(add(None, 12500.0), "Roof2");
    assert_eq!(add(Some("L1a"), -100.0), "L1a");
    assert!(matches!(
        t.create_level(Some("L1"), 1.0),
        Err(Error::DuplicateName(_))
    ));
    assert!(t.create_level(None, f64::NAN).is_err());
}

#[test]
fn levels_list_lowest_first() {
    let mut p = project();
    let basement = p
        .doc
        .transact("Level", |t| t.create_level(Some("B1"), -3000.0))
        .unwrap();
    assert_eq!(p.doc.levels(), [basement, p.l1, p.l2]);
}

#[test]
fn constrained_elements_follow_their_levels() {
    let mut p = project();
    let mut placement = p.placement(WallExtent::UpToLevel(p.l2));
    placement.base_offset = -100.0;
    placement.top_offset = 50.0;
    let spanning = p.wall(&placement);
    let free = p.wall(&p.placement(WallExtent::Up(2500.0)));
    let (l1, l2) = (p.l1, p.l2);
    let desk = p
        .doc
        .transact("Desk", |t| {
            let family = t.load_family("Desk", Category::Furniture)?;
            let ty = t.create_type(family, "A")?;
            t.place_component(ty, l1, 25.0, Point2::new(0.0, 0.0))
        })
        .unwrap();
    assert_eq!(p.extent(spanning), (-100.0, 3050.0));

    // The top level moves: only the wall constrained to it stretches.
    p.doc
        .transact("Move", |t| t.move_level(l2, 3500.0))
        .unwrap();
    assert_eq!(p.extent(spanning), (-100.0, 3550.0));
    assert_eq!(p.extent(free), (0.0, 2500.0));

    // The base level moves: an unconnected wall keeps its height.
    p.doc.transact("Move", |t| t.move_level(l1, 500.0)).unwrap();
    assert_eq!(p.extent(spanning), (400.0, 3550.0));
    assert_eq!(p.extent(free), (500.0, 3000.0));
    assert_eq!(p.doc.elevation(desk), Ok(525.0));

    // One undo puts the level and everything on it back together.
    p.doc.undo(2);
    assert_eq!(p.extent(spanning), (-100.0, 3050.0));
    assert_eq!(p.doc.elevation(desk), Ok(25.0));
}

#[test]
fn the_elevation_parameter_moves_a_level() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l2 = p.l2;
    p.set(l2, BuiltIn::Elevation, Value::Length(4000.0))
        .unwrap();
    assert_eq!(p.extent(wall), (0.0, 4000.0));
    p.set(l2, BuiltIn::Name, Value::Text("Upper".into()))
        .unwrap();
    assert_eq!(p.doc.name(l2), Ok("Upper"));
    assert_eq!(
        p.set(l2, BuiltIn::Name, Value::Text("L1".into())),
        Err(Error::DuplicateName("L1".into()))
    );
}

#[test]
fn a_level_move_that_would_crush_a_wall_is_refused() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let (l1, l2) = (p.l1, p.l2);
    let before = p.doc.clone();
    let result = p.doc.transact("Move", |t| t.move_level(l2, -10.0));
    assert!(matches!(result, Err(Error::Unsatisfiable { elements, .. }) if elements == [wall]));
    assert!(p.doc.same_contents(&before));
    // Passing through an impossible state within one transaction is fine.
    p.doc
        .transact("Move both", |t| {
            t.move_level(l2, -10.0)?;
            t.move_level(l1, -3000.0)
        })
        .unwrap();
    assert_eq!(p.extent(wall), (-3000.0, -10.0));
}

#[test]
fn deleting_a_level_takes_what_stands_on_it_and_frees_what_reaches_it() {
    let mut p = project();
    let spanning = p.wall_to_l2();
    let mut upper = p.placement(WallExtent::Up(2000.0));
    upper.level = p.l2;
    let upper = p.wall(&upper);
    let l2 = p.l2;
    let before = p.doc.clone();

    let impact = p.doc.deletion_impact(l2).unwrap();
    let plans = [
        ViewKind::FloorPlan { level: l2 },
        ViewKind::CeilingPlan { level: l2 },
    ];
    let [plan, ceiling] = plans.map(|kind| p.doc.view_of(kind).unwrap());
    assert_eq!(impact.deleted, [l2, plan, ceiling, upper]);
    assert_eq!(impact.changed, [spanning]);
    assert!(
        p.doc.same_contents(&before),
        "asking must not change anything"
    );

    p.doc.transact("Delete", |t| t.delete(l2)).unwrap();
    assert_eq!(p.extent(spanning), (0.0, 3000.0));
    assert_eq!(
        p.doc.wall_top(spanning),
        Ok(TopConstraint::Unconnected { height: 3000.0 })
    );
    p.doc.undo(1);
    assert!(p.doc.same_contents(&before));
}
