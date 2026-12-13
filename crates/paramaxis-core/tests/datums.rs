//! Grids and sections, and how they and levels are named.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

#[test]
fn grid_names_carry_on_from_the_last() {
    let mut p = project();
    let mut x = 0.0;
    let mut add = |name: Option<&str>| {
        x += 1000.0;
        let at = line(x, 0.0, x, 5000.0);
        let id = p.doc.transact("Grid", |t| t.create_grid(name, at)).unwrap();
        p.doc.name(id).unwrap().to_string()
    };
    assert_eq!([add(None), add(None)], ["1", "2"]);
    assert_eq!([add(Some("A")), add(None), add(None)], ["A", "B", "C"]);
    assert_eq!([add(Some("Z")), add(None), add(None)], ["Z", "AA", "AB"]);
    assert_eq!([add(Some("X9")), add(None)], ["X9", "X10"]);
    assert_eq!(p.doc.grids().len(), 10);
    // Levels, grids and sections each have names of their own.
    let same = p.doc.transact("L1", |t| {
        t.create_grid(Some("L1"), line(0.0, 0.0, 9.0, 0.0))
    });
    assert!(same.is_ok());
    let taken = p
        .doc
        .transact("2", |t| t.create_grid(Some("2"), line(0.0, 0.0, 9.0, 0.0)));
    assert_eq!(taken, Err(Error::DuplicateName("2".into())));
}

#[test]
fn grids_move_copy_and_rename() {
    let mut p = project();
    let id = p
        .doc
        .transact("Grid", |t| t.create_grid(None, line(0.0, 0.0, 0.0, 5000.0)))
        .unwrap();
    let ids = BTreeSet::from([id]);
    let right = Transform::translation(3000.0, 0.0);
    let copy = p.doc.transact("Copy", |t| t.copy(&ids, &right)).unwrap()[0];
    assert_eq!(p.doc.name(copy), Ok("2"));
    assert_eq!(p.doc.grids()[1].1, line(3000.0, 0.0, 3000.0, 5000.0));
    p.set(copy, BuiltIn::Name, Value::Text("East".into()))
        .unwrap();
    assert_eq!(p.value(copy, BuiltIn::Name), Value::Text("East".into()));
    assert!(p.set(copy, BuiltIn::Name, Value::Text("1".into())).is_err());
    assert!(p.doc.elevation(id).is_err());
    p.doc.transact("Delete", |t| t.delete(id)).unwrap();
    assert_eq!(p.doc.grids().len(), 1);
}

#[test]
fn sections_flip_and_mirror() {
    let mut p = project();
    let cut = line(0.0, 0.0, 5000.0, 0.0);
    let id = p
        .doc
        .transact("Section", |t| t.create_section(cut, 8000.0))
        .unwrap();
    assert_eq!(p.doc.name(id), Ok("Section 1"));
    assert_eq!(p.doc.section_cut(id), Ok((cut, 8000.0)));
    p.doc.transact("Flip", |t| t.flip_section(id)).unwrap();
    assert_eq!(
        p.doc.section_cut(id).unwrap().0,
        line(5000.0, 0.0, 0.0, 0.0)
    );
    p.doc.undo(1);
    // Mirrored in its own line it must look the other way.
    let mirror = Transform::mirror(cut).unwrap();
    p.doc
        .transact("Mirror", |t| t.transform(&BTreeSet::from([id]), &mirror))
        .unwrap();
    assert_eq!(
        p.doc.section_cut(id).unwrap().0,
        line(5000.0, 0.0, 0.0, 0.0)
    );
    p.set(id, BuiltIn::FarClip, Value::Length(3000.0)).unwrap();
    assert_eq!(p.doc.sections(), [id]);
    for bad in [0.0, -1.0, f64::INFINITY] {
        assert!(p.set(id, BuiltIn::FarClip, Value::Length(bad)).is_err());
    }
}

