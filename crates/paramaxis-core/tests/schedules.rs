//! Schedules.

mod common;
use common::*;
use paramaxis_core::*;

fn column(b: BuiltIn) -> Column {
    Column::Parameter(b.into())
}

fn sort(column: Column) -> ScheduleSort {
    ScheduleSort {
        column,
        descending: false,
        header: false,
        footer: false,
        blank: false,
    }
}

fn filter(column: Column, test: Test, value: Value) -> ScheduleFilter {
    ScheduleFilter {
        column,
        test,
        value,
    }
}

struct House {
    p: Project,
    walls: Vec<ElementId>,
    id: ElementId,
}

/// Walls 1 to 4 m long, 3 m high, marked W10, W9, W2 and not at all. The
/// first two are on L1 and the others on L2.
fn house() -> House {
    let mut p = project();
    let walls: Vec<_> = [(1, "W10"), (2, "W9"), (3, "W2"), (4, "")]
        .into_iter()
        .map(|(n, mark)| {
            let mut placement = p.placement(WallExtent::Up(3000.0));
            let y = f64::from(n) * 2000.0;
            placement.line = line(0.0, y, f64::from(n) * 1000.0, y);
            if n > 2 {
                placement.level = p.l2;
            }
            let wall = p.wall(&placement);
            p.set(wall, BuiltIn::Mark, Value::Text(mark.into()))
                .unwrap();
            wall
        })
        .collect();
    let standard = Schedule::standard(Category::Walls);
    let id = p
        .doc
        .transact("New", |t| t.create_schedule(standard))
        .unwrap();
    House { p, walls, id }
}

impl House {
    fn set(&mut self, edit: impl FnOnce(&mut Schedule)) {
        let mut schedule = self.p.doc.schedule(self.id).unwrap().clone();
        edit(&mut schedule);
        let id = self.id;
        self.p
            .doc
            .transact("Edit", |t| t.set_schedule(id, schedule))
            .unwrap();
    }

    fn rows(&self) -> Vec<ScheduleRow> {
        let model = BuildingModel::new(&self.p.doc);
        self.p.doc.schedule_rows(self.id, &model).unwrap()
    }

    /// Which walls are listed, numbered from 1.
    fn listed(&self) -> Vec<usize> {
        let number = |id: &ElementId| self.walls.iter().position(|w| w == id).unwrap() + 1;
        let rows = self.rows();
        let elements = rows.iter().filter_map(|r| match r {
            ScheduleRow::Elements(ids) => Some(number(&ids[0])),
            _ => None,
        });
        elements.collect()
    }
}

#[test]
fn every_category_has_a_standard_schedule_with_columns_it_offers() {
    let doc = Document::new();
    for &category in Category::ALL {
        let offered = doc.schedule_columns(category);
        for field in Schedule::standard(category).fields {
            assert!(
                offered.iter().any(|(c, _, _)| *c == field.column),
                "{category:?} {}",
                field.heading
            );
        }
    }
}

#[test]
fn values_come_from_elements_and_their_types() {
    let h = house();
    let model = BuildingModel::new(&h.p.doc);
    let value = |ids: &[ElementId], c, total| h.p.doc.schedule_value(ids, c, total, &model);
    let one = &h.walls[..1];
    assert_eq!(
        value(one, column(BuiltIn::Length), false),
        Some(Value::Length(1000.0))
    );
    assert_eq!(
        value(one, column(BuiltIn::Width), false),
        Some(Value::Length(200.0))
    );
    assert_eq!(
        value(one, Column::Family, false),
        Some(Value::Text("Basic Wall".into()))
    );
    let all = &h.walls[..];
    assert_eq!(
        value(all, column(BuiltIn::Length), false),
        None,
        "they differ"
    );
    assert_eq!(
        value(all, column(BuiltIn::Length), true),
        Some(Value::Length(10_000.0))
    );
    assert_eq!(
        value(all, column(BuiltIn::Width), false),
        Some(Value::Length(200.0))
    );
    assert_eq!(value(all, Column::Count, false), Some(Value::Integer(4)));
}

