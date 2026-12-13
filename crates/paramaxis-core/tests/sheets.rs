//! Sheets and what is on them.

mod common;
use common::*;
use paramaxis_core::*;

fn sheet(number: &str, views: &[Placed]) -> Sheet {
    Sheet {
        number: number.into(),
        name: "Plans".into(),
        viewports: views
            .iter()
            .map(|view| Viewport {
                view: *view,
                at: Point2::new(100.0, 100.0),
                scale: 100,
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn sheets_are_numbered_in_turn() {
    let mut p = project();
    assert_eq!(p.doc.next_sheet_number(), "A101");
    for number in ["A101", "A109"] {
        p.doc
            .transact("Sheet", |t| t.create_sheet(sheet(number, &[])))
            .unwrap();
    }
    assert_eq!(p.doc.next_sheet_number(), "A110");
    let again = p
        .doc
        .transact("Sheet", |t| t.create_sheet(sheet("A101", &[])));
    assert_eq!(again, Err(Error::DuplicateName("A101".into())));
    let blank = p.doc.transact("Sheet", |t| t.create_sheet(sheet("", &[])));
    assert!(blank.is_err());
}

#[test]
fn a_view_goes_on_one_sheet() {
    let mut p = project();
    let plan = Placed::Plan(p.doc.views()[0].0);
    let standard = Schedule::standard(Category::Walls);
    let schedule = p
        .doc
        .transact("Schedule", |t| t.create_schedule(standard))
        .unwrap();
    let schedule = Placed::Schedule(schedule);
    let mut put = |number, views: &[Placed]| {
        p.doc
            .transact("Sheet", |t| t.create_sheet(sheet(number, views)))
    };
    let first = put("1", &[plan, schedule, Placed::Model]).unwrap();
    assert!(put("2", &[plan]).is_err());
    assert!(put("2", &[Placed::Elevation(Facing::North); 2]).is_err());
    put("2", &[schedule, Placed::Model]).unwrap();
    assert_eq!(p.doc.sheet_of(plan), Some(first));
    // Deleting a level takes its plan off.
    let l1 = p.l1;
    p.doc.transact("Delete", |t| t.delete(l1)).unwrap();
    assert_eq!(p.doc.sheet(first).unwrap().viewports.len(), 2);
}

#[test]
fn there_is_one_project() {
    let mut p = project();
    assert_eq!(p.doc.project(), ProjectInfo::default());
    for name in ["One", "Two"] {
        let info = ProjectInfo {
            name: name.into(),
            ..Default::default()
        };
        p.doc.transact("Project", |t| t.set_project(info)).unwrap();
        assert_eq!(p.doc.project().name, name);
    }
    p.doc.undo(1);
    assert_eq!(p.doc.project().name, "One");
}

#[test]
fn the_browser_is_sorted_into_folders() {
    use browse::*;
    let mut p = project();
    for number in ["S2", "A101", "A20", "A3"] {
        let made = p.doc.transact("Sheet", |t| {
            let drawn_by = if number == "A20" { "" } else { "MB" }.into();
            t.create_sheet(Sheet {
                drawn_by,
                ..sheet(number, &[])
            })
        });
        made.unwrap();
    }
    let shown = |p: &Project, by: &Arrangement| {
        fn write(doc: &Document, branches: &[Branch]) -> String {
            let parts = branches.iter().map(|b| match b {
                Branch::Folder(name, inside) => format!("{name}[{}]", write(doc, inside)),
                Branch::Item(item) => doc.fact(*item, Fact::Number),
            });
            parts.collect::<Vec<_>>().join(" ")
        }
        write(&p.doc, &p.doc.arranged(by))
    };
    let mut by = Arrangement::new(Shelf::Sheets, "By letter");
    assert_eq!(shown(&p, &by), "A[A3 A20 A101] S[S2]");
    by.descending = true;
    let drawn = Grouping {
        by: Fact::DrawnBy,
        leading: None,
    };
    by.groups.push(drawn);
    assert_eq!(shown(&p, &by), "A[MB[A101 A3] [A20]] S[MB[S2]]");
    by.rules.push(BrowseRule {
        fact: Fact::Number,
        test: Test::Contains,
        text: " a".into(),
    });
    by.groups.clear();
    assert_eq!(shown(&p, &by), "A101 A20 A3");

    let mut keep = |all: Vec<Arrangement>| {
        let info = ProjectInfo {
            browsing: all,
            ..p.doc.project()
        };
        p.doc.transact("Sort", |t| t.set_project(info))
    };
    by.active = true;
    let other = Arrangement {
        name: "Other".into(),
        ..by.clone()
    };
    assert!(keep(vec![by.clone(), other]).is_err(), "one at a time");
    assert!(keep(vec![by.clone(), by.clone()]).is_err());
    let odd = Arrangement {
        sort: Fact::Level,
        ..by.clone()
    };
    assert!(keep(vec![odd]).is_err(), "a sheet has no level");
    keep(vec![by.clone()]).unwrap();
    assert_eq!(p.doc.arrangement(Shelf::Sheets), Some(by));
    assert_eq!(p.doc.arrangement(Shelf::Views), None);

    // Every view is somewhere, whatever it has nothing to say about.
    let mut views = Arrangement::new(Shelf::Views, "By level");
    views.groups[0].by = Fact::Level;
    let folders = p.doc.arranged(&views);
    let names = folders.iter().map(|b| match b {
        Branch::Folder(name, _) => &name[..],
        Branch::Item(_) => "item",
    });
    assert_eq!(names.collect::<Vec<_>>(), ["L1", "L2", ""]);
}
