mod common;

use common::project;
use paramaxis_core::*;

fn field(b: BuiltIn) -> ScheduleField {
    ScheduleField::new(Column::Parameter(b.into()), b.name())
}

fn by(b: BuiltIn) -> ScheduleSort {
    ScheduleSort {
        column: Column::Parameter(b.into()),
        descending: false,
        header: false,
        footer: false,
        blank: false,
    }
}

#[test]
fn sheets_and_views_are_listed() {
    let mut p = project();
    let plan = p.doc.views()[0].0;
    let (sheets, views) = p
        .doc
        .transact("Lists", |t| {
            t.create_sheet(Sheet {
                number: "A102".into(),
                name: "Sections".into(),
                drawn_by: "MB".into(),
                ..Default::default()
            })?;
            t.create_sheet(Sheet {
                number: "A101".into(),
                name: "Plans".into(),
                viewports: vec![Viewport {
                    view: Placed::Plan(plan),
                    at: Point2::new(200.0, 150.0),
                    scale: 100,
                    part: None,
                }],
                ..Default::default()
            })?;
            let sheets = t.create_schedule(Schedule {
                name: "Drawing List".into(),
                fields: [BuiltIn::SheetNumber, BuiltIn::SheetName, BuiltIn::DrawnBy]
                    .map(field)
                    .into(),
                sorting: vec![by(BuiltIn::SheetNumber)],
                ..Schedule::standard(Category::Sheets)
            })?;
            let views = t.create_schedule(Schedule {
                name: "Views".into(),
                fields: [
                    BuiltIn::ViewName,
                    BuiltIn::ViewType,
                    BuiltIn::ViewScale,
                    BuiltIn::SheetNumber,
                    BuiltIn::SheetName,
                ]
                .map(field)
                .into(),
                filters: vec![ScheduleFilter {
                    column: Column::Parameter(BuiltIn::SheetNumber.into()),
                    test: Test::HasValue,
                    value: Value::Text(String::new()),
                }],
                ..Schedule::standard(Category::Views)
            })?;
            Ok((sheets, views))
        })
        .unwrap();
    // Neither families nor types: views and sheets have none.
    let columns = p.doc.schedule_columns(Category::Sheets);
    assert!(
        !columns
            .iter()
            .any(|(c, ..)| matches!(c, Column::Family | Column::Type))
    );
    assert!(columns.iter().any(|(_, name, _)| name == "Sheet Number"));

    let model = BuildingModel::at(&p.doc, None);
    let table = |id| -> Vec<Vec<String>> {
        let schedule = p.doc.schedule(id).unwrap().clone();
        let rows = p.doc.schedule_rows(id, &model).unwrap();
        rows.iter()
            .filter_map(|row| match row {
                ScheduleRow::Elements(ids) => Some(ids.clone()),
                _ => None,
            })
            .map(|ids| {
                let cells = schedule.fields.iter().map(|f| {
                    let value = p.doc.schedule_value(&ids, f.column, false, &model);
                    value.map(|v| p.doc.in_words(&v)).unwrap_or_default()
                });
                cells.collect()
            })
            .collect()
    };
    assert_eq!(
        table(sheets),
        [["A101", "Plans", ""], ["A102", "Sections", "MB"]]
    );
    // Only the plan on a sheet passes, and says which sheet.
    let name = p.doc.name(plan).unwrap().to_string();
    assert_eq!(
        table(views),
        [[name.as_str(), "Floor Plans", "1 : 100", "A101", "Plans"]]
    );
    // Sheets are renumbered and views renamed from a list; what is worked out is not.
    let a102 = p
        .doc
        .sheets()
        .into_iter()
        .find(|s| p.doc.sheet(*s).unwrap().number == "A102");
    let a102 = a102.unwrap();
    let text = |t: &str| Value::Text(t.to_string());
    p.doc
        .transact("Edit", |t| {
            t.set_parameter(a102, BuiltIn::SheetNumber, text("A100"))?;
            t.set_parameter(plan, BuiltIn::ViewName, text("Ground"))
        })
        .unwrap();
    assert_eq!(p.doc.sheet(a102).unwrap().number, "A100");
    assert_eq!(p.doc.name(plan).unwrap(), "Ground");
    assert!(p.doc.parameter(plan, BuiltIn::ViewScale).unwrap().read_only);
    let refused = p.doc.transact("Edit", |t| {
        t.set_parameter(plan, BuiltIn::SheetNumber, text("X"))
    });
    assert!(refused.is_err());
    let model = BuildingModel::at(&p.doc, None);
    let first = p.doc.schedule_rows(sheets, &model).unwrap();
    assert_eq!(first[0], ScheduleRow::Elements(vec![a102]), "sorted again");

    // Lists come back from a file as they were.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(
        again.schedule(sheets).unwrap(),
        p.doc.schedule(sheets).unwrap()
    );
}
