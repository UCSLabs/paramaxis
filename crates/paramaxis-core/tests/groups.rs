//! Groups with what is written about them, and groups in files.

mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn plan(doc: &Document, level: ElementId) -> ElementId {
    let mut views = doc.views().into_iter();
    let is_it = |k: ViewKind| matches!(k, ViewKind::FloorPlan { level: l } if l == level);
    views.find(|(_, k)| is_it(*k)).unwrap().0
}

fn tagged(doc: &Document, tag: ElementId) -> Vec<ElementId> {
    doc.tag_hosts(tag)
        .unwrap()
        .into_iter()
        .map(|h| h.of)
        .collect()
}

struct Made {
    p: Project,
    walls: [ElementId; 2],
    tag: ElementId,
    size: ElementId,
    note: ElementId,
    group: ElementId,
}

fn note(words: &str, x: f64, y: f64) -> Note {
    Note::new(at(x, y), words)
}

/// Two walls across from each other, with a tag, a dimension and a few words.
fn made() -> Made {
    let mut p = project();
    let (l1, view) = (p.l1, plan(&p.doc, p.l1));
    let (walls, tag, size, words, group) = p
        .doc
        .transact("Group", |t| {
            let wall = |t: &mut Transaction<'_>, y| {
                let along = line(0.0, y, 4000.0, y);
                let kind = t.default_wall_type();
                t.create_wall(&WallPlacement::new(kind, l1, along, WallExtent::Up(2500.0)))
            };
            let walls = [wall(t, 0.0)?, wall(t, 3000.0)?];
            let tag = t.create_tag(view, walls[0], at(2000.0, -500.0), false)?;
            let ends = walls.map(|w| Reference {
                element: w,
                part: Part::Centre,
            });
            let size = t.create_dimension(view, ends.to_vec(), at(-800.0, 1500.0))?;
            let words = t.create_note(view, note("Cell", 1500.0, 1500.0))?;
            let all = BTreeSet::from([walls[0], walls[1], tag, size, words]);
            Ok((walls, tag, size, words, t.create_group("Cell", &all)?))
        })
        .unwrap();
    Made {
        p,
        walls,
        tag,
        size,
        note: words,
        group,
    }
}

fn group(doc: &Document, id: ElementId) -> (BTreeSet<ElementId>, BTreeSet<ElementId>) {
    let group = doc.group(id).unwrap();
    (group.members().clone(), group.written().clone())
}

#[test]
fn writing_goes_with_each_copy() {
    let mut m = made();
    let doc = &mut m.p.doc;
    assert_eq!(
        group(doc, m.group).1,
        BTreeSet::from([m.tag, m.size, m.note])
    );
    assert_eq!(doc.group_of(m.note), Some(m.group));
    let kind = doc.group(m.group).unwrap().kind;
    let (l1, l2) = (m.p.l1, m.p.l2);
    let place = |doc: &mut Document, level, x| {
        doc.transact("Place", |t| t.place_group(kind, level, at(x, 1500.0)))
            .unwrap()
    };
    for (level, x) in [(l1, 12_000.0), (l2, 2000.0)] {
        let copy = place(doc, level, x);
        let (members, written) = group(doc, copy);
        assert_eq!((members.len(), written.len()), (2, 3));
        let is_tag = |id: &&ElementId| doc.tag_hosts(**id).is_ok_and(|h| !h.is_empty());
        let tag = written.iter().find(is_tag).expect("its own tag");
        let on = PasteOn::Plan(plan(doc, level));
        assert!(doc.tag_at(*tag, on).is_some(), "it is on that plan");
        let about = tagged(doc, *tag);
        assert!(about.iter().all(|id| members.contains(id)), "{about:?}");
    }
    // What is about something else does not.
    let view = plan(doc, l1);
    let lone = doc.transact("Wall", |t| {
        let kind = t.default_wall_type();
        let along = line(0.0, 8000.0, 4000.0, 8000.0);
        let wall = t.create_wall(&WallPlacement::new(kind, l1, along, WallExtent::Up(2500.0)))?;
        t.create_tag(view, wall, at(0.0, 8500.0), false)
    });
    let with = BTreeSet::from([m.tag, lone.unwrap()]);
    assert!(
        doc.transact("No", |t| t.set_group_writing(m.group, &with))
            .is_err()
    );
    let text = doc.to_file();
    assert_eq!(Document::from_file(&text).unwrap().to_file(), text);
    // Words go with the last of what they were written with.
    let walls = m.walls;
    doc.transact("Delete", |t| {
        walls.iter().try_for_each(|w| t.delete(*w).map(drop))
    })
    .unwrap();
    assert!(doc.category(m.note).is_err() && doc.category(m.tag).is_err());
}

