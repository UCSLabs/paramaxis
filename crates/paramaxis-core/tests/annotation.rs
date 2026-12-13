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
    // What it points to goes with it.
    let up = Transform::translation(0.0, 100.0);
    h.edit(|t| t.transform(&BTreeSet::from([id]), &up));
    assert_eq!(h.p.doc.note(id).unwrap().leader[0].y, 100.0);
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
