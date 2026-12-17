//! A schedule's settings, shown in the Properties palette while it is edited.

use std::collections::BTreeMap;
use std::fmt;

use iced::widget::{
    Column as Rows, button, checkbox, column, mouse_area, pick_list, row, rule, scrollable, text,
    text_input,
};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    Calculation, CellAlign, Color, Column, DataType, Document, ElementId, Highlight, PhaseFilter,
    Schedule, ScheduleField, ScheduleFilter, ScheduleLook, ScheduleSort, Share, Test, Value,
};

use crate::properties;
use crate::viewing::Named;

const TEXT_SIZE: f32 = 12.0;

/// A field that is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    Name,
    Heading(usize),
    Width(usize),
    /// The heading above its own.
    Over(usize),
    FilterValue(usize),
    /// The formula of a field that is worked out.
    Formula(usize),
    HighlightValue(usize),
    Size(Size),
}

/// What has a size on paper of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Size {
    Row,
    HeadingRow,
    Title,
    Headings,
    Text,
}

impl Size {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Row, "Row height"),
        (Self::HeadingRow, "Heading rows"),
        (Self::Title, "Title text"),
        (Self::Headings, "Heading text"),
        (Self::Text, "Row text"),
    ];

    fn of(self, look: &mut ScheduleLook) -> &mut Option<f64> {
        match self {
            Self::Row => &mut look.row,
            Self::HeadingRow => &mut look.heading_row,
            Self::Title => &mut look.title,
            Self::Headings => &mut look.headings,
            Self::Text => &mut look.text,
        }
    }

    /// How the text that it is the size of looks.
    fn lettering(self, look: &mut ScheduleLook) -> Option<&mut paramaxis_core::Lettering> {
        match self {
            Self::Row | Self::HeadingRow => None,
            Self::Title => Some(&mut look.title_look),
            Self::Headings => Some(&mut look.headings_look),
            Self::Text => Some(&mut look.text_look),
        }
    }
}

/// Text typed but not yet applied.
pub type Texts = BTreeMap<Slot, String>;

#[derive(Debug, Clone)]
pub enum Message {
    Typed(Slot, String),
    Submitted,
    /// The pointer left the palette, which applies edits as Enter does.
    Left,
    /// Something about the project's own parameters.
    Own(Box<properties::Message>),
    Change(Change),
    Duplicate,
    Delete,
    Done,
}

