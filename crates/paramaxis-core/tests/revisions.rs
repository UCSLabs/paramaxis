mod common;

use std::collections::BTreeSet;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn cloud(p: &mut Project, view: ElementId) -> Result<ElementId> {
    let outline = vec![at(0.0, 0.0), at(3000.0, 0.0), at(3000.0, 2000.0)];
    let draft = Draft::Cloud {
        outline,
        revision: None,
        number_at: None,
    };
    p.doc.transact("Draw", |t| t.create_draft(view, draft))
}

fn tag(p: &Project, view: ElementId, id: ElementId) -> Option<Drawn> {
    let model = BuildingModel::new(&p.doc);
    let mut all = p.doc.annotations(view, &model).into_iter();
    all.find(|(other, _)| *other == id).map(|(_, a)| match a {
        Annotation::Drawn(_, drawn) => drawn,
        other => panic!("{other:?}"),
    })
}

fn says(p: &Project, view: ElementId, id: ElementId) -> String {
    let drawn = tag(p, view, id).unwrap();
    drawn.label.map_or(String::new(), |(_, says)| says)
}

/// Revisions with these descriptions, all numbered the first way.
fn three() -> Revisions {
    let mut list = Revisions::default();
    for what in ["First", "Second", "Third"] {
        list.add();
        list.all.last_mut().unwrap().description = what.into();
    }
    list
}

fn keep(p: &mut Project, list: &Revisions, merged: &[(u32, u32)]) -> Result<()> {
    let list = list.clone();
    p.doc
        .transact("Revisions", |t| t.set_revisions(list, merged))
}