#[test]
fn sorting_is_stable_and_natural() {
    let mut h = house();
    assert_eq!(h.listed(), [1, 2, 3, 4]);
    h.set(|s| s.sorting = vec![sort(column(BuiltIn::Mark))]);
    assert_eq!(h.listed(), [4, 3, 2, 1], "blank, W2, W9, W10");
    h.set(|s| {
        s.sorting = vec![
            sort(column(BuiltIn::BaseConstraint)),
            sort(column(BuiltIn::Length)),
        ];
        s.sorting[0].descending = true;
    });
    assert_eq!(h.listed(), [3, 4, 1, 2]);
}

#[test]
fn filters_combine() {
    let mut h = house();
    let length = |test, v| filter(column(BuiltIn::Length), test, Value::Length(v));
    let mark = |test, v: &str| filter(column(BuiltIn::Mark), test, Value::Text(v.into()));
    let level = filter(
        column(BuiltIn::BaseConstraint),
        Test::Equals,
        Value::Text("l2".into()),
    );
    for (filters, expected) in [
        (vec![length(Test::Greater, 2000.0)], vec![3, 4]),
        (vec![length(Test::GreaterOrEqual, 2000.0)], vec![2, 3, 4]),
        (vec![length(Test::Less, 2000.0)], vec![1]),
        (vec![length(Test::LessOrEqual, 2000.0)], vec![1, 2]),
        (vec![length(Test::Equals, 2000.0)], vec![2]),
        (vec![length(Test::DoesNotEqual, 2000.0)], vec![1, 3, 4]),
        (vec![mark(Test::Contains, "1")], vec![1]),
        (vec![mark(Test::DoesNotContain, "1")], vec![2, 3, 4]),
        (vec![mark(Test::BeginsWith, "w")], vec![1, 2, 3]),
        (vec![mark(Test::EndsWith, "9")], vec![2]),
        (vec![mark(Test::HasValue, "")], vec![1, 2, 3]),
        (vec![mark(Test::HasNoValue, "")], vec![4]),
        (vec![level.clone()], vec![3, 4]),
        (vec![level, length(Test::Less, 4000.0)], vec![3]),
    ] {
        let name = format!("{:?}", filters[0].test);
        h.set(|s| s.filters = filters);
        assert_eq!(h.listed(), expected, "{name}");
    }
}

#[test]
fn groups_have_headers_footers_and_totals() {
    let mut h = house();
    h.set(|s| {
        s.sorting = vec![sort(column(BuiltIn::BaseConstraint))];
        s.sorting[0].header = true;
        s.sorting[0].footer = true;
        s.grand_total = true;
    });
    let rows = h.rows();
    assert_eq!(rows.len(), 9);
    assert_eq!(rows[0], ScheduleRow::Header("L1".into()));
    let ScheduleRow::Footer {
        title,
        count,
        totals,
    } = &rows[3]
    else {
        panic!("{:?}", rows[3]);
    };
    assert_eq!((title.as_str(), *count), ("L1", 2));
    // Length and area have totals, and the mark does not.
    assert_eq!(totals[0], None);
    assert_eq!(totals[3], Some(Value::Length(3000.0)));
    assert_eq!(totals[5], Some(Value::Area(9e6)));
    let ScheduleRow::Footer { count, totals, .. } = &rows[8] else {
        panic!("{:?}", rows[8]);
    };
    assert_eq!((*count, &totals[3]), (4, &Some(Value::Length(10_000.0))));
}

#[test]
fn groups_can_have_an_empty_row_between_them() {
    let mut h = house();
    let empty = |h: &House| -> Vec<usize> {
        let rows = h.rows().into_iter().enumerate();
        let blank = rows.filter(|(_, r)| *r == ScheduleRow::Blank);
        blank.map(|(i, _)| i).collect()
    };
    h.set(|s| {
        s.sorting = vec![
            sort(column(BuiltIn::BaseConstraint)),
            sort(column(BuiltIn::Mark)),
        ];
        s.sorting[0].blank = true;
    });
    // Not after the last, unless something else comes there.
    assert_eq!((h.rows().len(), empty(&h)), (5, vec![2]));
    h.set(|s| s.grand_total = true);
    assert_eq!((h.rows().len(), empty(&h)), (7, vec![2, 5]));
    // Two groups that end together have one between them.
    h.set(|s| s.sorting[1].blank = true);
    assert_eq!((h.rows().len(), empty(&h)), (9, vec![1, 3, 5, 7]));
}

