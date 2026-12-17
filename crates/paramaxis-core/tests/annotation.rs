//! Dimensions, tags and text.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

struct Plan {
    p: Project,
    view: ElementId,
    walls: [ElementId; 3],
}

/// Two walls running north at x = 0 and 5 m, and one running east.
fn plan() -> Plan {
    let mut p = project();
    let walls = [
        line(0.0, 0.0, 0.0, 4000.0),
        line(5000.0, 4000.0, 5000.0, 0.0),
        line(0.0, 6000.0, 5000.0, 6000.0),
    ];
    let walls = walls.map(|line| {
        let mut placement = p.placement(WallExtent::Up(3000.0));
        placement.line = line;
        p.wall(&placement)
    });
    let view = p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap();
    Plan { p, view, walls }
}

fn to(element: ElementId, part: Part) -> Reference {
    Reference { element, part }
}

impl Plan {
    fn edit<T>(&mut self, edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> T {
        self.p.doc.transact("Edit", edit).unwrap()
    }

    fn annotation(&self, id: ElementId) -> Option<Annotation> {
        let model = BuildingModel::new(&self.p.doc);
        let all = self.p.doc.annotations(self.view, &model);
        all.into_iter().find(|(i, _)| *i == id).map(|(_, a)| a)
    }

    fn lengths(&self, id: ElementId) -> Vec<f64> {
        match self.annotation(id) {
            Some(Annotation::Dimension(d)) => d.lengths.iter().map(|l| l.round()).collect(),
            other => panic!("{other:?}"),
        }
    }
}

const AT: Point2 = Point2::new(900.0, -1000.0);

#[test]
fn dimensions_follow_what_they_measure() {
    let mut h = plan();
    let [a, b, _] = h.walls;
    let view = h.view;
    let (grid, dimension) = h.edit(|t| {
        let grid = t.create_grid(None, line(2000.0, 0.0, 2000.0, 100.0))?;
        // Given in no particular order.
        let references = vec![
            to(b, Part::Centre),
            to(a, Part::Centre),
            to(grid, Part::Centre),
        ];
        Ok((grid, t.create_dimension(view, references, AT)?))
    });
    assert_eq!(h.lengths(dimension), [2000.0, 3000.0]);
    let Some(Annotation::Dimension(shape)) = h.annotation(dimension) else {
        panic!("no dimension");
    };
    assert!(shape.points.iter().all(|p| p.y == AT.y));
    h.edit(|t| t.move_joined(&BTreeSet::from([b]), 500.0, 0.0));
    assert_eq!(h.lengths(dimension), [2000.0, 3500.0]);
    h.edit(|t| t.delete(grid));
    assert_eq!(h.lengths(dimension), [5500.0]);
    h.edit(|t| t.delete(b));
    assert!(
        h.p.doc.category(dimension).is_err(),
        "nothing left to measure"
    );
}

#[test]
fn dimensions_measure_openings_and_faces() {
    let mut h = plan();
    let ([_, _, host], view, l1) = (h.walls, h.view, h.p.l1);
    let hole = h.edit(|t| t.create_wall_opening(host, l1, 2000.0, 0.0, [1000.0, 2000.0]));
    let at = Point2::new(0.0, 7000.0);
    let references = vec![
        to(hole, Part::Near),
        to(hole, Part::Far),
        to(h.walls[0], Part::Centre),
    ];
    let id = h.edit(|t| t.create_dimension(view, references, at));
    assert_eq!(h.lengths(id), [1500.0, 1000.0]);
    let faces = [Part::Exterior, Part::Interior].map(|part| to(host, part));
    let id = h.edit(|t| t.create_dimension(view, faces.to_vec(), at));
    assert_eq!(h.lengths(id), [200.0]);
}

#[test]
fn only_parallel_things_can_be_measured() {
    let mut h = plan();
    let ([a, _, c], view) = (h.walls, h.view);
    for references in [
        vec![to(a, Part::Centre), to(c, Part::Centre)],
        vec![to(a, Part::Centre), to(a, Part::Centre)],
        vec![],
    ] {
        let made =
            h.p.doc
                .transact("Bad", |t| t.create_dimension(view, references, AT));
        assert!(made.is_err());
    }
}

#[test]
fn doors_are_marked_in_turn_and_tags_say_so() {
    let mut h = plan();
    let ([a, _, c], view, level) = (h.walls, h.view, h.p.l1);
    let doors = h.edit(|t| {
        let family = t.load_family("Door", Category::Doors)?;
        let type_id = t.create_type(family, "A")?;
        [a, c]
            .into_iter()
            .map(|host| {
                t.place_opening(&OpeningPlacement {
                    type_id,
                    host,
                    level,
                    along: 2000.0,
                    sill: 0.0,
                    opens_out: false,
                    hinge_far: false,
                })
            })
            .collect::<Result<Vec<_>>>()
    });
    let mark = |h: &Plan, i: usize| h.p.value(doors[i], BuiltIn::Mark);
    assert_eq!(mark(&h, 0), Value::Text("1".into()));
    assert_eq!(mark(&h, 1), Value::Text("2".into()));
    let tag = h.edit(|t| t.create_tag(view, doors[1], AT, true));
    let says = |h: &Plan| match h.annotation(tag) {
        Some(Annotation::Tag { value, target, .. }) => (value, target),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        says(&h),
        (Some(Value::Text("2".into())), Point2::new(2000.0, 6000.0))
    );
    h.p.set(doors[1], BuiltIn::Mark, Value::Text("D7".into()))
        .unwrap();
    assert_eq!(says(&h).0, Some(Value::Text("D7".into())));
    assert_eq!(h.p.doc.tagged(view), [doors[1]]);
    h.edit(|t| t.delete(c));
    assert!(h.p.doc.category(tag).is_err());
}

#[test]
fn notes_belong_to_one_view() {
    let mut h = plan();
    let view = h.view;
    let note = h.edit(|t| t.create_note(view, Note::new(AT, "Check on site")));
    h.p.set(note, BuiltIn::Contents, Value::Text("Agreed".into()))
        .unwrap();
    assert!(
        h.p.set(note, BuiltIn::Contents, Value::Text(String::new()))
            .is_err()
    );
    let up = Transform::translation(0.0, 100.0);
    h.edit(|t| t.transform(&BTreeSet::from([note]), &up));
    let moved = Point2::new(AT.x, AT.y + 100.0);
    let expected = Annotation::Note(NoteShape {
        note: Note::new(moved, "Agreed"),
        height: 2.5,
    });
    assert_eq!(h.annotation(note), Some(expected));
    let other = h.p.doc.views()[1].0;
    let model = BuildingModel::new(&h.p.doc);
    assert!(h.p.doc.annotations(other, &model).is_empty());
    h.edit(|t| t.set_view_scale(view, 50));
    assert_eq!(h.p.doc.view_scale(view), Ok(50));
    assert!(
        h.p.doc
            .transact("Zero", |t| t.set_view_scale(view, 0))
            .is_err()
    );
}

#[test]
fn notes_have_lines_leaders_and_a_size() {
    let mut h = plan();
    let view = h.view;
    let mut note = Note::new(AT, "Cavity wall\nseal all round");
    note.leader = vec![Point2::new(0.0, 0.0), Point2::new(500.0, 500.0)];
    let id = h.edit(|t| t.create_note(view, note.clone()));
    for (parameter, value) in [
        (BuiltIn::TextAlign, Value::Choice("Right".into())),
        (BuiltIn::TextWidth, Value::Length(30.0)),
    ] {
        h.p.set(id, parameter, value.clone()).unwrap();
        assert_eq!(h.p.doc.parameter(id, parameter).unwrap().value, Some(value));
    }
    // By itself it still points to the same thing, and its corner goes with it.
    let up = Transform::translation(0.0, 100.0);
    h.edit(|t| t.transform(&BTreeSet::from([id]), &up));
    let moved = h.p.doc.note(id).unwrap().clone();
    assert_eq!(moved.at.y, AT.y + 100.0);
    assert_eq!(
        moved.leader,
        [Point2::new(0.0, 0.0), Point2::new(500.0, 600.0)]
    );
    // With anything else, or turned, it points to where that has gone.
    let line = line(0.0, 0.0, 1000.0, 0.0);
    let grid = h.edit(|t| t.create_grid(None, line));
    h.edit(|t| t.transform(&BTreeSet::from([id, grid]), &up));
    assert_eq!(h.p.doc.note(id).unwrap().leader[0].y, 100.0);
    let over = Transform::mirror(Line2::new(Point2::new(0.0, 0.0), Point2::new(1.0, 0.0))).unwrap();
    h.edit(|t| t.transform(&BTreeSet::from([id]), &over));
    assert_eq!(h.p.doc.note(id).unwrap().leader[0].y, -100.0);
    h.p.set(id, BuiltIn::TextWidth, Value::Length(0.0)).unwrap();
    assert_eq!(h.p.doc.note(id).unwrap().width, None);

    // How big it is belongs to its type.
    let kind = h.p.doc.type_of(id).unwrap();
    h.p.set(kind, BuiltIn::TextHeight, Value::Length(5.0))
        .unwrap();
    let Some(Annotation::Note(shown)) = h.annotation(id) else {
        panic!()
    };
    assert_eq!((shown.height, shown.note.align), (5.0, TextAlign::Right));

    for spoil in [
        |n: &mut Note| n.text = "Tab\there".into(),
        |n: &mut Note| n.text = "Blank end\n".into(),
        |n: &mut Note| n.width = Some(-1.0),
        |n: &mut Note| n.leader = vec![AT; 3],
        |n: &mut Note| n.leader = vec![Point2::new(f64::NAN, 0.0)],
    ] {
        let mut bad = note.clone();
        spoil(&mut bad);
        assert!(h.p.doc.transact("Bad", |t| t.set_note(id, bad)).is_err());
    }
}

/// Where a wall running north is.
fn x(h: &Plan, wall: ElementId) -> f64 {
    let line = h.p.doc.wall_geometry(wall).unwrap().location_line;
    (line.start.x * 10.0).round() / 10.0
}

fn shift(h: &mut Plan, id: ElementId, dx: f64) -> Result<()> {
    let ids = BTreeSet::from([id]);
    h.p.doc.transact("Move", |t| t.move_joined(&ids, dx, 0.0))
}

#[test]
fn a_locked_length_takes_the_other_end_along() {
    let mut h = plan();
    let ([a, b, _], view) = (h.walls, h.view);
    let ends = [to(a, Part::Centre), to(b, Part::Centre)];
    let id = h.edit(|t| t.create_dimension(view, ends.to_vec(), AT));
    h.edit(|t| t.lock_dimension(id, ends, true));
    shift(&mut h, a, 300.0).unwrap();
    assert_eq!([x(&h, a), x(&h, b)], [300.0, 5300.0]);
    // Even when it goes past where the other was.
    shift(&mut h, b, -7000.0).unwrap();
    assert_eq!([x(&h, a), x(&h, b)], [-6700.0, -1700.0]);
    // It is all one step.
    h.p.doc.undo(1);
    assert_eq!([x(&h, a), x(&h, b)], [300.0, 5300.0]);
    // Both at once is no trouble, unless only one can turn.
    h.edit(|t| t.move_joined(&BTreeSet::from([a, b]), 100.0, 50.0));
    assert_eq!([x(&h, a), x(&h, b)], [400.0, 5400.0]);
    let about = Transform::rotation(Point2::new(0.0, 0.0), 0.3);
    let turned =
        h.p.doc
            .transact("Turn", |t| t.transform(&[a].into(), &about));
    assert!(turned.unwrap_err().to_string().contains("parallel"));
    h.edit(|t| {
        t.transform(
            &[a, b].into(),
            &Transform::rotation(Point2::new(0.0, 0.0), 3.0),
        )
    });
    h.p.doc.undo(1);

    // Something pinned holds the other, and nothing has changed.
    h.edit(|t| t.set_pinned(&[b].into(), true));
    let refused = shift(&mut h, a, 10.0).unwrap_err().to_string();
    assert!(refused.contains("Unlock"), "{refused}");
    assert_eq!([x(&h, a), x(&h, b)], [400.0, 5400.0]);
    h.edit(|t| t.set_pinned(&[b].into(), false));

    let Some(Annotation::Dimension(shape)) = h.annotation(id) else {
        panic!("no dimension");
    };
    assert_eq!(shape.locked, [true]);
    h.edit(|t| t.lock_dimension(id, [ends[1], ends[0]], false));
    shift(&mut h, a, -400.0).unwrap();
    assert_eq!([x(&h, a), x(&h, b)], [0.0, 5400.0]);
}

#[test]
fn locks_pass_movement_on_and_hold_doors() {
    let mut h = plan();
    let ([a, b, host], view, l1) = (h.walls, h.view, h.p.l1);
    let hole = h.edit(|t| t.create_wall_opening(host, l1, 2000.0, 0.0, [1000.0, 2000.0]));
    let all = [
        to(a, Part::Centre),
        to(hole, Part::Near),
        to(b, Part::Centre),
    ];
    let id = h.edit(|t| {
        let id = t.create_dimension(view, all.to_vec(), AT)?;
        t.lock_dimension(id, [all[0], all[1]], true)?;
        t.lock_dimension(id, [all[1], all[2]], true)?;
        Ok(id)
    });
    assert_eq!(h.lengths(id), [1500.0, 3500.0]);
    shift(&mut h, a, 200.0).unwrap();
    assert_eq!([x(&h, a), x(&h, b)], [200.0, 5200.0]);
    assert_eq!(h.lengths(id), [1500.0, 3500.0]);
    shift(&mut h, hole, -100.0).unwrap();
    assert_eq!([x(&h, a), x(&h, b)], [100.0, 5100.0]);
    // The door goes if its wall does, and the lock with it.
    h.edit(|t| t.delete(hole));
    shift(&mut h, a, 400.0).unwrap();
    assert_eq!([x(&h, a), x(&h, b)], [500.0, 5100.0]);
    let file = h.p.doc.to_file();
    assert!(!file.contains("\"locks\""));
    // The two sides of one thing cannot be locked.
    let sides = [Part::Exterior, Part::Interior].map(|part| to(a, part));
    let id = h.edit(|t| t.create_dimension(view, sides.to_vec(), AT));
    let locked =
        h.p.doc
            .transact("Lock", |t| t.lock_dimension(id, sides, true));
    assert!(locked.is_err());
}

#[test]
fn equal_spacing_is_kept_between_the_ends() {
    let mut h = plan();
    let ([a, b, _], view) = (h.walls, h.view);
    let grids = h.edit(|t| {
        Ok([
            t.create_grid(None, line(1000.0, 0.0, 1000.0, 100.0))?,
            t.create_grid(None, line(1500.0, 0.0, 1500.0, 100.0))?,
        ])
    });
    let references = [b, grids[1], a, grids[0]].map(|id| to(id, Part::Centre));
    let id = h.edit(|t| t.create_dimension(view, references.to_vec(), AT));
    assert_eq!(h.lengths(id), [1000.0, 500.0, 3500.0]);
    h.edit(|t| t.space_equally(id, true));
    assert_eq!(h.lengths(id), [1667.0; 3]);
    shift(&mut h, b, 1000.0).unwrap();
    assert_eq!(h.lengths(id), [2000.0; 3]);
    let refused = shift(&mut h, grids[0], 10.0).unwrap_err().to_string();
    assert!(refused.contains("equally spaced"), "{refused}");
    // The end can go past those between, and they turn about.
    shift(&mut h, b, -9000.0).unwrap();
    assert_eq!(h.lengths(id), [1000.0; 3]);
    assert_eq!(x(&h, b), -3000.0);
    h.edit(|t| t.delete(grids[0]));
    assert_eq!(h.lengths(id), [1500.0; 2]);
    let between = [to(a, Part::Centre), to(grids[1], Part::Centre)];
    let locked =
        h.p.doc
            .transact("Lock", |t| t.lock_dimension(id, between, true));
    assert!(locked.is_err());
    h.edit(|t| t.space_equally(id, false));
    shift(&mut h, b, -100.0).unwrap();
    assert_eq!(h.lengths(id), [1600.0, 1500.0]);
    h.edit(|t| t.delete(grids[1]));
    let equal = h.p.doc.transact("Equal", |t| t.space_equally(id, true));
    assert!(equal.is_err(), "one length is equal to itself");
}

#[test]
fn global_parameters_drive_dimensions() {
    let mut h = plan();
    let ([a, b, _], view) = (h.walls, h.view);
    let line = Line2::new(Point2::new(9000.0, 0.0), Point2::new(9000.0, 5000.0));
    let c = h.edit(|t| t.create_reference_plane(None, line));
    let ends = [a, b, c].map(|w| to(w, Part::Centre));
    let id = h.edit(|t| t.create_dimension(view, ends.to_vec(), AT));
    let bay = h.edit(|t| t.add_global_parameter("Bay", Value::Length(4000.0)));
    let half = h.edit(|t| {
        let half = t.add_global_parameter("Half", Value::Length(0.0))?;
        t.set_formula(half, Some("Bay / 2"))?;
        Ok(half)
    });
    let [first, second] = h.p.doc.held_lengths(id)[..] else {
        panic!("it has two lengths");
    };
    assert_eq!(first.hold, Hold::Free);
    h.edit(|t| t.hold_length(id, first.between, Hold::By(bay)));
    h.edit(|t| t.hold_length(id, second.between, Hold::By(half)));
    let apart = |h: &Plan| {
        let held = h.p.doc.held_lengths(id);
        held.iter().map(|l| l.length.round()).collect::<Vec<_>>()
    };
    assert_eq!(apart(&h), [4000.0, 2000.0]);
    assert_eq!(h.p.doc.driven_by(half), [id]);
    h.edit(|t| t.set_global_value(bay, Value::Length(6000.0)));
    assert_eq!(apart(&h), [6000.0, 3000.0]);
    h.p.doc.undo(1);
    assert_eq!(apart(&h), [4000.0, 2000.0]);

    // It holds like a lock, and follows new names.
    shift(&mut h, a, 100.0).unwrap();
    assert_eq!(apart(&h), [4000.0, 2000.0]);
    h.edit(|t| t.rename(bay, "Grid spacing"));
    assert_eq!(h.p.doc.formula(half), Ok(Some("Grid spacing / 2")));
    let refused = |h: &mut Plan, value: f64| {
        h.p.doc
            .transact("Set", |t| t.set_global_value(bay, Value::Length(value)))
            .is_err()
    };
    assert!(refused(&mut h, -1.0));
    let flag = h.edit(|t| t.add_global_parameter("Flag", Value::YesNo(true)));
    let by =
        h.p.doc
            .transact("Hold", |t| t.hold_length(id, first.between, Hold::By(flag)));
    assert!(by.is_err());

    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(again.held_lengths(id), h.p.doc.held_lengths(id));
    // Without it, the length stays as it is, and is free.
    h.edit(|t| t.delete(half));
    assert_eq!(h.p.doc.held_lengths(id)[1].hold, Hold::Free);
    assert_eq!(apart(&h), [4000.0, 2000.0]);
    assert_eq!(h.p.doc.held_lengths(id)[0].hold, Hold::By(bay));
    shift(&mut h, a, 100.0).unwrap();
    assert_eq!(apart(&h)[0], 4000.0, "what is left still holds");
}

#[test]
fn global_parameters_say_how_long_something_is() {
    let mut h = plan();
    let ([a, b, _], view) = (h.walls, h.view);
    let ends = [a, b].map(|w| to(w, Part::Centre));
    let id = h.edit(|t| t.create_dimension(view, ends.to_vec(), AT));
    let says = h.edit(|t| t.add_global_parameter("Clear", Value::Length(1.0)));
    let half = h.edit(|t| {
        let half = t.add_global_parameter("Half", Value::Length(0.0))?;
        t.set_formula(half, Some("Clear / 2"))?;
        Ok(half)
    });
    let length = h.p.doc.held_lengths(id)[0];
    h.edit(|t| t.hold_length(id, length.between, Hold::Tells(says)));
    assert_eq!(h.p.doc.held_lengths(id)[0].hold, Hold::Tells(says));
    assert_eq!(h.p.doc.reported_by(says), Some(id));
    let now = |h: &Plan, id| match h.p.doc.global_value(id) {
        Ok(Value::Length(length)) => length.round(),
        other => panic!("{other:?}"),
    };
    let first = now(&h, says);
    assert_eq!(first, length.length.round());
    shift(&mut h, a, 100.0).unwrap();
    let moved = now(&h, says);
    assert_eq!((moved - first).abs(), 100.0);
    assert_eq!(now(&h, half), (moved / 2.0).round());

    let second = h.edit(|t| t.create_dimension(view, ends.to_vec(), AT));
    // It only says, and nothing can go round in a circle.
    let mut refused = |f: &dyn Fn(&mut Transaction<'_>) -> Result<()>| {
        assert!(h.p.doc.transact("No", |t| f(t)).is_err());
    };
    refused(&|t| t.set_global_value(says, Value::Length(5.0)));
    refused(&|t| t.set_formula(says, Some("100 mm")));
    refused(&|t| t.hold_length(id, length.between, Hold::Tells(half)));
    refused(&|t| t.hold_length(second, length.between, Hold::By(half)));
    refused(&|t| t.hold_length(second, length.between, Hold::By(says)));

    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(again.held_lengths(id), h.p.doc.held_lengths(id));
    // Without the dimension it stays as it was, and is like any other.
    h.edit(|t| t.delete(id));
    assert_eq!((now(&h, says), h.p.doc.reported_by(says)), (moved, None));
    h.edit(|t| t.set_global_value(says, Value::Length(5.0)));
}

#[test]
fn global_parameters_are_listed_in_an_order_of_their_own() {
    let mut doc = Document::new();
    let names = |doc: &Document| {
        let all = doc.global_parameters().into_iter();
        all.map(|id| doc.name(id).unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let mut made = vec![];
    doc.transact("Add", |t| {
        for name in ["B", "c", "A"] {
            made.push(t.add_global_parameter(name, Value::Number(1.0))?);
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(names(&doc), ["B", "c", "A"]);
    doc.transact("Move", |t| t.move_global(made[2], true))
        .unwrap();
    assert_eq!(names(&doc), ["B", "A", "c"]);
    doc.transact("Move", |t| t.move_global(made[0], true))
        .unwrap();
    assert_eq!(names(&doc), ["B", "A", "c"]);
    doc.transact("Sort", |t| t.sort_globals(true)).unwrap();
    assert_eq!(names(&doc), ["c", "B", "A"]);
    let group = ParameterGroup::Construction;
    doc.transact("Group", |t| t.set_global_group(made[2], group))
        .unwrap();
    assert_eq!(names(&doc), ["A", "c", "B"]);
    // It is last under its heading, so stays there.
    doc.transact("Move", |t| t.move_global(made[2], false))
        .unwrap();
    assert_eq!(names(&doc), ["A", "c", "B"]);
}

#[test]
fn tags_say_what_the_label_of_their_type_asks_for() {
    let mut h = plan();
    let ([a, b, _], view) = (h.walls, h.view);
    let rating = h.edit(|t| {
        let rating = NewParameter::new("Rating", DataType::Text, ParameterScope::Instance);
        t.add_project_parameter(rating, &[Category::Walls])
    });
    h.edit(|t| t.set_parameter(a, rating, Value::Text("FD30".into())));
    h.edit(|t| t.set_parameter(a, BuiltIn::Mark, Value::Text("W1".into())));
    let tag = h.edit(|t| t.create_tag(view, a, AT, false));
    let says = |h: &Plan, tag| match h.annotation(tag) {
        Some(Annotation::Tag {
            value: Some(Value::Text(text)),
            ..
        }) => text,
        other => panic!("{other:?}"),
    };
    let usual = says(&h, tag);
    let kind = h.edit(|t| {
        let kind = t.duplicate_type(t.type_of(tag)?, "Rated")?;
        t.change_type(tag, kind)?;
        Ok(kind)
    });
    // One without a label is like any other.
    assert_eq!(says(&h, tag), usual);
    let label = |h: &mut Plan, text: &str| {
        let text = Value::Text(text.into());
        h.p.set(kind, BuiltIn::TagLabel, text)
    };
    label(&mut h, "{mark}{New line}{ Rating } / {Length}").unwrap();
    assert_eq!(says(&h, tag), "W1\nFD30 / 4000 mm");
    // Names that nothing has, and braces left open, are mistakes.
    assert!(label(&mut h, "{Ratnig}").is_err());
    assert!(label(&mut h, "{Mark").is_err());
    // It follows a parameter that is called something else, and leaves out
    // lines that have nothing on them.
    label(&mut h, "{Mark}{New line}{Rating}").unwrap();
    h.edit(|t| {
        let mut new = t.project_parameter(rating)?;
        new.name = "Fire Rating".into();
        t.edit_project_parameter(rating, new)
    });
    assert_eq!(
        h.p.value(kind, BuiltIn::TagLabel),
        Value::Text("{Mark}{New line}{Fire Rating}".into())
    );
    assert_eq!(says(&h, tag), "W1\nFD30");
    h.edit(|t| t.set_parameter(a, rating, Value::Text(String::new())));
    assert_eq!(says(&h, tag), "W1");
    // The next tag of a wall is of the same type, on a section as well.
    let next = h.edit(|t| t.create_tag(view, b, Point2::new(5.0, 5.0), false));
    assert_eq!(h.p.doc.type_of(next).unwrap(), kind);
    let upright = h.edit(|t| {
        let (target, at, leader) = (a, Point2::new(0.0, 0.0), false);
        let turn = TagTurn::Along;
        let draft = Draft::Tag {
            target,
            at,
            leader,
            turn,
            line: TagLine::default(),
            also: vec![],
        };
        t.create_draft_on(Side::Facing(Facing::North), draft)
    });
    assert_eq!(h.p.doc.type_of(upright).unwrap(), kind);
    // Emptied, it is the usual again.
    label(&mut h, "").unwrap();
    assert_eq!(says(&h, tag), usual);
}

#[test]
fn types_of_dimension_say_how_they_look() {
    let mut h = plan();
    let (view, walls) = (h.view, h.walls);
    let ends = [walls[0], walls[1]].map(|w| to(w, Part::Centre));
    let plain = h.edit(|t| t.create_dimension(view, ends.to_vec(), AT));
    let usual = h.p.doc.type_of(plain).unwrap();
    let says = |h: &Plan, id| match h.annotation(id) {
        Some(Annotation::Dimension(d)) => d.text(d.lengths[0]),
        Some(Annotation::Drawn(_, d)) => d.label.unwrap().1,
        other => panic!("{other:?}"),
    };
    let was = says(&h, plain);
    let metres = h.edit(|t| {
        let metres = t.duplicate_type(usual, "Metres")?;
        let choice = |name: &str| Value::Choice(name.into());
        t.set_parameter(metres, BuiltIn::LengthUnits, choice("Metres"))?;
        t.set_parameter(metres, BuiltIn::LengthSuffix, Value::Text(" m".into()))?;
        t.set_parameter(metres, BuiltIn::TickMark, choice("Arrow"))?;
        t.set_parameter(metres, BuiltIn::TextHeight, Value::Length(3.5))?;
        t.change_type(plain, metres)?;
        Ok(metres)
    });
    let length: f64 = was.parse().unwrap();
    let in_metres = format!("{:.3} m", length / 1000.0);
    assert_eq!(says(&h, plain), in_metres);
    // The next is like the last, and so is one between two places.
    let (a, b) = (Point2::new(0.0, 0.0), Point2::new(1500.0, 0.0));
    let at = Point2::new(0.0, 900.0);
    let free = h.edit(|t| t.create_draft(view, Draft::Length { from: a, to: b, at }));
    assert_eq!(h.p.doc.type_of(free), Ok(metres));
    assert_eq!(says(&h, free), "1.500 m");
    let Some(Annotation::Drawn(_, drawn)) = h.annotation(free) else {
        panic!("it is drawn");
    };
    assert_eq!(drawn.height, Some(3.5));
    h.edit(|t| {
        t.set_parameter(metres, BuiltIn::DecimalPlaces, Value::Integer(2))?;
        let feet = Value::Choice("Feet and inches".into());
        t.set_parameter(metres, BuiltIn::AlternateUnits, feet)
    });
    assert_eq!(says(&h, free), "1.50 m [4' - 11 1/16\"]");
    // Or under the line, by themselves.
    let apart = |h: &Plan| match h.annotation(plain) {
        Some(Annotation::Dimension(d)) => d.text_apart(d.lengths[0]),
        other => panic!("{other:?}"),
    };
    assert_eq!(apart(&h).1, None);
    h.edit(|t| t.set_parameter(metres, BuiltIn::AlternateBelow, Value::YesNo(true)));
    let (over, under) = apart(&h);
    assert_eq!(format!("{over} {}", under.unwrap()), says(&h, plain));
    // So is a length between two places, as far under its line as it is over.
    assert_eq!(says(&h, free), "1.50 m");
    let Some(Annotation::Drawn(_, drawn)) = h.annotation(free) else {
        panic!("it is drawn");
    };
    let label = drawn.label.unwrap().0;
    let [under] = &drawn.words[..] else {
        panic!("{:?}", drawn.words);
    };
    assert_eq!(under.says, "[4' - 11 1/16\"]");
    assert!((label.y - 900.0 + (under.at.y - 900.0)).abs() < 1e-6);
    assert!(under.at.y < 900.0 && (under.at.x - label.x).abs() < 1e-6);
    assert_eq!(
        h.p.value(metres, BuiltIn::AlternateBelow),
        Value::YesNo(true)
    );
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(
        again
            .parameter(metres, BuiltIn::AlternateBelow)
            .unwrap()
            .value,
        Some(Value::YesNo(true))
    );

    // An arrow at each end, pointing out, or in from outside if it is short.
    let Some(Annotation::Dimension(shape)) = h.annotation(plain) else {
        panic!("it is a dimension");
    };
    let reach = |scale: f64| {
        let marks = shape.marks(scale);
        assert!(marks.len() == 2 && marks.iter().all(|(m, filled)| *filled && m.len() == 3));
        (marks[0].0[1].x - marks[0].0[0].x) + (marks[0].0[1].y - marks[0].0[0].y)
    };
    assert!((reach(1.0) + reach(length)).abs() > 1.0);
    assert!(reach(1.0) * reach(length) < 0.0);

    for (parameter, value) in [
        (BuiltIn::TextHeight, Value::Length(0.0)),
        (BuiltIn::DecimalPlaces, Value::Integer(-1)),
        (BuiltIn::LengthUnits, Value::Choice("Cubits".into())),
        (BuiltIn::WitnessGap, Value::Length(-1.0)),
        (BuiltIn::LengthPrefix, Value::Text("a\nb".into())),
    ] {
        let set =
            h.p.doc
                .transact("Bad", |t| t.set_parameter(metres, parameter, value));
        assert!(set.is_err(), "{parameter:?}");
    }
}

#[test]
fn tags_run_along_what_they_are_about() {
    let mut h = plan();
    let (view, wall) = (h.view, h.walls[0]);
    let line = h.p.doc.wall_geometry(wall).unwrap().location_line;
    let (x, y) = line.direction_at(0.0);
    let tag = h.edit(|t| t.create_tag(view, wall, AT, false));
    let angle = |h: &Plan| match h.annotation(tag) {
        Some(Annotation::Tag { angle, .. }) => angle,
        other => panic!("{other:?}"),
    };
    assert_eq!(angle(&h), 0.0);
    let turn = |h: &mut Plan, name: &str| {
        let to = Value::Choice(name.into());
        h.edit(|t| t.set_parameter(tag, BuiltIn::TagOrientation, to));
    };
    turn(&mut h, "Along it");
    // Whichever way round, it is parallel to it and reads from the left or up.
    let now = angle(&h);
    assert!(
        (now.cos() * y - now.sin() * x).abs() < 1e-9 && now.cos() > -1e-5,
        "{now}"
    );
    let by = Transform::rotation(line.start, 0.3);
    h.edit(|t| t.transform(&[wall].into(), &by));
    assert!((angle(&h) - now - 0.3).sin().abs() < 1e-6, "{}", angle(&h));
    // An angle of its own starts from that, and stays when the wall turns.
    let was = angle(&h);
    turn(&mut h, "At an angle");
    assert!((angle(&h) - was).abs() < 1e-9);
    h.edit(|t| t.set_parameter(tag, BuiltIn::TagAngle, Value::Angle(3.5)));
    assert!((angle(&h) - (3.5 - std::f64::consts::PI)).abs() < 1e-9);
    turn(&mut h, "Vertical");
    assert_eq!(angle(&h), std::f64::consts::FRAC_PI_2);
    let sideways = Value::Choice("Sideways".into());
    let set = h.p.doc.transact("Bad", |t| {
        t.set_parameter(tag, BuiltIn::TagOrientation, sideways)
    });
    assert!(set.is_err());
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(again.tag_turn(tag), Ok(TagTurn::Vertical));
}

#[test]
fn lines_of_tags_bend_and_end_anywhere() {
    let mut h = plan();
    let (view, wall) = (h.view, h.walls[0]);
    let anchor = h.p.doc.anchor(wall).unwrap();
    let tag = h.edit(|t| t.create_tag(view, wall, AT, true));
    let path = |h: &Plan| match h.annotation(tag) {
        Some(Annotation::Tag { at, ends, .. }) => ends[0].line.path(at, ends[0].anchor),
        other => panic!("{other:?}"),
    };
    assert_eq!(path(&h), [AT, anchor]);
    // Let go, it stays where it was until it is taken somewhere.
    h.edit(|t| t.set_parameter(tag, BuiltIn::FreeEnd, Value::YesNo(true)));
    assert_eq!(h.p.doc.tag_line(tag).unwrap().end, Some(anchor));
    let (end, corner) = (Point2::new(40.0, 900.0), Point2::new(300.0, 1200.0));
    let line = TagLine {
        end: Some(end),
        corner: Some(corner),
    };
    h.edit(|t| t.set_tag_line(tag, line));
    assert_eq!(path(&h), [AT, corner, end]);
    // Moved by itself, it points to what it did.
    let by = Transform::translation(100.0, 50.0);
    let moved = |p: Point2| Point2::new(p.x + 100.0, p.y + 50.0);
    h.edit(|t| t.transform(&[tag].into(), &by));
    assert_eq!(path(&h), [moved(AT), moved(corner), end]);
    // With what it is about, all of it goes.
    h.edit(|t| t.transform(&[tag, wall].into(), &by));
    assert_eq!(path(&h)[2], moved(end));
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(again.tag_line(tag), h.p.doc.tag_line(tag));
    let bad = TagLine {
        end: Some(Point2::new(f64::NAN, 0.0)),
        corner: None,
    };
    assert!(
        h.p.doc
            .transact("Bad", |t| t.set_tag_line(tag, bad))
            .is_err()
    );
    // It follows its wall again.
    h.edit(|t| t.set_parameter(tag, BuiltIn::FreeEnd, Value::YesNo(false)));
    assert_eq!(path(&h)[2], h.p.doc.anchor(wall).unwrap());

    // Its type says whether the line ends in an arrowhead, which it does not
    // usually.
    let arrow = |h: &Plan| matches!(h.annotation(tag), Some(Annotation::Tag { arrow: true, .. }));
    assert!(!arrow(&h));
    let kind = h.p.doc.type_of(tag).unwrap();
    assert_eq!(h.p.value(kind, BuiltIn::TagArrow), Value::YesNo(false));
    h.edit(|t| t.set_parameter(kind, BuiltIn::TagArrow, Value::YesNo(true)));
    assert!(arrow(&h));
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(
        again.parameter(kind, BuiltIn::TagArrow).unwrap().value,
        Some(Value::YesNo(true))
    );
}

#[test]
fn a_tag_can_be_about_several_things() {
    let mut h = plan();
    let (view, a, b, c) = (h.view, h.walls[0], h.walls[1], h.walls[2]);
    let tag = h.edit(|t| t.create_tag(view, a, AT, false));
    let shown = |h: &Plan| match h.annotation(tag) {
        Some(Annotation::Tag {
            value,
            ends,
            leader,
            ..
        }) => (value, ends, leader),
        other => panic!("{other:?}"),
    };
    let alone = shown(&h).0;
    h.edit(|t| t.toggle_tag_host(tag, b));
    h.edit(|t| t.toggle_tag_host(tag, c));
    let (value, ends, leader) = shown(&h);
    // Walls of one type all say the same, and each has a line.
    assert_eq!(value, alone);
    assert!(leader && ends.iter().map(|e| e.of).eq([a, b, c]));
    assert_eq!(ends[2].anchor, h.p.doc.anchor(c).unwrap());
    assert_eq!(h.p.doc.tagged(view), [a, b, c]);
    // Only once each, and not about something of another kind.
    let level = h.p.l1;
    assert!(
        h.p.doc
            .transact("Bad", |t| t.toggle_tag_host(tag, level))
            .is_err()
    );
    let twice = [h.p.doc.tag_hosts(tag).unwrap()[0]; 2];
    assert!(
        h.p.doc
            .transact("Bad", |t| t.set_tag_hosts(tag, &twice))
            .is_err()
    );

    // One of another type, and it can no longer say what they all are.
    let kind = h.edit(|t| t.duplicate_type(t.type_of(b)?, "Other"));
    h.edit(|t| t.change_type(b, kind));
    assert_eq!(shown(&h).0, Some(Value::Text("<varies>".into())));

    // Bent at one place, however many there are, then not.
    h.edit(|t| t.merge_tag_lines(tag, true));
    assert!(h.p.doc.is_tag_merged(tag));
    h.edit(|t| t.toggle_tag_host(tag, b));
    h.edit(|t| t.toggle_tag_host(tag, b));
    assert!(h.p.doc.is_tag_merged(tag));
    h.edit(|t| t.merge_tag_lines(tag, false));
    assert!(shown(&h).1.iter().all(|e| e.line == TagLine::default()));

    // Copied along with them, it is about the copies.
    let by = Transform::translation(20000.0, 0.0);
    let copies = h.edit(|t| t.copy(&[tag, a, b, c].into(), &by));
    let of = |id: &ElementId| h.p.doc.tag_hosts(*id).ok();
    let hosts = copies.iter().find_map(of).unwrap();
    assert!(
        hosts
            .iter()
            .all(|x| copies.contains(&x.of) && ![a, b, c].contains(&x.of))
    );
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert_eq!(again.tag_hosts(tag), h.p.doc.tag_hosts(tag));

    // It stays until the last of them goes.
    h.edit(|t| t.delete(a));
    let left: Vec<_> =
        h.p.doc
            .tag_hosts(tag)
            .unwrap()
            .iter()
            .map(|x| x.of)
            .collect();
    assert_eq!(left, [c, b]);
    h.edit(|t| t.delete(b));
    assert!(
        h.p.doc
            .transact("Bad", |t| t.toggle_tag_host(tag, c))
            .is_err()
    );
    h.edit(|t| t.delete(c));
    assert!(h.p.doc.tag_hosts(tag).is_err());
}
