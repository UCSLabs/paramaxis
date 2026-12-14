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