#[test]
fn parts_of_a_schedule_have_every_row_once() {
    let some = || ScheduleRow::Elements(vec![]);
    let head = || ScheduleRow::Header("Doors".into());
    let rows = |nth, of, all: &[ScheduleRow]| SchedulePart { nth, of }.rows(all);
    let plain: Vec<_> = (0..10).map(|_| some()).collect();
    let thirds = [1, 2, 3].map(|n| rows(n, 3, &plain));
    assert_eq!(thirds, [0..4, 4..7, 7..10]);
    // A heading stays with what is under it, and no part starts or ends empty.
    let grouped = [
        head(),
        some(),
        some(),
        ScheduleRow::Blank,
        head(),
        some(),
        some(),
        some(),
        some(),
        some(),
    ];
    assert_eq!([1, 2].map(|n| rows(n, 2, &grouped)), [0..3, 4..10]);
    // More parts than rows leave some with nothing.
    let few = [1, 2, 3, 4].map(|n| rows(n, 4, &plain[..2]).len());
    assert_eq!(few.iter().sum::<usize>(), 2);

    let mut h = house();
    let place = |h: &mut House, view, nth, of| {
        let part = Some(SchedulePart { nth, of });
        let viewport = Viewport {
            view,
            at: Point2::new(20.0, 200.0),
            scale: 100,
            part,
        };
        let sheet = Sheet {
            number: format!("{nth}{of}"),
            name: "Walls".into(),
            viewports: vec![viewport],
            ..Default::default()
        };
        h.p.doc.transact("Sheet", |t| t.create_sheet(sheet))
    };
    let table = Placed::Schedule(h.id);
    assert!(place(&mut h, table, 2, 3).is_ok());
    for (view, nth, of) in [
        (table, 4, 3),
        (table, 0, 3),
        (table, 1, 1),
        (table, 1, 13),
        (Placed::Model, 1, 2),
    ] {
        assert!(place(&mut h, view, nth, of).is_err(), "{nth} {of}");
    }
}

#[test]
fn columns_are_neither_too_narrow_nor_too_wide() {
    let mut h = house();
    for (width, is_fine) in [(4.0, true), (500.0, true), (3.9, false), (f64::NAN, false)] {
        let mut schedule = h.p.doc.schedule(h.id).unwrap().clone();
        schedule.fields[1].width = Some(width);
        let id = h.id;
        let set = h.p.doc.transact("Width", |t| t.set_schedule(id, schedule));
        assert_eq!(set.is_ok(), is_fine, "{width}");
    }
}

#[test]
fn alike_elements_share_a_row_when_not_itemized() {
    let mut h = house();
    h.set(|s| {
        s.itemize = false;
        s.sorting = vec![sort(column(BuiltIn::BaseConstraint))];
    });
    assert_eq!(
        h.rows(),
        [
            ScheduleRow::Elements(h.walls[..2].to_vec()),
            ScheduleRow::Elements(h.walls[2..].to_vec()),
        ]
    );
    h.set(|s| s.sorting.clear());
    assert_eq!(h.rows(), [ScheduleRow::Elements(h.walls.clone())]);
}

#[test]
fn schedules_follow_the_model_and_their_parameters() {
    let mut h = house();
    let zone =
        h.p.doc
            .transact("Zone", |t| {
                let def = NewParameter::new("Zone", DataType::Text, ParameterScope::Instance);
                t.add_project_parameter(def, &[Category::Walls])
            })
            .unwrap();
    let by_zone = Column::Parameter(zone.into());
    assert!(
        h.p.doc
            .schedule_columns(Category::Walls)
            .iter()
            .any(|(c, _, _)| *c == by_zone)
    );
    assert!(
        !h.p.doc
            .schedule_columns(Category::Doors)
            .iter()
            .any(|(c, _, _)| *c == by_zone)
    );
    h.set(|s| {
        s.filters = vec![filter(by_zone, Test::Equals, Value::Text("A".into()))];
        s.sorting = vec![sort(by_zone)];
    });
    assert!(h.listed().is_empty());
    let wall = h.walls[2];
    h.p.set(wall, zone, Value::Text("A".into())).unwrap();
    assert_eq!(h.listed(), [3]);
    h.p.doc.transact("Delete", |t| t.delete(zone)).unwrap();
    let schedule = h.p.doc.schedule(h.id).unwrap();
    assert!(schedule.filters.is_empty() && schedule.sorting.is_empty());
    assert_eq!(h.listed(), [1, 2, 3, 4]);
    h.p.doc.undo(1);
    assert_eq!(h.listed(), [3]);
}

