//! A schedule's settings, shown in the Properties palette while it is edited.

use std::collections::BTreeMap;
use std::fmt;

use iced::widget::{
    Column as Rows, button, checkbox, column, mouse_area, pick_list, row, rule, scrollable, text,
    text_input,
};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    Column, DataType, Document, ElementId, Schedule, ScheduleField, ScheduleFilter, ScheduleSort,
    Test, Value,
};

use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// A field that is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    Name,
    Heading(usize),
    FilterValue(usize),
}

/// Text typed but not yet applied.
pub type Texts = BTreeMap<Slot, String>;

#[derive(Debug, Clone)]
pub enum Message {
    Typed(Slot, String),
    Submitted,
    /// The pointer left the palette, which applies edits as Enter does.
    Left,
    Change(Change),
    Duplicate,
    Delete,
    Done,
}

/// A change that takes effect at once.
#[derive(Debug, Clone)]
pub enum Change {
    AddField(Choice),
    RemoveField(usize),
    /// Moves a field towards the start.
    Earlier(usize),
    Total(usize, bool),
    AddFilter,
    FilterColumn(usize, Choice),
    FilterTest(usize, Test),
    FilterYesNo(usize, bool),
    RemoveFilter(usize),
    AddSort(Choice),
    Descending(usize, bool),
    Header(usize, bool),
    Footer(usize, bool),
    RemoveSort(usize),
    Itemize(bool),
    GrandTotal(bool),
}

/// A column on offer.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    column: Column,
    name: String,
    kind: DataType,
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TestChoice(Test);

impl fmt::Display for TestChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

fn choices(doc: &Document, schedule: &Schedule) -> Vec<Choice> {
    let columns = doc.schedule_columns(schedule.category).into_iter();
    let mut choices: Vec<_> = columns
        .map(|(column, name, kind)| Choice { column, name, kind })
        .collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name));
    choices
}

/// What a new filter on a column compares with. Things that have names, such
/// as levels, are compared by name.
fn blank(kind: DataType) -> Value {
    match kind {
        DataType::Length => Value::Length(0.0),
        DataType::Area => Value::Area(0.0),
        DataType::Volume => Value::Volume(0.0),
        DataType::Angle => Value::Angle(0.0),
        DataType::Number => Value::Number(0.0),
        DataType::Currency => Value::Currency(0.0),
        DataType::Integer => Value::Integer(0),
        DataType::YesNo => Value::YesNo(true),
        _ => Value::Text(String::new()),
    }
}

/// Puts typed text into a schedule, or says which of it makes no sense.
pub fn apply_texts(schedule: &mut Schedule, texts: Texts) -> Result<(), String> {
    for (slot, typed) in texts {
        let typed = typed.trim();
        match slot {
            Slot::Name => schedule.name = typed.into(),
            Slot::Heading(i) => {
                if let Some(field) = schedule.fields.get_mut(i) {
                    field.heading = typed.into();
                }
            }
            Slot::FilterValue(i) => {
                if let Some(filter) = schedule.filters.get_mut(i) {
                    let value = properties::parse(filter.value.data_type(), typed);
                    filter.value = value.ok_or_else(|| format!("{typed:?} is not valid here"))?;
                }
            }
        }
    }
    Ok(())
}

pub fn apply(schedule: &mut Schedule, change: Change) {
    match change {
        Change::AddField(c) => schedule.fields.push(ScheduleField {
            column: c.column,
            heading: c.name,
            total: false,
        }),
        Change::RemoveField(i) => drop(schedule.fields.remove(i)),
        Change::Earlier(i) => schedule.fields.swap(i, i - 1),
        Change::Total(i, on) => schedule.fields[i].total = on,
        Change::AddFilter => schedule.filters.push(ScheduleFilter {
            column: Column::Type,
            // Lets everything through until it is set up.
            test: Test::HasValue,
            value: blank(DataType::Text),
        }),
        Change::FilterColumn(i, c) => {
            let filter = &mut schedule.filters[i];
            filter.column = c.column;
            if filter.value.data_type() != blank(c.kind).data_type() {
                filter.value = blank(c.kind);
            }
        }
        Change::FilterTest(i, test) => schedule.filters[i].test = test,
        Change::FilterYesNo(i, on) => schedule.filters[i].value = Value::YesNo(on),
        Change::RemoveFilter(i) => drop(schedule.filters.remove(i)),
        Change::AddSort(c) => schedule.sorting.push(ScheduleSort {
            column: c.column,
            descending: false,
            header: false,
            footer: false,
        }),
        Change::Descending(i, on) => schedule.sorting[i].descending = on,
        Change::Header(i, on) => schedule.sorting[i].header = on,
        Change::Footer(i, on) => schedule.sorting[i].footer = on,
        Change::RemoveSort(i) => drop(schedule.sorting.remove(i)),
        Change::Itemize(on) => schedule.itemize = on,
        Change::GrandTotal(on) => schedule.grand_total = on,
    }
}