#[test]
fn numbers_follow_their_pattern() {
    let usual = Numbering::usual();
    let first = |i: usize| [0, 1, 9].map(|n| usual[i].at(n));
    assert_eq!(first(0), ["P01", "P02", "P10"]);
    assert_eq!(first(2), ["1", "2", "10"]);
    let letters = [0, 25, 26, 27, 701, 702].map(|n| usual[3].at(n));
    assert_eq!(letters, ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    let own = Numbering {
        list: vec!["Draft".into(), "Tender".into()],
        ..usual[1].clone()
    };
    assert_eq!([0, 1, 2].map(|n| own.at(n)), ["Draft", "Tender", "C01"]);
    let mut list = three();
    list.all[1].numbering = Some("Letters".into());
    assert_eq!(
        [1, 2, 3].map(|id| list.number(id, |_| true)),
        ["P01", "A", "P02"]
    );
    list.all[1].numbering = None;
    assert_eq!(list.number(2, |_| true), "");
}

#[test]
fn sheets_have_the_revisions_of_their_clouds() {
    let mut p = project();
    let plans = [p.l1, p.l2].map(|level| p.doc.view_of(ViewKind::FloorPlan { level }).unwrap());
    let sheet = |number: &str, view| Sheet {
        number: number.into(),
        name: "Plan".into(),
        viewports: vec![Viewport {
            view: Placed::Plan(view),
            at: at(200.0, 200.0),
            scale: 100,
            part: None,
        }],
        ..Sheet::default()
    };
    let sheets = [("A1", plans[0]), ("A2", plans[1])].map(|(number, view)| {
        let sheet = sheet(number, view);
        p.doc.transact("Sheet", |t| t.create_sheet(sheet)).unwrap()
    });
    let listed = |p: &Project, i: usize| -> Vec<String> {
        let sheet = p.doc.sheet(sheets[i]).unwrap();
        let all = p.doc.sheet_revisions(sheet).into_iter();
        all.map(|r| format!("{} {}", r.number, r.description))
            .collect()
    };
    // Before there are any, a cloud is only a cloud.
    let early = cloud(&mut p, plans[0]).unwrap();
    assert_eq!(p.doc.cloud_revision(early), Some(None));
    assert_eq!(says(&p, plans[0], early), "");
    let mut list = three();
    keep(&mut p, &list, &[]).unwrap();
    // New ones are for the latest.
    let late = cloud(&mut p, plans[1]).unwrap();
    assert_eq!(says(&p, plans[1], late), "P03");
    p.doc
        .transact("First", |t| t.set_cloud_revision(early, Some(1)))
        .unwrap();
    assert_eq!(listed(&p, 0), ["P01 First"]);
    assert_eq!(listed(&p, 1), ["P03 Third"]);
    // One can be on a sheet without a cloud, and typed ones come first.
    p.doc
        .transact("Sheet", |t| {
            let mut sheet = t.sheet(sheets[1])?.clone();
            sheet.revised.insert(2);
            sheet.revisions = "X = Before".into();
            t.set_sheet(sheets[1], sheet)
        })
        .unwrap();
    assert_eq!(listed(&p, 1), ["X Before", "P02 Second", "P03 Third"]);
    // Each sheet counts its own.
    list.per_sheet = true;
    keep(&mut p, &list, &[]).unwrap();
    assert_eq!(listed(&p, 1), ["X Before", "P01 Second", "P02 Third"]);
    assert_eq!(says(&p, plans[1], late), "P02");

    // Once issued, its clouds stay as they are.
    list.all[2].issued = true;
    keep(&mut p, &list, &[]).unwrap();
    let ids = BTreeSet::from([late]);
    let by = Transform::translation(100.0, 0.0);
    let refused = p.doc.transact("Move", |t| t.transform(&ids, &by));
    assert!(matches!(refused, Err(Error::Locked(_))), "{refused:?}");
    assert!(p.doc.transact("Delete", |t| t.delete(late)).is_err());
    let moved = p
        .doc
        .transact("For", |t| t.set_cloud_revision(late, Some(1)));
    assert!(moved.is_err());
    let added = p
        .doc
        .transact("For", |t| t.set_cloud_revision(early, Some(3)));
    assert!(added.is_err());
    // A copy is for one that is still open, as are new ones.
    let copy = p.doc.transact("Copy", |t| t.copy(&ids, &by)).unwrap()[0];
    assert_eq!(p.doc.cloud_revision(copy), Some(Some(2)));
    let new = cloud(&mut p, plans[1]).unwrap();
    assert_eq!(p.doc.cloud_revision(new), Some(Some(2)));

    // Merged, clouds go with it; taken out, they are for none.
    list.all.remove(1);
    keep(&mut p, &list, &[(2, 1)]).unwrap();
    assert_eq!(p.doc.cloud_revision(new), Some(Some(1)));
    assert_eq!(listed(&p, 1), ["X Before", "P01 First", "P02 Third"]);
    list.all.remove(0);
    keep(&mut p, &list, &[]).unwrap();
    assert_eq!(p.doc.cloud_revision(new), Some(None));
    assert_eq!(listed(&p, 1), ["X Before", "P01 Third"]);
    assert!(listed(&p, 0).is_empty());
}

#[test]
fn clouds_show_as_their_revision_says() {
    let mut p = project();
    let view = p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap();
    let mut list = three();
    keep(&mut p, &list, &[]).unwrap();
    let id = cloud(&mut p, view).unwrap();
    let both = tag(&p, view, id).unwrap();
    assert_eq!(both.lines.len(), 2);
    list.all[2].show = CloudShow::Tag;
    list.arc = 4.0;
    keep(&mut p, &list, &[]).unwrap();
    let only = tag(&p, view, id).unwrap();
    assert_eq!((only.lines.len(), only.label), (1, both.label));
    list.all[2].show = CloudShow::None;
    keep(&mut p, &list, &[]).unwrap();
    assert!(tag(&p, view, id).is_none());
    list.all[2].show = CloudShow::Both;
    keep(&mut p, &list, &[]).unwrap();
    let finer = tag(&p, view, id).unwrap();
    assert!(finer.lines[0].0.len() > both.lines[0].0.len());
    // Nonsense is refused.
    for spoil in [
        |l: &mut Revisions| l.arc = f64::NAN,
        |l: &mut Revisions| l.all[0].id = 2,
        |l: &mut Revisions| l.numberings[0].name = "Letters".into(),
    ] {
        let mut bad = list.clone();
        spoil(&mut bad);
        assert!(keep(&mut p, &bad, &[]).is_err());
    }
}

#[test]
fn numbers_of_clouds_go_where_they_are_put() {
    let mut p = project();
    let view = p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap();
    let mut list = three();
    keep(&mut p, &list, &[]).unwrap();
    let id = cloud(&mut p, view).unwrap();
    let usual = tag(&p, view, id).unwrap();
    let put =
        |p: &mut Project, to: Option<Point2>| p.doc.transact("Put", |t| t.set_cloud_number(id, to));
    // Close by it needs no line. Further off it has one, from the nearest edge.
    put(&mut p, Some(at(1500.0, -600.0))).unwrap();
    let near = tag(&p, view, id).unwrap();
    assert_eq!(near.lines.len(), 2);
    assert_eq!(near.label, Some((at(1500.0, -600.0), "P03".into())));
    put(&mut p, Some(at(1500.0, -4000.0))).unwrap();
    let far = tag(&p, view, id).unwrap();
    assert_eq!(far.lines.len(), 3);
    assert_eq!(far.lines[1].0[0], at(1500.0, 0.0));
    let round = &far.lines[2].0;
    assert!(round.iter().all(|q| q.y < -3000.0), "{round:?}");
    // It goes with the cloud, and back by its corner.
    let by = Transform::translation(100.0, 200.0);
    let ids = BTreeSet::from([id]);
    p.doc.transact("Move", |t| t.transform(&ids, &by)).unwrap();
    let moved = tag(&p, view, id).unwrap().label.unwrap().0;
    assert_eq!(moved, at(1600.0, -3800.0));
    assert!(p.doc.is_number_moved(id));
    let back = Transform::translation(-100.0, -200.0);
    p.doc
        .transact("Move", |t| t.transform(&ids, &back))
        .unwrap();
    put(&mut p, None).unwrap();
    assert_eq!(tag(&p, view, id).unwrap(), usual);
    assert!(put(&mut p, Some(at(f64::NAN, 0.0))).is_err());
    // Not once it is issued.
    list.all[2].issued = true;
    keep(&mut p, &list, &[]).unwrap();
    assert!(matches!(
        put(&mut p, Some(at(0.0, 0.0))),
        Err(Error::Locked(_))
    ));
}
