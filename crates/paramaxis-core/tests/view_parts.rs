mod common;

use std::collections::BTreeSet;

use common::project;
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

#[test]
fn parts_of_a_view_share_what_is_written() {
    let mut p = project();
    let kind = ViewKind::FloorPlan { level: p.l1 };
    let whole = p.doc.view_of(kind).unwrap();
    let wall = p.wall_to_l2();
    let [left, right] = ["Left", "Right"].map(|name| {
        p.doc
            .transact("Part", |t| t.create_part(whole, name))
            .unwrap()
    });
    assert_eq!(p.doc.view_parts(whole), [left, right]);
    assert_eq!(p.doc.whole_view(left), whole);
    assert_eq!(p.doc.view_of(kind), Some(whole));
    // A part of a part is of the whole.
    let third = p
        .doc
        .transact("Part", |t| t.create_part(left, "Third"))
        .unwrap();
    assert_eq!(p.doc.whole_view(third), whole);

    // Written in one, it is in all of them.
    let tag = p
        .doc
        .transact("Tag", |t| {
            t.create_tag(right, wall, at(4000.0, 500.0), false)
        })
        .unwrap();
    let cloud = Draft::Cloud {
        outline: vec![at(7000.0, 0.0), at(8000.0, 0.0), at(8000.0, 1000.0)],
        revision: None,
        number_at: None,
    };
    let cloud = p
        .doc
        .transact("Cloud", |t| {
            let mut list = t.revisions();
            list.add();
            t.set_revisions(list, &[])?;
            t.create_draft(left, cloud)
        })
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let written = |doc: &Document, view| -> BTreeSet<ElementId> {
        let all = doc.annotations(view, &model).into_iter();
        all.map(|(id, _)| id).collect()
    };
    for view in [whole, left, right, third] {
        assert_eq!(written(&p.doc, view), BTreeSet::from([tag, cloud]));
        assert_eq!(p.doc.tagged(view), [wall]);
    }

    // So is how they look, whichever is changed, but not which part it is.
    p.doc
        .transact("Look", |t| {
            t.set_view_scale(right, 20)?;
            t.set_hidden(left, &BTreeSet::from([wall]), true)?;
            t.set_crop(left, Some([at(0.0, -1000.0), at(5000.0, 3000.0)]))?;
            t.set_crop(right, Some([at(5000.0, -1000.0), at(9000.0, 3000.0)]))
        })
        .unwrap();
    for view in [whole, left, right] {
        assert_eq!(p.doc.view_scale(view), Ok(20));
        assert!(p.doc.hidden_in(view).unwrap().contains(&wall));
    }
    assert_eq!(p.doc.crop(whole), None);
    assert_ne!(p.doc.crop(left), p.doc.crop(right));

    // A sheet has the revisions of the clouds in the part that is on it.
    let sheet = |view| Sheet {
        number: "A1".into(),
        name: "Part".into(),
        viewports: vec![Viewport {
            view: Placed::Plan(view),
            at: at(200.0, 200.0),
            scale: 20,
            part: None,
        }],
        ..Sheet::default()
    };
    assert!(p.doc.clouded(&sheet(left)).is_empty());
    assert_eq!(p.doc.clouded(&sheet(right)).len(), 1);

    // On its own, it goes its own way with a copy of what was there.
    p.doc
        .transact("Own", |t| {
            t.make_independent(right)?;
            t.set_view_scale(right, 50)
        })
        .unwrap();
    assert_eq!(p.doc.whole_view(right), right);
    assert_eq!(p.doc.view_scale(whole), Ok(20));
    let own = written(&p.doc, right);
    assert_eq!(own.len(), 2);
    assert!(own.is_disjoint(&written(&p.doc, whole)));
    assert!(
        p.doc
            .transact("Own", |t| t.make_independent(whole))
            .is_err()
    );

    // The whole takes its parts with it.
    p.doc.transact("Delete", |t| t.delete(whole)).unwrap();
    assert!(p.doc.view_kind(left).is_err() && p.doc.view_kind(third).is_err());
    assert!(p.doc.view_kind(right).is_ok());
}