#[test]
fn names_are_unique_and_rules_limited() {
    let mut h = house();
    let standard = || Schedule::standard(Category::Walls);
    let again = h.p.doc.transact("Again", |t| t.create_schedule(standard()));
    assert_eq!(again, Err(Error::DuplicateName("Wall Schedule".into())));
    let many = Schedule {
        name: "Many".into(),
        sorting: vec![sort(Column::Type); 9],
        ..standard()
    };
    assert!(
        h.p.doc
            .transact("Many", |t| t.create_schedule(many))
            .is_err()
    );
    let id = h.id;
    assert_eq!(h.p.doc.name(id), Ok("Wall Schedule"));
    h.p.doc.transact("Delete", |t| t.delete(id)).unwrap();
    assert!(h.p.doc.schedules().is_empty());
}

fn calculated(h: &mut House, formula: &str) -> Result<usize> {
    let mut schedule = h.p.doc.schedule(h.id).unwrap().clone();
    schedule.calculations.push(Calculation::new(formula));
    let n = schedule.calculations.len() - 1;
    schedule.fields.push(ScheduleField {
        total: true,
        ..ScheduleField::new(Column::Calculated(n), formula)
    });
    let id = h.id;
    h.p.doc
        .transact("Edit", |t| t.set_schedule(id, schedule))
        .map(|()| n)
}

#[test]
fn columns_are_worked_out_from_others() {
    let mut h = house();
    let cost = calculated(&mut h, "Length * 3 + 1 m").unwrap();
    calculated(&mut h, "if(Length > 2500 mm, 1, 0)").unwrap();
    calculated(&mut h, "{Mark}: {Type}, {Length}").unwrap();
    for bad in ["Length + 1", "Nothing * 2", "{Nothing}", "{Mark", ""] {
        assert!(calculated(&mut h, bad).is_err(), "{bad}");
    }
    let model = BuildingModel::new(&h.p.doc);
    let schedule = h.p.doc.schedule(h.id).unwrap().clone();
    let worked = h.p.doc.schedule_worked(&schedule, &[], &model);
    let cell = |field: usize, ids: &[ElementId]| {
        h.p.doc
            .schedule_cell(&schedule, &schedule.fields[7 + field], ids, &model, &worked)
    };
    assert_eq!(cell(0, &h.walls[..1]), Some(Value::Length(4000.0)));
    assert_eq!(cell(1, &h.walls[..1]), Some(Value::Number(0.0)));
    assert_eq!(cell(1, &h.walls[2..3]), Some(Value::Number(1.0)));
    let text = Value::Text("W10: Generic - 200mm, 1000 mm".into());
    assert_eq!(cell(2, &h.walls[..1]), Some(text));
    assert_eq!(cell(0, &h.walls), Some(Value::Length(34_000.0)));
    let kinds: Vec<_> =
        h.p.doc
            .columns_of(&schedule)
            .into_iter()
            .rev()
            .take(3)
            .collect();
    let kinds: Vec<_> = kinds.iter().rev().map(|(_, _, kind)| *kind).collect();
    assert_eq!(kinds, [DataType::Length, DataType::Number, DataType::Text]);

    // They can be sorted and filtered by, and added up.
    h.set(|s| {
        s.sorting = vec![ScheduleSort {
            descending: true,
            ..sort(Column::Calculated(cost))
        }];
        s.filters = vec![filter(
            Column::Calculated(cost),
            Test::Greater,
            Value::Length(5000.0),
        )];
        s.grand_total = true;
    });
    let rows = h.rows();
    let [w2, w3, w4] = [h.walls[1], h.walls[2], h.walls[3]];
    assert_eq!(
        rows[..3],
        [w4, w3, w2].map(|w| ScheduleRow::Elements(vec![w]))
    );
    let ScheduleRow::Footer { totals, .. } = &rows[3] else {
        panic!("{rows:?}");
    };
    assert_eq!(totals[7], Some(Value::Length(30_000.0)));
}