/// A change that takes effect at once.
#[derive(Debug, Clone)]
pub enum Change {
    AddField(Choice),
    /// Adds a column that is worked out.
    Calculate,
    /// Shows a calculation as a percentage, or as it is.
    Percentage(usize, Option<Share>),
    Highlight(usize, bool),
    HighlightTest(usize, Test),
    HighlightColor(usize, Color),
    RemoveField(usize),
    /// Moves a field towards the start.
    Earlier(usize),
    Total(usize, bool),
    Align(usize, Option<CellAlign>),
    Hidden(usize, bool),
    Look(ScheduleLook),
    AddFilter,
    FilterColumn(usize, Choice),
    FilterTest(usize, Test),
    FilterYesNo(usize, bool),
    RemoveFilter(usize),
    AddSort(Choice),
    Descending(usize, bool),
    Header(usize, bool),
    Footer(usize, bool),
    Blank(usize, bool),
    RemoveSort(usize),
    Itemize(bool),
    GrandTotal(bool),
    Phase(ElementId),
    PhaseFilter(PhaseFilter),
    BySheet(bool),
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

/// Which side of its column a field is on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SideName(Option<CellAlign>);

const SIDES: [SideName; 4] = [
    SideName(None),
    SideName(Some(CellAlign::Left)),
    SideName(Some(CellAlign::Centre)),
    SideName(Some(CellAlign::Right)),
];

impl fmt::Display for SideName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            None => "Usual side",
            Some(CellAlign::Left) => "Left",
            Some(CellAlign::Centre) => "Centre",
            Some(CellAlign::Right) => "Right",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TestChoice(Test);

impl fmt::Display for TestChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

/// A phase, by its name.
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseName(pub ElementId, String);

impl fmt::Display for PhaseName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// Every phase, the earliest first.
pub fn named_phases(doc: &Document) -> Vec<PhaseName> {
    let phases = doc.phases().into_iter();
    let name = |id| doc.name(id).unwrap_or_default().to_string();
    phases.map(|id| PhaseName(id, name(id))).collect()
}

fn choices(doc: &Document, schedule: &Schedule) -> Vec<Choice> {
    let columns = doc.columns_of(schedule).into_iter();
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

/// Millimetres on paper, or nothing if that is what was typed.
fn size(typed: &str, what: &str) -> Result<Option<f64>, String> {
    match (typed.is_empty(), properties::parse(DataType::Length, typed)) {
        (true, _) => Ok(None),
        (_, Some(Value::Length(size))) => Ok(Some(size)),
        _ => Err(format!("{typed:?} is not a {what}")),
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
            Slot::Over(i) => {
                if let Some(field) = schedule.fields.get_mut(i) {
                    field.over = (!typed.is_empty()).then(|| typed.into());
                }
            }
            Slot::Width(i) => {
                if let Some(field) = schedule.fields.get_mut(i) {
                    field.width = size(typed, "width")?;
                }
            }
            Slot::Size(which) => *which.of(&mut schedule.look) = size(typed, "size")?,
            Slot::Formula(i) => {
                let column = schedule.fields.get(i).map(|f| f.column);
                if let Some(Column::Calculated(i)) = column
                    && let Some(calculation) = schedule.calculations.get_mut(i)
                {
                    calculation.formula = typed.into();
                }
            }
            Slot::HighlightValue(i) => {
                let field = schedule.fields.get_mut(i);
                if let Some(highlight) = field.and_then(|f| f.highlight.as_mut()) {
                    let value = properties::parse(highlight.value.data_type(), typed);
                    highlight.value =
                        value.ok_or_else(|| format!("{typed:?} is not valid here"))?;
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
        Change::AddField(c) => schedule.fields.push(ScheduleField::new(c.column, c.name)),
        Change::Calculate => {
            let at = schedule.calculations.len();
            schedule.calculations.push(Calculation::new("Count * 1"));
            // Formulas go by these, so no two are alike.
            let taken = |name: &String| schedule.fields.iter().any(|f| f.heading == *name);
            let mut names = (at + 1..).map(|i| format!("Calculation {i}"));
            let name = names.find(|n| !taken(n)).unwrap_or_default();
            let field = ScheduleField::new(Column::Calculated(at), name);
            schedule.fields.push(field);
        }
        Change::Percentage(i, share) => {
            if let Some(calculation) = schedule.calculations.get_mut(i) {
                calculation.share = share;
            }
        }
        Change::Highlight(i, on) => {
            schedule.fields[i].highlight = on.then(|| Highlight {
                test: Test::HasNoValue,
                value: Value::Text(String::new()),
                color: PALE[0].1,
            });
        }
        Change::HighlightTest(i, test) => {
            if let Some(h) = &mut schedule.fields[i].highlight {
                h.test = test;
            }
        }
        Change::HighlightColor(i, color) => {
            if let Some(h) = &mut schedule.fields[i].highlight {
                h.color = color;
            }
        }
        Change::RemoveField(i) => drop(schedule.fields.remove(i)),
        Change::Earlier(i) => schedule.fields.swap(i, i - 1),
        Change::Total(i, on) => schedule.fields[i].total = on,
        Change::Align(i, align) => schedule.fields[i].align = align,
        Change::Hidden(i, on) => schedule.fields[i].hidden = on,
        Change::Look(look) => schedule.look = look,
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
            blank: false,
        }),
        Change::Descending(i, on) => schedule.sorting[i].descending = on,
        Change::Header(i, on) => schedule.sorting[i].header = on,
        Change::Footer(i, on) => schedule.sorting[i].footer = on,
        Change::Blank(i, on) => schedule.sorting[i].blank = on,
        Change::RemoveSort(i) => drop(schedule.sorting.remove(i)),
        Change::Itemize(on) => schedule.itemize = on,
        Change::GrandTotal(on) => schedule.grand_total = on,
        Change::Phase(phase) => schedule.phase = Some(phase),
        Change::PhaseFilter(filter) => schedule.phase_filter = filter,
        Change::BySheet(on) => schedule.by_sheet = on,
    }
    schedule.drop_unused();
}

const fn pale(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b }
}

/// Colours that text can be read on.
/// What stripes are unless they are one of the others.
const GREY: &str = "Grey";

const PALE: [(&str, Color); 4] = [
    ("Red", pale(250, 205, 200)),
    ("Yellow", pale(252, 238, 180)),
    ("Green", pale(205, 238, 205)),
    ("Blue", pale(205, 225, 250)),
];

/// Gives a highlight a value of the kind that its column holds.
pub fn settle(doc: &Document, schedule: &mut Schedule) {
    let columns = doc.columns_of(schedule);
    for field in &mut schedule.fields {
        let kind = columns.iter().find(|(c, ..)| *c == field.column);
        let kind = kind.map_or(DataType::Text, |(_, _, kind)| *kind);
        if let Some(h) = &mut field.highlight
            && h.value.data_type() != blank(kind).data_type()
        {
            h.value = blank(kind);
        }
    }
}

/// Whether a calculation is shown as it is, or as a part of a whole.
fn percentages<'a>(schedule: &Schedule, at: usize) -> Element<'a, Message> {
    let mut ways = vec![
        Named(None, "As it comes".to_string()),
        Named(Some(Share { by: None }), "% of the total".into()),
    ];
    let others = schedule.fields.iter().filter(|f| {
        f.column != Column::Calculated(at)
            && f.column != Column::Count
            && !schedule.is_share(f.column)
    });
    ways.extend(others.map(|f| {
        let share = Share { by: Some(f.column) };
        Named(Some(share), format!("% of each {}", f.heading))
    }));
    let share = schedule.calculations.get(at).and_then(|c| c.share);
    let current = ways.iter().find(|w| w.0 == share).cloned();
    pick_list(ways, current, move |w| {
        Message::Change(Change::Percentage(at, w.0))
    })
    .placeholder("% of each of a column not shown")
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill)
    .into()
}

