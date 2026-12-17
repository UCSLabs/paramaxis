//! A note block: a schedule of the symbols placed in views.

mod common;

use common::project;
use paramaxis_core::starter::SYMBOLS;
use paramaxis_core::*;

#[test]
fn symbols_in_views_are_listed_in_a_note_block() {
    let mut p = project();
    let entry = SYMBOLS.iter().find(|e| e.name == "Detail Number").unwrap();
    let family = p
        .doc
        .transact("Load", |t| t.load_family_file(entry.file))
        .unwrap();
    let kind = p.doc.types_of(family)[0];
    let number = p.doc.family_parameters(family).into_iter();
    let number = number
        .into_iter()
        .find(|id| p.doc.name(*id) == Ok("Number"))
        .unwrap();
    let plan = p.doc.views()[0].0;
    let block = p
        .doc
        .transact("Notes", |t| {
            for (n, x) in [("2", 0.0), ("1", 1000.0)] {
                let id = t.create_draft(
                    plan,
                    Draft::Sign {
                        kind,
                        at: Point2::new(x, 0.0),
                        turn: 0.0,
                        mirrored: false,
                    },
                )?;
                t.set_parameter(id, number, Value::Text(n.to_string()))?;
            }
            let mut block = Schedule::standard(Category::Symbols);
            block.fields.insert(
                0,
                ScheduleField::new(Column::Parameter(number.into()), "Number"),
            );
            block.sorting = vec![ScheduleSort {
                column: Column::Parameter(number.into()),
                descending: false,
                header: false,
                footer: false,
                blank: false,
            }];
            t.create_schedule(block)
        })
        .unwrap();
    assert_eq!(p.doc.name(block).unwrap(), "Note Block");
    let schedule = p.doc.schedule(block).unwrap().clone();
    let headings: Vec<_> = schedule.fields.iter().map(|f| f.heading.as_str()).collect();
    assert_eq!(headings, ["Number", "Type", "View Name", "Count"]);
    let model = BuildingModel::at(&p.doc, None);
    let rows = p.doc.schedule_rows(block, &model).unwrap();
    let cells: Vec<Vec<String>> = rows
        .iter()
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
        .collect();
    let view = p.doc.name(plan).unwrap().to_string();
    let kind_name = p.doc.name(kind).unwrap().to_string();
    assert_eq!(
        cells,
        [
            ["1", kind_name.as_str(), view.as_str(), "1"],
            ["2", kind_name.as_str(), view.as_str(), "1"]
        ]
    );
    // Which view a note is in is said, not changed, there.
    let first = p.doc.instances_of(kind)[0];
    assert!(p.doc.parameter(first, BuiltIn::ViewName).unwrap().read_only);
}