#[test]
fn cells_can_be_picked_out() {
    let mut h = house();
    let red = Color {
        r: 250,
        g: 200,
        b: 200,
    };
    h.set(|s| {
        s.fields[3].highlight = Some(Highlight {
            test: Test::Less,
            value: Value::Length(1500.0),
            color: red,
        });
    });
    let model = BuildingModel::new(&h.p.doc);
    let schedule = h.p.doc.schedule(h.id).unwrap();
    let field = &schedule.fields[3];
    let worked = h.p.doc.schedule_worked(schedule, &[], &model);
    let colors: Vec<_> = h
        .walls
        .iter()
        .map(|w| {
            let value =
                h.p.doc
                    .schedule_cell(schedule, field, &[*w], &model, &worked);
            h.p.doc.highlight_of(field, value.as_ref())
        })
        .collect();
    assert_eq!(colors, [Some(red), None, None, None]);
}

#[test]
fn losing_a_parameter_leaves_the_file_usable() {
    let mut h = house();
    let cost = h.p.doc.transact("Cost", |t| {
        let def = NewParameter::new("Rate", DataType::Number, ParameterScope::Instance);
        t.add_project_parameter(def, &[Category::Walls])
    });
    let cost = cost.unwrap();
    h.p.set(h.walls[0], cost, Value::Number(2.0)).unwrap();
    let n = calculated(&mut h, "Rate * 10").unwrap();
    h.p.doc.transact("Delete", |t| t.delete(cost)).unwrap();
    let again = Document::from_file(&h.p.doc.to_file()).unwrap();
    let schedule = again.schedule(h.id).unwrap();
    let field = schedule
        .fields
        .iter()
        .find(|f| f.column == Column::Calculated(n));
    let model = BuildingModel::new(&again);
    let worked = again.schedule_worked(schedule, &[], &model);
    let cell = again.schedule_cell(schedule, field.unwrap(), &h.walls[..1], &model, &worked);
    assert_eq!(cell, None);
}

#[test]
fn formulas_follow_parameters_that_are_renamed() {
    let mut h = house();
    let def = NewParameter::new("Rate", DataType::Number, ParameterScope::Instance);
    let add = |t: &mut Transaction<'_>| t.add_project_parameter(def, &[Category::Walls]);
    let rate = h.p.doc.transact("Add", add).unwrap();
    let wall = h.walls[0];
    h.p.doc
        .transact("Set", |t| t.set_parameter(wall, rate, Value::Number(2.0)))
        .unwrap();
    let cost = calculated(&mut h, "Length * Rate").unwrap();
    let label = calculated(&mut h, "{Mark}: {Rate}").unwrap();
    h.set(|s| {
        let column = Column::Parameter(rate.into());
        s.fields.push(ScheduleField::new(column, "Rate"));
    });
    let rename = |h: &mut House, name: &str| h.p.doc.transact("Rename", |t| t.rename(rate, name));
    rename(&mut h, "Cost per metre").unwrap();
    let schedule = h.p.doc.schedule(h.id).unwrap().clone();
    assert_eq!(
        schedule.calculations[cost].formula,
        "Length * Cost per metre"
    );
    assert_eq!(
        schedule.calculations[label].formula,
        "{Mark}: {Cost per metre}"
    );
    assert_eq!(schedule.fields.last().unwrap().heading, "Cost per metre");
    let model = BuildingModel::new(&h.p.doc);
    let worked = h.p.doc.schedule_worked(&schedule, &[], &model);
    let cell =
        h.p.doc
            .schedule_cell(&schedule, &schedule.fields[7], &[wall], &model, &worked);
    assert_eq!(cell, Some(Value::Length(2000.0)));
    // Names that formulas cannot hold, and ones already taken, are refused.
    assert!(rename(&mut h, "Cost+VAT").is_err());
    assert!(rename(&mut h, "Length").is_err());
    assert_eq!(h.p.doc.name(rate), Ok("Cost per metre"));
}