#[test]
fn copies_keep_what_is_their_own_when_one_is_edited() {
    let mut m = made();
    let doc = &mut m.p.doc;
    let kind = doc.group(m.group).unwrap().kind;
    let (l1, view) = (m.p.l1, plan(doc, m.p.l1));
    let copy = doc
        .transact("Place", |t| t.place_group(kind, l1, at(12_000.0, 1500.0)))
        .unwrap();
    let theirs: Vec<_> = group(doc, copy).0.into_iter().collect();
    let own = doc
        .transact("Own", |t| {
            t.set_parameter(theirs[0], BuiltIn::Mark, Value::Text("B7".into()))?;
            t.create_tag(view, theirs[0], at(12_000.0, -900.0), false)
        })
        .unwrap();
    let first = doc.next_number();
    doc.transact("Edit", |t| {
        // One wall gets longer, there are more words, and the old ones go.
        t.set_wall_line(m.walls[1], line(0.0, 3000.0, 5000.0, 3000.0))?;
        t.create_note(view, note("More", 1500.0, 1000.0))?;
        t.delete(m.note)?;
        let more = t.writing_about(m.group, first, None);
        assert_eq!(more.len(), 1);
        let all = t.group(m.group)?.written() | &more;
        t.set_group_writing(m.group, &all)?;
        assert_eq!(t.finish_group(m.group)?, 1);
        Ok(())
    })
    .unwrap();
    let (members, written) = group(doc, copy);
    assert_eq!((members.len(), written.len()), (2, 3));
    assert!(members.is_disjoint(&theirs.iter().copied().collect()));
    // Its own tag is on the wall in place of the one that it was on.
    let about = tagged(doc, own);
    assert_eq!(about.len(), 1);
    assert!(members.contains(&about[0]) && !written.contains(&own));
    let mark = doc.parameter(about[0], BuiltIn::Mark).unwrap().value;
    assert_eq!(mark, Some(Value::Text("B7".into())));
}

#[test]
fn groups_go_from_one_project_to_another() {
    let m = made();
    let file = m.p.doc.group_file(m.group).unwrap();
    assert_eq!(file.levels().len(), 2);
    assert_eq!(file.groups().count(), 1);
    let file = Document::from_file(&file.to_file()).unwrap();
    let clip = file.into_group("Other name").unwrap();

    let mut p = project();
    let on = plan(&p.doc, p.l2);
    for (n, name) in ["Cell", "Cell (2)"].into_iter().enumerate() {
        let by = (20_000.0 * n as f64, 0.0);
        p.doc
            .transact("Paste", |t| t.paste(&clip, by, PasteOn::Plan(on)))
            .unwrap();
        let (id, _) = p.doc.groups().last().unwrap();
        assert_eq!(p.doc.name(id), Ok(name));
        let (members, written) = group(&p.doc, id);
        assert_eq!((members.len(), written.len()), (2, 3));
        assert_eq!(p.doc.group(id).unwrap().level, p.l2);
        let kind = p.doc.group(id).unwrap().kind;
        let again = p
            .doc
            .transact("Again", |t| t.place_group(kind, p.l1, at(0.0, -9000.0)));
        assert_eq!(group(&p.doc, again.unwrap()).1.len(), 3);
    }
    let text = p.doc.to_file();
    assert_eq!(Document::from_file(&text).unwrap().to_file(), text);
}

#[test]
fn a_whole_project_can_be_a_group() {
    let mut m = made();
    let (l1, view) = (m.p.l1, plan(&m.p.doc, m.p.l1));
    m.p.doc
        .transact("More", |t| {
            let kind = t.default_wall_type();
            let along = line(0.0, 8000.0, 4000.0, 8000.0);
            let wall =
                t.create_wall(&WallPlacement::new(kind, l1, along, WallExtent::Up(2500.0)))?;
            t.create_tag(view, wall, at(0.0, 8500.0), false)
        })
        .unwrap();
    let clip = m.p.doc.clone().into_group("House").unwrap();
    let mut p = project();
    let on = plan(&p.doc, p.l1);
    p.doc
        .transact("Paste", |t| t.paste(&clip, (0.0, 0.0), PasteOn::Plan(on)))
        .unwrap();
    let (id, _) = p.doc.groups().next().unwrap();
    assert_eq!(p.doc.name(id), Ok("House"));
    let (members, written) = group(&p.doc, id);
    assert_eq!((members.len(), written.len()), (3, 4));
    assert!(Document::new().into_group("Nothing").is_err());
}