pub fn palette<'a>(doc: &'a Document, id: ElementId, texts: &Texts) -> Element<'a, Message> {
    let Ok(schedule) = doc.schedule(id) else {
        return text("This schedule has gone.").size(TEXT_SIZE).into();
    };
    let columns = choices(doc, schedule);
    let typed = |slot: Slot, current: String| texts.get(&slot).cloned().unwrap_or(current);
    let mut rows = column![
        text(format!("Schedule of {}", schedule.category.name()))
            .size(TEXT_SIZE)
            .style(text::secondary),
        input(
            "Schedule Name".into(),
            Slot::Name,
            typed(Slot::Name, schedule.name.clone()),
        ),
        row![
            small_button("Duplicate", Message::Duplicate),
            small_button("Delete", Message::Delete),
            small_button("Done", Message::Done),
        ]
        .spacing(6),
    ]
    .spacing(4)
    .padding(8);

    rows = heading(rows, "Fields");
    for (i, field) in schedule.fields.iter().enumerate() {
        let kind = columns.iter().find(|c| c.column == field.column);
        let slot = Slot::Heading(i);
        let up = (i > 0).then(|| change_button("↑", Change::Earlier(i)));
        let total = kind.is_some_and(|c| adds_up(c.kind));
        let total = total.then(|| check("Total", field.total, move |on| Change::Total(i, on)));
        rows = rows.push(
            row![input(
                format!("Heading {}", i + 1),
                slot,
                typed(slot, field.heading.clone())
            )]
            .push(total)
            .push(up)
            .push(change_button("×", Change::RemoveField(i)))
            .spacing(4)
            .align_y(Center),
        );
    }
    rows = rows.push(column_picker(
        columns.clone(),
        None,
        "Add a field…",
        Change::AddField,
    ));

    rows = heading(rows, "Filters");
    rows = rows.push(rules(doc, schedule, texts));

    rows = heading(rows, "Sorting and grouping");
    for (i, sort) in schedule.sorting.iter().enumerate() {
        let name = columns.iter().find(|c| c.column == sort.column);
        let name = name.map_or("", |c| &c.name);
        rows = rows
            .push(
                row![
                    text(format!("{}. {name}", i + 1))
                        .size(TEXT_SIZE)
                        .width(Fill),
                    change_button("×", Change::RemoveSort(i)),
                ]
                .align_y(Center),
            )
            .push(
                row![
                    check("Descending", sort.descending, move |on| {
                        Change::Descending(i, on)
                    }),
                    check("Header", sort.header, move |on| Change::Header(i, on)),
                    check("Footer", sort.footer, move |on| Change::Footer(i, on)),
                ]
                .spacing(8),
            );
    }
    rows = rows
        .push(column_picker(columns, None, "Sort by…", Change::AddSort))
        .push(check(
            "A row for every element",
            schedule.itemize,
            Change::Itemize,
        ))
        .push(check(
            "Grand totals",
            schedule.grand_total,
            Change::GrandTotal,
        ));
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Message::Left)
        .into()
}

/// The filters of a schedule, to edit.
pub fn rules<'a>(doc: &Document, schedule: &Schedule, texts: &Texts) -> Element<'a, Message> {
    let columns = choices(doc, schedule);
    let typed = |slot: Slot, current: String| texts.get(&slot).cloned().unwrap_or(current);
    let mut rows = Rows::new().spacing(4);
    for (i, filter) in schedule.filters.iter().enumerate() {
        let current = columns.iter().find(|c| c.column == filter.column).cloned();
        let picker = column_picker(columns.clone(), current, "", move |c| {
            Change::FilterColumn(i, c)
        });
        let tests = Test::ALL.map(TestChoice);
        let test = pick_list(tests, Some(TestChoice(filter.test)), move |t| {
            Message::Change(Change::FilterTest(i, t.0))
        })
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill);
        let slot = Slot::FilterValue(i);
        let value = filter.test.needs_value().then(|| match filter.value {
            Value::YesNo(on) => check("Yes", on, move |on| Change::FilterYesNo(i, on)),
            ref value => input(
                format!("Filter {}", i + 1),
                slot,
                typed(slot, properties::shown(doc, Some(value))),
            ),
        });
        let remove = change_button("×", Change::RemoveFilter(i));
        rows = rows
            .push(row![picker, remove].spacing(4).align_y(Center))
            .push(row![test].push(value).spacing(4).align_y(Center));
    }
    rows = rows.push(change_button("Add a filter", Change::AddFilter));
    rows.into()
}

fn adds_up(kind: DataType) -> bool {
    matches!(
        kind,
        DataType::Length
            | DataType::Area
            | DataType::Volume
            | DataType::Number
            | DataType::Integer
            | DataType::Currency
            | DataType::Angle
    )
}

fn heading<'a>(rows: Rows<'a, Message>, title: &'a str) -> Rows<'a, Message> {
    let title = text(title).size(13).style(text::primary);
    rows.push(column![title, rule::horizontal(1)].spacing(2))
}

fn input<'a>(id: String, slot: Slot, shown: String) -> Element<'a, Message> {
    text_input("", &shown)
        .id(id)
        .size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill)
        .on_input(move |typed| Message::Typed(slot, typed))
        .on_submit(Message::Submitted)
        .into()
}

fn column_picker<'a>(
    columns: Vec<Choice>,
    current: Option<Choice>,
    placeholder: &str,
    change: impl Fn(Choice) -> Change + 'a,
) -> Element<'a, Message> {
    pick_list(columns, current, move |c| Message::Change(change(c)))
        .placeholder(placeholder.to_string())
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill)
        .into()
}

fn check<'a>(
    label: &'a str,
    on: bool,
    change: impl Fn(bool) -> Change + 'a,
) -> Element<'a, Message> {
    checkbox(on)
        .label(label)
        .size(14)
        .text_size(TEXT_SIZE)
        .on_toggle(move |on| Message::Change(change(on)))
        .into()
}

fn change_button<'a>(label: &'a str, change: Change) -> Element<'a, Message> {
    small_button(label, Message::Change(change))
}

fn small_button<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([3, 8])
        .style(button::subtle)
        .on_press(message)
        .into()
}