#[test]
fn parameters_are_taken_from_categories() {
    let mut h = house();
    let def = NewParameter::new("Zone", DataType::Text, ParameterScope::Instance);
    let both = [Category::Walls, Category::Doors];
    let zone =
        h.p.doc
            .transact("Add", |t| t.add_project_parameter(def, &both))
            .unwrap();
    let wall = h.walls[0];
    h.p.doc
        .transact("Set", |t| {
            t.set_parameter(wall, zone, Value::Text("A".into()))
        })
        .unwrap();
    h.set(|s| {
        let column = Column::Parameter(zone.into());
        s.fields.push(ScheduleField::new(column, "Zone"));
    });
    let fields = h.p.doc.schedule(h.id).unwrap().fields.len();
    let edit = |h: &mut House, edit: &dyn Fn(&mut paramaxis_core::ProjectParameter)| {
        let mut new = h.p.doc.project_parameter(zone).unwrap();
        edit(&mut new);
        h.p.doc
            .transact("Edit", |t| t.edit_project_parameter(zone, new))
    };
    assert!(edit(&mut h, &|p| p.categories.clear()).is_err());
    assert!(edit(&mut h, &|p| p.data_type = DataType::Number).is_err());
    // What still has it keeps its value.
    edit(&mut h, &|p| {
        p.categories.remove(&Category::Doors);
    })
    .unwrap();
    let value = h.p.doc.parameter(wall, zone).unwrap().value;
    assert_eq!(value, Some(Value::Text("A".into())));
    edit(&mut h, &|p| p.categories = [Category::Doors].into()).unwrap();
    assert!(h.p.doc.parameter(wall, zone).is_err());
    assert_eq!(h.p.doc.schedule(h.id).unwrap().fields.len(), fields - 1);
    // A file that still held the value would not open.
    assert!(Document::from_file(&h.p.doc.to_file()).is_ok());
    h.p.doc.undo(1);
    let value = h.p.doc.parameter(wall, zone).unwrap().value;
    assert_eq!(value, Some(Value::Text("A".into())));
}

#[test]
fn calculated_columns_use_each_other() {
    let mut h = house();
    let put = |h: &mut House, formula: &str, heading: &str| {
        let mut schedule = h.p.doc.schedule(h.id).unwrap().clone();
        let at = schedule.calculations.len();
        schedule.calculations.push(Calculation::new(formula));
        schedule
            .fields
            .push(ScheduleField::new(Column::Calculated(at), heading));
        let id = h.id;
        h.p.doc.transact("Edit", |t| t.set_schedule(id, schedule))
    };
    put(&mut h, "Length * 2", "Double").unwrap();
    put(&mut h, "Double + 1 m", "More").unwrap();
    put(&mut h, "{Mark}: {More}", "Label").unwrap();
    let cells = |h: &House| {
        let model = BuildingModel::new(&h.p.doc);
        let schedule = h.p.doc.schedule(h.id).unwrap();
        let worked = h.p.doc.schedule_worked(schedule, &[], &model);
        let fields = schedule.fields[7..].iter();
        fields
            .map(|f| {
                h.p.doc
                    .schedule_cell(schedule, f, &h.walls[..1], &model, &worked)
            })
            .collect::<Vec<_>>()
    };
    let usual = [
        Some(Value::Length(2000.0)),
        Some(Value::Length(3000.0)),
        Some(Value::Text("W10: 3000 mm".into())),
    ];
    assert_eq!(cells(&h), usual);

    // New headings are followed.
    h.set(|s| {
        s.fields[7].heading = "Twice".into();
        s.fields[8].heading = "Longer".into();
    });
    let formulas = |h: &House| {
        let schedule = h.p.doc.schedule(h.id).unwrap();
        let all = schedule.calculations.iter();
        all.map(|c| c.formula.clone()).collect::<Vec<_>>()
    };
    assert_eq!(
        formulas(&h),
        ["Length * 2", "Twice + 1 m", "{Mark}: {Longer}"]
    );
    assert_eq!(cells(&h), usual);

    // Nor can they go round in a circle, or take the name of something else.
    let edit = |h: &mut House, edit: &dyn Fn(&mut Schedule)| {
        let mut schedule = h.p.doc.schedule(h.id).unwrap().clone();
        edit(&mut schedule);
        let id = h.id;
        h.p.doc.transact("Edit", |t| t.set_schedule(id, schedule))
    };
    assert!(edit(&mut h, &|s| s.calculations[0].formula = "Longer * 2".into()).is_err());
    assert!(edit(&mut h, &|s| s.calculations[0].formula = "Twice * 2".into()).is_err());
    assert!(edit(&mut h, &|s| s.fields[7].heading = "Area".into()).is_err());
    assert!(edit(&mut h, &|s| s.fields[7].heading = "A+B".into()).is_err());

    // One that others use cannot go before them. Others close up behind it.
    let remove = |s: &mut Schedule| {
        s.fields.remove(7);
        s.drop_unused();
    };
    assert!(edit(&mut h, &remove).is_err());
    edit(&mut h, &|s| {
        s.calculations[1].formula = "Length + 2 m".into();
        remove(s);
    })
    .unwrap();
    assert_eq!(formulas(&h), ["Length + 2 m", "{Mark}: {Longer}"]);
    assert_eq!(cells(&h), usual[1..]);
}