#[test]
fn reference_planes_are_numbered_moved_and_measured() {
    let mut p = project();
    let made = p.doc.transact("Planes", |t| {
        let first = t.create_reference_plane(None, line(0.0, 0.0, 0.0, 5000.0))?;
        // Copying numbers the copy.
        let right = Transform::translation(3000.0, 0.0);
        Ok([first, t.copy(&BTreeSet::from([first]), &right)?[0]])
    });
    let [a, b] = made.unwrap();
    assert_eq!(
        (p.doc.name(a), p.doc.name(b)),
        (Ok("Plane 1"), Ok("Plane 2"))
    );
    assert_eq!(p.doc.category(a), Ok(Category::ReferencePlanes));
    p.set(b, BuiltIn::Name, Value::Text("Face".into())).unwrap();
    assert!(p.set(a, BuiltIn::Name, Value::Text("Face".into())).is_err());
    // A grid may have the same name.
    let grid = |t: &mut Transaction<'_>| t.create_grid(Some("Face"), line(9.0, 0.0, 9.0, 99.0));
    assert!(p.doc.transact("Grid", grid).is_ok());

    let references = [a, b].map(|element| Reference {
        element,
        part: Part::Centre,
    });
    let measured = |p: &Project| p.doc.measure(&references, Point2::new(0.0, 900.0), None);
    assert_eq!(measured(&p).unwrap().lengths, [3000.0]);
    let turn = |t: &mut Transaction<'_>| {
        t.create_reference_plane(None, line(5.0, 5.0, 5.0, 5.0))
            .map(|_| ())
    };
    assert!(p.doc.transact("No length", turn).is_err());
    p.doc.transact("Delete", |t| t.delete(b)).unwrap();
    assert!(measured(&p).is_none());
    assert_eq!(p.doc.reference_planes().len(), 1);
}