#[test]
fn matchlines_and_references_join_up_the_parts() {
    let mut p = project();
    let plan = |level| ViewKind::FloorPlan { level };
    let whole = p.doc.view_of(plan(p.l1)).unwrap();
    let above = p.doc.view_of(plan(p.l2)).unwrap();
    let [left, right] = [("Left", 0.0), ("Right", 5000.0)].map(|(name, x)| {
        p.doc
            .transact("Part", |t| {
                let part = t.create_part(whole, name)?;
                t.set_crop(part, Some([at(x, 0.0), at(x + 5000.0, 5000.0)]))?;
                Ok(part)
            })
            .unwrap()
    });
    // Each goes on in the other, wherever in it the note is.
    let middle = at(4900.0, 2000.0);
    assert_eq!(p.doc.next_part(left, middle), Some(right));
    assert_eq!(p.doc.next_part(right, middle), Some(left));
    assert_eq!(p.doc.next_part(above, middle), None);

    let (line, note) = p
        .doc
        .transact("Marks", |t| {
            let points = vec![at(5000.0, 0.0), at(5000.0, 5000.0)];
            let everywhere = true;
            let line = t.create_draft(left, Draft::Matchline { points, everywhere })?;
            let to = Some(Placed::Plan(right));
            let note = t.create_draft(
                left,
                Draft::Reference {
                    at: middle,
                    to,
                    mark: None,
                },
            )?;
            Ok((line, note))
        })
        .unwrap();
    let on = |doc: &Document, view| -> BTreeSet<ElementId> {
        let all = doc.annotations(view, &BuildingModel::new(doc)).into_iter();
        all.map(|(id, _)| id).collect()
    };
    assert_eq!(on(&p.doc, right), BTreeSet::from([line, note]));
    assert_eq!(on(&p.doc, above), BTreeSet::from([line]));
    let says = |doc: &Document| {
        let all = doc.annotations(left, &BuildingModel::new(doc));
        let found = all.into_iter().find(|(id, _)| *id == note);
        match found {
            Some((_, Annotation::Drawn(_, drawn))) => drawn.label.unwrap().1,
            other => panic!("{other:?}"),
        }
    };
    // It has no sheet yet, then one, then that has another number.
    assert_eq!(says(&p.doc), "See Right");
    let mut sheet = Sheet {
        number: "A102".into(),
        name: "Right".into(),
        viewports: vec![Viewport {
            view: Placed::Plan(right),
            at: at(200.0, 200.0),
            scale: 100,
            part: None,
        }],
        ..Sheet::default()
    };
    let id = p
        .doc
        .transact("Sheet", |t| t.create_sheet(sheet.clone()))
        .unwrap();
    assert_eq!(says(&p.doc), "See 1 / A102");
    sheet.number = "A205".into();
    p.doc
        .transact("Number", |t| t.set_sheet(id, sheet))
        .unwrap();
    assert_eq!(says(&p.doc), "See 1 / A205");

    // A copy of the plan has its own note, but the line is on it already.
    let copy = p
        .doc
        .transact("Copy", |t| t.duplicate_view(whole, "Copy", true))
        .unwrap();
    assert_eq!(on(&p.doc, copy).len(), 2);
    assert!(on(&p.doc, copy).contains(&line));
    p.doc
        .transact("Here only", |t| {
            t.set_matchline(line, false)?;
            t.set_reference(note, Some(Placed::Elevation(Facing::North)))
        })
        .unwrap();
    assert!(on(&p.doc, above).is_empty());
    assert!(on(&p.doc, left).contains(&line));
    assert_eq!(says(&p.doc), "See North");
    let wrong = p.doc.transact("No", |t| t.set_matchline(note, true));
    assert!(wrong.is_err());

    // Without what it was to, it says so rather than going.
    p.doc
        .transact("Gone", |t| {
            t.set_reference(note, Some(Placed::Plan(right)))?;
            t.delete(right)
        })
        .unwrap();
    assert_eq!(says(&p.doc), "See ?");
}