#[test]
fn columns_show_percentages() {
    let mut h = house();
    let n = calculated(&mut h, "Length").unwrap();
    let share = |h: &mut House, by: Option<Column>| {
        h.set(|s| s.calculations[n].share = Some(Share { by }));
        let model = BuildingModel::new(&h.p.doc);
        let rows = h.rows();
        let schedule = h.p.doc.schedule(h.id).unwrap();
        let worked = h.p.doc.schedule_worked(schedule, &rows, &model);
        let cell = |w: &ElementId| {
            let field = &schedule.fields[7];
            let found =
                h.p.doc
                    .schedule_cell(schedule, field, &[*w], &model, &worked);
            match found {
                Some(Value::Number(v)) => v,
                other => panic!("{other:?}"),
            }
        };
        let cells: Vec<_> = h.walls.iter().map(cell).collect();
        let both =
            h.p.doc
                .schedule_cell(schedule, &schedule.fields[7], &h.walls, &model, &worked);
        (cells, both, rows)
    };
    let lengths: Vec<f64> = h
        .walls
        .iter()
        .map(|w| h.p.doc.wall_geometry(*w).unwrap().length())
        .collect();
    let all: f64 = lengths.iter().sum();
    h.set(|s| s.grand_total = true);
    let (cells, both, rows) = share(&mut h, None);
    for (cell, length) in cells.iter().zip(&lengths) {
        assert!((cell - length / all * 100.0).abs() < 1e-9);
    }
    let Some(Value::Number(both)) = both else {
        panic!("{both:?}");
    };
    assert!((both - 100.0).abs() < 1e-9);
    let Some(ScheduleRow::Footer { totals, .. }) = rows.last() else {
        panic!("{rows:?}");
    };
    let Some(Value::Number(total)) = totals[7] else {
        panic!("{totals:?}");
    };
    assert!((total - 100.0).abs() < 1e-9);

    // Each is all there is of its own mark.
    let (cells, ..) = share(&mut h, Some(column(BuiltIn::Mark)));
    let marks: std::collections::BTreeSet<_> = h
        .walls
        .iter()
        .map(|w| format!("{:?}", h.p.doc.parameter(*w, BuiltIn::Mark).unwrap().value))
        .collect();
    let sum: f64 = cells.iter().sum();
    assert!((sum - 100.0 * marks.len() as f64).abs() < 1e-9, "{cells:?}");

    // They follow what is listed, so nothing is let through by them, and
    // other formulas cannot use them.
    h.set(|s| {
        s.filters = vec![filter(
            Column::Parameter(BuiltIn::Length.into()),
            Test::Greater,
            Value::Length(1500.0),
        )];
    });
    let id = h.id;
    let mut bad = h.p.doc.schedule(id).unwrap().clone();
    bad.filters = vec![filter(
        Column::Calculated(n),
        Test::Greater,
        Value::Number(5.0),
    )];
    assert!(
        h.p.doc
            .transact("Edit", |t| t.set_schedule(id, bad))
            .is_err()
    );
    assert!(calculated(&mut h, "Length * 0 + Length / 1").is_ok());
    let mut bad = h.p.doc.schedule(id).unwrap().clone();
    bad.calculations[n].formula = "{Mark}".into();
    assert!(
        h.p.doc
            .transact("Edit", |t| t.set_schedule(id, bad))
            .is_err()
    );
}

#[test]
fn headings_go_across_the_columns_that_share_them() {
    let mut schedule = Schedule::standard(Category::Walls);
    assert!(schedule.fields.len() >= 5);
    schedule.fields.truncate(5);
    assert!(schedule.headings_over().is_empty());
    for i in [1, 2, 4] {
        schedule.fields[i].over = Some("Size".into());
    }
    let size = Some("Size");
    assert_eq!(
        schedule.headings_over(),
        [(None, 1), (size, 2), (None, 1), (size, 1)]
    );
    // What is hidden does not come between.
    schedule.fields[3].hidden = true;
    assert_eq!(schedule.headings_over(), [(None, 1), (size, 3)]);
}
