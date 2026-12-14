//! Tags that keep off each other and off other writing.

mod common;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// Posts close together, each with a tag on it in plan.
fn posts(p: &mut Project, places: &[(f64, f64)]) -> (ElementId, Vec<ElementId>) {
    let plan = p.doc.views()[0].0;
    let (l1, l2) = (p.l1, p.l2);
    let tags = p.doc.transact("Posts", |t| {
        let kind = t.types_in(Category::StructuralColumns)[0];
        let top = TopConstraint::Level {
            level: l2,
            offset: 0.0,
        };
        let mut tags = vec![];
        for (x, y) in places {
            let post = t.create_post(kind, l1, top, at(*x, *y), 0.0)?;
            t.set_parameter(post, BuiltIn::Mark, Value::Text(format!("C{}", tags.len())))?;
            tags.push(t.create_tag(plan, post, at(*x, *y), false)?);
        }
        Ok(tags)
    });
    (plan, tags.unwrap())
}

fn arrange(p: &mut Project, on: PasteOn, tags: &[ElementId]) -> TagsApart {
    let model = BuildingModel::new(&p.doc);
    let tags = tags.iter().copied().collect();
    p.doc
        .transact("Arrange", |t| t.keep_tags_apart(on, &tags, &model))
        .unwrap()
}

fn places(p: &Project, on: PasteOn, tags: &[ElementId]) -> Vec<Point2> {
    tags.iter().map(|t| p.doc.tag_at(*t, on).unwrap()).collect()
}

fn nearest(places: &[Point2]) -> f64 {
    let pairs = places.iter().enumerate();
    let pairs = pairs.flat_map(|(i, a)| {
        places[..i]
            .iter()
            .map(move |b| (a.x - b.x).hypot(a.y - b.y))
    });
    pairs.fold(f64::MAX, f64::min)
}

#[test]
fn only_tags_in_the_way_are_moved() {
    let mut p = project();
    // Three that cover each other at 1:100, and one well away.
    let all = [(0.0, 0.0), (250.0, 0.0), (0.0, 250.0), (9000.0, 0.0)];
    let (plan, tags) = posts(&mut p, &all);
    let on = PasteOn::Plan(plan);
    let before = places(&p, on, &tags);
    let done = arrange(&mut p, on, &tags);
    assert_eq!(done, TagsApart { moved: 2, left: 0 });
    let after = places(&p, on, &tags);
    assert_eq!(after[3], before[3]);
    assert!(nearest(&after) > 500.0, "{after:?}");
    // Not far, so they have no lines.
    for (a, b) in before.iter().zip(&after) {
        assert!((a.x - b.x).hypot(a.y - b.y) < 1100.0);
        assert_eq!(p.value(tags[0], BuiltIn::Leader), Value::YesNo(false));
    }
    // There is nothing more to do.
    assert_eq!(arrange(&mut p, on, &tags), TagsApart::default());
    // One undo puts them back.
    p.doc.undo(1);
    assert_eq!(places(&p, on, &tags), before);
}

#[test]
fn tags_keep_off_other_writing_and_stay_when_they_are_held() {
    let mut p = project();
    let (plan, tags) = posts(&mut p, &[(0.0, 0.0), (6000.0, 0.0), (6100.0, 0.0)]);
    let on = PasteOn::Plan(plan);
    let before = places(&p, on, &tags);
    p.doc
        .transact("Hold", |t| {
            let mut note = Note::new(at(-2500.0, 0.0), "Columns to be cased in plasterboard");
            note.align = TextAlign::Left;
            t.create_note(plan, note)?;
            t.set_pinned(&tags[1..].iter().copied().collect(), true)
        })
        .unwrap();
    let done = arrange(&mut p, on, &tags);
    assert_eq!(done, TagsApart { moved: 1, left: 0 });
    let after = places(&p, on, &tags);
    assert!((after[0].y - before[0].y).abs() > 400.0, "{after:?}");
    assert_eq!(after[1..], before[1..]);
}

#[test]
fn those_that_go_far_have_lines() {
    let mut p = project();
    let many: Vec<_> = (0..30)
        .map(|i| (f64::from(i % 8) * 60.0, f64::from(i / 8) * 60.0))
        .collect();
    let (plan, tags) = posts(&mut p, &many);
    let on = PasteOn::Plan(plan);
    let before = places(&p, on, &tags);
    let done = arrange(&mut p, on, &tags);
    assert_eq!(done.left, 0, "{done:?}");
    let after = places(&p, on, &tags);
    assert!(nearest(&after) > 490.0, "{}", nearest(&after));
    let mut lines = 0;
    for ((tag, a), b) in tags.iter().zip(&before).zip(&after) {
        let far = (a.x - b.x).hypot(a.y - b.y);
        match p.value(*tag, BuiltIn::Leader) == Value::YesNo(true) {
            true => {
                lines += 1;
                assert!(far > 700.0, "{far}");
            }
            false => assert!(far < 2800.0, "{far}"),
        }
    }
    assert!(lines > 5 && lines < 30, "{lines}");
}

#[test]
fn tags_on_elevations_keep_apart_too() {
    let mut p = project();
    let (_, _) = posts(&mut p, &[(0.0, 0.0), (200.0, 0.0)]);
    let side = Side::Facing(Facing::South);
    let on = PasteOn::Side(side);
    let posts = p
        .doc
        .instances_of(p.doc.types_in(Category::StructuralColumns)[0]);
    let made = p.doc.transact("Tags", |t| {
        let tag = |target: &ElementId| {
            t.create_draft_on(
                side,
                Draft::Tag {
                    target: *target,
                    at: at(100.0, 1500.0),
                    leader: false,
                    turn: TagTurn::Vertical,
                    line: TagLine::default(),
                    also: vec![],
                },
            )
        };
        posts.iter().map(tag).collect::<Result<Vec<_>>>()
    });
    let tags = made.unwrap();
    assert_eq!(p.doc.tags_on(on), tags);
    assert_eq!(arrange(&mut p, on, &tags).moved, 1);
    let after = places(&p, on, &tags);
    assert!(nearest(&after) > 400.0, "{after:?}");
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert!(again.same_contents(&p.doc));
}