pub fn palette<'a>(
    doc: &'a Document,
    id: ElementId,
    texts: &Texts,
    own: Option<Element<'a, properties::Message>>,
) -> Element<'a, Message> {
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
    // Clear of the scrollbar.
    .padding(iced::Padding::new(8.0).right(16));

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
            .push(change_button(
                "!",
                Change::Highlight(i, field.highlight.is_none()),
            ))
            .push(change_button("×", Change::RemoveField(i)))
            .spacing(4)
            .align_y(Center),
        );
        let slot = Slot::Width(i);
        let width = field
            .width
            .map_or(String::new(), |w| properties::number(w, "mm"));
        let width = text_input("as needed", &typed(slot, width))
            .id(format!("Width {}", i + 1))
            .size(TEXT_SIZE)
            .padding([2, 6])
            .width(68)
            .on_input(move |typed| Message::Typed(slot, typed))
            .on_submit(Message::Submitted);
        let align = pick_list(SIDES, Some(SideName(field.align)), move |s| {
            Message::Change(Change::Align(i, s.0))
        })
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill);
        let hidden = check("Hide", field.hidden, move |on| Change::Hidden(i, on));
        rows = rows.push(
            row![
                text("Width").size(10).style(text::secondary),
                width,
                align,
                hidden
            ]
            .spacing(4)
            .align_y(Center),
        );
        let slot = Slot::Over(i);
        let over = field.over.clone().unwrap_or_default();
        let over = text_input("none", &typed(slot, over))
            .id(format!("Over {}", i + 1))
            .size(TEXT_SIZE)
            .padding([2, 6])
            .on_input(move |typed| Message::Typed(slot, typed))
            .on_submit(Message::Submitted);
        let over = row![text("Under").size(10).style(text::secondary), over];
        rows = rows.push(over.spacing(4).align_y(Center));
        if let Column::Calculated(n) = field.column
            && let Some(calculation) = schedule.calculations.get(n)
        {
            let slot = Slot::Formula(i);
            rows = rows.push(
                row![
                    text("=").size(TEXT_SIZE),
                    input(
                        format!("Formula {}", i + 1),
                        slot,
                        typed(slot, calculation.formula.clone())
                    )
                ]
                .spacing(4)
                .align_y(Center),
            );
            rows = rows.push(percentages(schedule, n));
        }
        if let Some(highlight) = &field.highlight {
            let tests = Test::ALL.map(TestChoice);
            let test = pick_list(tests, Some(TestChoice(highlight.test)), move |t| {
                Message::Change(Change::HighlightTest(i, t.0))
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill);
            let slot = Slot::HighlightValue(i);
            let value = highlight.test.needs_value().then(|| {
                let shown = properties::shown(doc, Some(&highlight.value));
                input(format!("Highlight {}", i + 1), slot, typed(slot, shown))
            });
            let name = PALE.iter().find(|(_, c)| *c == highlight.color);
            let color = pick_list(
                PALE.map(|(name, _)| name),
                name.map(|(name, _)| *name),
                move |name| {
                    let found = PALE.iter().find(|(n, _)| *n == name);
                    let color = found.map_or(PALE[0].1, |(_, c)| *c);
                    Message::Change(Change::HighlightColor(i, color))
                },
            )
            .text_size(TEXT_SIZE)
            .padding([2, 6]);
            rows = rows.push(
                row![test]
                    .push(value)
                    .push(color)
                    .spacing(4)
                    .align_y(Center),
            );
        }
    }
    rows = rows.push(column_picker(
        columns.clone(),
        None,
        "Add a field…",
        Change::AddField,
    ));

    rows = rows
        .push(change_button("Add a calculated field", Change::Calculate))
        .push(
            text("Formulas use fields by name, as Area * 2 or if(Length > 3000 mm, 1, 0). {Mark} {Type} joins text. They can use each other, by heading. ! picks out cells that pass a test.")
                .size(10)
                .style(text::secondary),
        );
    // Views and sheets are not built in phases.
    let listing = matches!(
        schedule.category,
        paramaxis_core::Category::Sheets | paramaxis_core::Category::Views
    );
    if !listing {
        rows = phase_rows(doc, schedule, rows);
    }
    rows = heading(rows, "Filters");
    rows = rows.push(rules(doc, schedule, texts));
    rows = rows.push(check(
        "On a sheet, only what its views show",
        schedule.by_sheet,
        Change::BySheet,
    ));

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
                    check("Blank line", sort.blank, move |on| Change::Blank(i, on)),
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
    rows = heading(rows, "On sheets");
    let look = schedule.look;
    let with = |change: fn(&mut ScheduleLook, bool)| {
        move |on| {
            let mut look = look;
            change(&mut look, on);
            Change::Look(look)
        }
    };
    rows = rows
        .push(check(
            "Title",
            !look.no_title,
            with(|l, on| l.no_title = !on),
        ))
        .push(check(
            "Headings",
            !look.no_headings,
            with(|l, on| l.no_headings = !on),
        ))
        .push(check(
            "Blank line under headings",
            look.gap,
            with(|l, on| l.gap = on),
        ))
        .push(check(
            "Striped rows",
            look.stripes,
            with(|l, on| l.stripes = on),
        ))
        .push(look.stripes.then(|| {
            let name = look.tint.map_or(Some(GREY), |c| {
                let found = PALE.iter().find(|(_, pale)| *pale == c);
                found.map(|(name, _)| *name)
            });
            let names: Vec<_> = std::iter::once(GREY)
                .chain(PALE.map(|(name, _)| name))
                .collect();
            pick_list(names, name, move |name| {
                let tint = PALE.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
                Message::Change(Change::Look(ScheduleLook { tint, ..look }))
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
        }))
        .push(check(
            "Lines between",
            !look.no_lines,
            with(|l, on| l.no_lines = !on),
        ));
    for (which, label) in Size::ALL {
        let mut look = look;
        let now = which.of(&mut look);
        let now = now.map_or(String::new(), |v| properties::number(v, " mm"));
        let slot = Slot::Size(which);
        let input = text_input("as usual", &typed(slot, now))
            .id(label)
            .size(TEXT_SIZE)
            .padding([2, 6])
            .on_input(move |typed| Message::Typed(slot, typed))
            .on_submit(Message::Submitted);
        let label = text(label).size(TEXT_SIZE).width(90);
        let mut line = row![label, input].spacing(4).align_y(Center);
        let mut was = look;
        if let Some(now) = which.lettering(&mut was).copied() {
            let toggle = |name, on: bool, set: fn(&mut paramaxis_core::Lettering, bool)| {
                check(name, on, move |on| {
                    let mut look = look;
                    if let Some(lettering) = which.lettering(&mut look) {
                        set(lettering, on);
                    }
                    Change::Look(look)
                })
            };
            line = line
                .push(toggle("Bold", now.bold, |l, on| l.bold = on))
                .push(toggle("Italic", now.italic, |l, on| l.italic = on))
                .push(toggle("Underline", now.underline, |l, on| l.underline = on));
        }
        rows = rows.push(line);
    }
    let rows = rows.push(own.map(|own| own.map(|m| Message::Own(Box::new(m)))));
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Message::Left)
        .into()
}