#[test]
fn marks_stand_for_views_there_are_already() {
    let mut p = project();
    let view = p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap();
    let north = Side::Facing(Facing::North);
    let (detail, all, on_side) = p
        .doc
        .transact("Marks", |t| {
            let detail = t.create_drafting_view(Some("Eaves"), 10)?;
            let to = Some(Placed::Section(detail));
            let mark = |shape| Draft::Reference {
                at: at(0.0, 0.0),
                to,
                mark: Some(ViewMark {
                    shape,
                    end: at(3000.0, 2000.0),
                }),
            };
            let [a, b, c] = MarkShape::ALL.map(|s| t.create_draft(view, mark(s)));
            let side = t.create_draft_on(north, mark(MarkShape::Callout))?;
            Ok((detail, [a?, b?, c?], side))
        })
        .unwrap();
    let drawn = |doc: &Document, id| {
        let all = doc.annotations(view, &BuildingModel::new(doc));
        let found = all.into_iter().find(|(other, _)| *other == id);
        match found {
            Some((_, Annotation::Drawn(_, drawn))) => drawn,
            other => panic!("{other:?}"),
        }
    };
    let says = |doc: &Document, id| drawn(doc, id).label.unwrap().1;
    assert!(all.iter().all(|id| says(&p.doc, *id) == "Eaves"));
    // An outline is dashed, as the line of a section is, with two arrows that
    // point to its left.
    let outline = drawn(&p.doc, all[0]);
    assert!(outline.lines.len() == 1 && outline.lines[0].1);
    assert!(outline.lines[0].0.contains(&at(3000.0, 0.0)));
    let cut = drawn(&p.doc, all[1]).lines;
    assert_eq!(cut.len(), 3);
    let line = Line2::new(at(0.0, 0.0), at(3000.0, 2000.0));
    assert!(
        cut[1..]
            .iter()
            .all(|(arrow, _)| line.left_of(arrow[1]) > 100.0)
    );
    // It is on the elevation too.
    let shown = p.doc.drawn_on(north, 100.0);
    assert!(shown.iter().any(|(id, ..)| *id == on_side));

    // Where that is on the sheets goes with its name.
    let viewport = Viewport {
        view: Placed::Section(detail),
        at: at(200.0, 200.0),
        scale: 10,
        part: None,
    };
    let sheet = Sheet {
        number: "A500".into(),
        name: "Details".into(),
        viewports: vec![viewport],
        ..Sheet::default()
    };
    p.doc.transact("Sheet", |t| t.create_sheet(sheet)).unwrap();
    assert_eq!(says(&p.doc, all[2]), "Eaves, 1 / A500");

    // They stay when that is deleted, and can be given another.
    p.doc.transact("Delete", |t| t.delete(detail)).unwrap();
    assert_eq!(says(&p.doc, all[0]), "?");
    let to = Some(Placed::Elevation(Facing::South));
    p.doc
        .transact("Refer", |t| t.set_reference(all[0], to))
        .unwrap();
    assert_eq!(says(&p.doc, all[0]), "South");

    // Moving one takes both ends, which can also go their own ways.
    let ends = |doc: &Document, id| match doc.draft(id) {
        Some(Draft::Reference {
            at,
            mark: Some(mark),
            ..
        }) => [*at, mark.end],
        other => panic!("{other:?}"),
    };
    let up = Transform::translation(0.0, 500.0);
    p.doc
        .transact("Move", |t| t.transform(&[all[1]].into(), &up))
        .unwrap();
    assert_eq!(ends(&p.doc, all[1]), [at(0.0, 500.0), at(3000.0, 2500.0)]);
    let [a, b] = [at(100.0, 0.0), at(100.0, 900.0)];
    p.doc
        .transact("Drag", |t| t.move_mark(all[1], a, b))
        .unwrap();
    assert_eq!(ends(&p.doc, all[1]), [a, b]);
    let nothing = p.doc.transact("Drag", |t| t.move_mark(all[1], a, a));
    assert!(nothing.is_err() && ends(&p.doc, all[1]) == [a, b]);

    // One with no size is no mark.
    let flat = Draft::Reference {
        at: at(0.0, 0.0),
        to,
        mark: Some(ViewMark {
            shape: MarkShape::Callout,
            end: at(3000.0, 0.0),
        }),
    };
    let made = p.doc.transact("Flat", |t| t.create_draft(view, flat));
    assert!(made.is_err());
}