#[test]
fn sections_jog() {
    let mut p = project();
    let cut = line(0.0, 0.0, 9000.0, 0.0);
    let at = Point2::new;
    let mut edit = |f: &dyn Fn(&mut Transaction<'_>) -> Result<()>| p.doc.transact("Edit", f);
    let mut id = None;
    let made = std::cell::Cell::new(None);
    edit(&|t| {
        made.set(Some(t.create_section(cut, 5000.0)?));
        Ok(())
    })
    .unwrap();
    id = id.or(made.get());
    let id = id.unwrap();
    // Split, it stays where it was until a part is dragged.
    edit(&|t| t.split_section(id, at(4000.0, 70.0))).unwrap();
    edit(&|t| t.drag_section(id, 1, at(100.0, 1520.0), 100.0)).unwrap();
    assert!(edit(&|t| t.split_section(id, at(9500.0, 0.0))).is_err());
    // Not further than it sees.
    assert!(edit(&|t| t.drag_section(id, 1, at(0.0, 5000.0), 100.0)).is_err());
    let steps = |doc: &Document| -> Vec<_> {
        let steps = doc.section_steps(id).unwrap().into_iter();
        steps
            .map(|s| [s.from, s.to, s.beyond].map(f64::round))
            .collect()
    };
    assert_eq!(
        steps(&p.doc),
        [[0.0, 4000.0, 0.0], [4000.0, 9000.0, 1500.0]]
    );
    let path = p.doc.section_path(id).unwrap();
    assert_eq!(path[1..3], [at(4000.0, 0.0), at(4000.0, 1500.0)]);
    assert_eq!(p.doc.section_grips(id).unwrap().len(), 6);
    // The jog goes along, but never to the end.
    let mut edit = |f: &dyn Fn(&mut Transaction<'_>) -> Result<()>| p.doc.transact("Edit", f);
    edit(&|t| t.drag_section(id, 2, at(20_000.0, 0.0), 100.0)).unwrap();
    edit(&|t| t.drag_section(id, 2, at(3040.0, 0.0), 100.0)).unwrap();
    assert_eq!(
        steps(&p.doc),
        [[0.0, 3000.0, 0.0], [3000.0, 9000.0, 1500.0]]
    );
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(steps(&again), steps(&p.doc));

    // Looking the other way, it cuts in the same places.
    let was = p.doc.section_path(id).unwrap();
    let same = |doc: &Document, was: &[Point2]| {
        let mut now = doc.section_path(id).unwrap();
        now.reverse();
        let near = |(a, b): (&Point2, &Point2)| (a.x - b.x).hypot(a.y - b.y) < 0.01;
        assert!(now.iter().zip(was).all(near), "{now:?} {was:?}");
    };
    p.doc.transact("Flip", |t| t.flip_section(id)).unwrap();
    same(&p.doc, &was);
    p.doc.undo(1);
    let axis = Transform::mirror(line(0.0, 500.0, 100.0, 500.0)).unwrap();
    let mirrored: Vec<_> = was.iter().map(|q| axis.apply(*q)).collect();
    p.doc
        .transact("Mirror", |t| t.transform(&[id].into(), &axis))
        .unwrap();
    same(&p.doc, &mirrored);
    p.doc.undo(1);

    // Level with its neighbour, a part is one with it again.
    p.doc
        .transact("Drag", |t| t.drag_section(id, 1, at(0.0, 30.0), 100.0))
        .unwrap();
    assert_eq!(steps(&p.doc), [[0.0, 9000.0, 0.0]]);
    assert_eq!(p.doc.section_path(id).unwrap().len(), 2);
}

#[test]
fn the_ends_and_depth_of_sections_are_dragged() {
    let mut p = project();
    let at = Point2::new;
    let id = p
        .doc
        .transact("Section", |t| {
            let id = t.create_section(line(0.0, 0.0, 9000.0, 0.0), 5000.0)?;
            t.split_section(id, at(4000.0, 0.0))?;
            t.drag_section(id, 1, at(0.0, 1500.0), 100.0)?;
            let note = Draft::Text(Note::new(at(2000.0, 500.0), "Here"));
            t.create_draft_on(Side::Section(id), note)?;
            let mut upright = t.upright(Some(Side::Section(id)));
            upright.crop = Some(CropFrame {
                low: [1000.0, 0.0],
                high: [8000.0, 3000.0],
                off: false,
                unseen: false,
            });
            t.set_upright(upright)?;
            Ok(id)
        })
        .unwrap();
    let mut drag = |grip, x, y| {
        let done = p
            .doc
            .transact("Drag", |t| t.drag_section(id, grip, at(x, y), 100.0));
        done.unwrap();
    };
    // Two parts and a jog, then the start, the end and the depth.
    drag(3, -1020.0, 700.0);
    drag(4, 12_030.0, 0.0);
    drag(5, 0.0, 7960.0);
    let steps = p.doc.section_steps(id).unwrap();
    let steps: Vec<_> = steps.iter().map(|s| [s.from, s.to, s.beyond]).collect();
    assert_eq!(steps, [[0.0, 5000.0, 0.0], [5000.0, 13_000.0, 1500.0]]);
    let (cut, depth) = p.doc.section_cut(id).unwrap();
    assert_eq!((cut.start, cut.end), (at(-1000.0, 0.0), at(12_000.0, 0.0)));
    assert_eq!(depth, 8000.0);
    assert_eq!(p.doc.section_reach(id).unwrap()[1], at(-1000.0, 8000.0));
    // What is on it has not moved in the building.
    let drawn = p.doc.drawn_on(Side::Section(id), 100.0);
    assert_eq!(drawn[0].2.note.as_ref().unwrap().note.at, at(3000.0, 500.0));
    let crop = p.doc.upright(Some(Side::Section(id))).crop.unwrap();
    assert_eq!((crop.low[0], crop.high[0]), (2000.0, 9000.0));
    // Never past the jog, nor nearer than what it cuts.
    let mut drag = |grip, x, y| {
        let done = p
            .doc
            .transact("Drag", |t| t.drag_section(id, grip, at(x, y), 100.0));
        done.unwrap();
    };
    drag(3, 8000.0, 0.0);
    drag(4, 0.0, 0.0);
    drag(5, 0.0, -500.0);
    let (cut, depth) = p.doc.section_cut(id).unwrap();
    assert_eq!((cut.start, cut.end), (at(3900.0, 0.0), at(4100.0, 0.0)));
    assert_eq!(depth, 1600.0);
}