/// The filters of a schedule, to edit.
pub fn rules<'a>(doc: &Document, schedule: &Schedule, texts: &Texts) -> Element<'a, Message> {
    let mut columns = choices(doc, schedule);
    // What percentages come to depends on what is let through.
    columns.retain(|c| !schedule.is_share(c.column));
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

/// Which phase a schedule lists things in, and which of them.
fn phase_rows<'a>(
    doc: &'a Document,
    schedule: &'a Schedule,
    rows: Rows<'a, Message>,
) -> Rows<'a, Message> {
    let rows = heading(rows, "Phase");
    let phases = named_phases(doc);

    let phase = schedule.phase.or_else(|| doc.phases().last().copied());
    let phase = phases.iter().find(|p| Some(p.0) == phase).cloned();
    let filters = crate::properties::phase_filters(doc);
    let pick = |name: &'static str, list: Element<'a, Message>| {
        let name = text(name).size(TEXT_SIZE).width(50);
        row![name, list].spacing(4).align_y(Center)
    };
    let phase = pick_list(phases, phase, |p| Message::Change(Change::Phase(p.0)));
    let current = crate::properties::FilterChoice::of(doc, schedule.phase_filter);
    let filter = pick_list(filters, Some(current), |f| {
        Message::Change(Change::PhaseFilter(f.0))
    });
    let phase = phase.text_size(TEXT_SIZE).padding([2, 6]).width(Fill);
    let filter = filter.text_size(TEXT_SIZE).padding([2, 6]).width(Fill);
    rows.push(pick("Phase", phase.into()))
        .push(pick("Filter", filter.into()))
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
