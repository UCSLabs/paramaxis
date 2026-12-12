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
