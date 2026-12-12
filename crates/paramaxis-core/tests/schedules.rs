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
