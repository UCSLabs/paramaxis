//! A schedule as a table, which only builds the rows on screen.

use std::collections::BTreeSet;

use iced::mouse::Interaction;
use iced::widget::scrollable::{AbsoluteOffset, Viewport};
use iced::widget::{
    Id, button, checkbox, column, container, mouse_area, operation, pick_list, responsive, right,
    row, rule, scrollable, space, stack, text, text_input,
};
use iced::{Center, Element, Fill, Padding, Right, Size, Task, Theme};
use paramaxis_core::{
    BuildingModel, CellAlign, Column, DataType, Document, ElementId, ParameterId, ParameterScope,
    ScheduleField, ScheduleRow, Value, Worked,
};

use crate::properties::{self, Choice};

/// How much of the colour of stripes shows on the screen.
const TINT: f32 = 0.45;

/// One colour, seen through, over another.
fn over(top: iced::Color, under: iced::Color) -> iced::Color {
    let mix = |a: f32, b: f32| a * top.a + b * (1.0 - top.a);
    iced::Color::from_rgb(
        mix(top.r, under.r),
        mix(top.g, under.g),
        mix(top.b, under.b),
    )
}

const ROW_HEIGHT: f32 = 22.0;
const TEXT_SIZE: f32 = 12.0;
/// Leaves room on the right for the scrollbar.
const ROW_PADDING: Padding = Padding {
    top: 2.0,
    bottom: 2.0,
    left: 8.0,
    right: 18.0,
};

#[derive(Debug, Clone)]
pub enum Message {
    Scrolled(Viewport),
    /// Selects everything that a row stands for.
    Selected(usize),
    /// Something was typed in a cell, given by row and field.
    Typed(usize, usize, String),
    Submitted,
    /// Something was picked in a cell, given by row and field.
    Chose(usize, usize, Value),
    /// What a row stands for was given another type.
    TypeChose(usize, ElementId),
    /// Shows the schedule's settings.
    Edit,
    Export,
    /// Takes hold of the right side of a column, where all of them have so much
    /// room.
    Grab(usize, f32),
    Dragged(f32),
    Dropped,
    /// Makes a column as wide as it needs to be.
    Fit(usize),
}

/// A column whose side is being dragged.
#[derive(Debug, Clone, Copy)]
struct Grab {
    field: usize,
    room: f32,
    /// In millimetres on paper, once it has moved.
    width: Option<f64>,
}

/// How large a millimetre on paper is, if there is room.
const PER_MM: f32 = 5.0;
/// How wide the side of a column is to take hold of.
const HANDLE: f32 = 7.0;

/// A cell being typed in.
#[derive(Debug, Clone)]
pub struct Draft {
    pub elements: Vec<ElementId>,
    pub parameter: ParameterId,
    pub kind: DataType,
    pub typed: String,
    row: usize,
    field: usize,
}

pub struct Schedule {
    id: ElementId,
    pub rows: Vec<ScheduleRow>,
    /// What each field holds.
    kinds: Vec<DataType>,
    worked: Worked,
    /// Whether the model has changed since the rows were worked out.
    pub stale: bool,
    pub draft: Option<Draft>,
    /// Kept here because iced forgets a scrollable's position when its tab is hidden.
    offset: f32,
    height: f32,
    grab: Option<Grab>,
}

impl Schedule {
    pub fn new(id: ElementId) -> Self {
        Self {
            id,
            rows: vec![],
            kinds: vec![],
            worked: Worked::default(),
            stale: true,
            draft: None,
            offset: 0.0,
            height: 300.0,
            grab: None,
        }
    }

    pub fn refresh(&mut self, doc: &Document, model: &BuildingModel) {
        self.rows = doc.schedule_rows(self.id, model).unwrap_or_default();
        if let Ok(schedule) = doc.schedule(self.id) {
            self.worked = doc.schedule_worked(schedule, &self.rows, model);
            let columns = doc.columns_of(schedule);
            let kind = |column| {
                let found = columns.iter().find(|(c, _, _)| *c == column);
                found.map_or(DataType::Text, |(_, _, kind)| *kind)
            };
            self.kinds = schedule.fields.iter().map(|f| kind(f.column)).collect();
        }
        self.stale = false;
    }

    pub fn elements(&self, row: usize) -> &[ElementId] {
        match self.rows.get(row) {
            Some(ScheduleRow::Elements(ids)) => ids,
            _ => &[],
        }
    }

    pub fn is_typing(&self, row: usize, field: usize) -> bool {
        let cell = self.draft.as_ref().map(|d| (d.row, d.field));
        cell.is_none_or(|c| c == (row, field))
    }

    pub fn typed(&mut self, doc: &Document, row: usize, field: usize, typed: String) {
        let column = doc.schedule(self.id).ok().and_then(|s| s.fields.get(field));
        if let Some(Column::Parameter(parameter)) = column.map(|f| f.column) {
            self.draft = Some(Draft {
                elements: holders(doc, self.elements(row), parameter),
                parameter,
                kind: self.kinds[field],
                typed,
                row,
                field,
            });
        }
    }

    pub fn scrolled(&mut self, viewport: Viewport) {
        self.offset = viewport.absolute_offset().y;
        self.height = viewport.bounds().height;
    }

    pub fn grabbed(&mut self, field: usize, room: f32) {
        let width = None;
        self.grab = Some(Grab { field, room, width });
    }

    /// Finds how wide the column has to be for its side to be at `x`. Those
    /// before it move too, as they share what room it leaves.
    pub fn dragged(&mut self, doc: &Document, x: f32) {
        let (Some(grab), Ok(schedule)) = (self.grab, doc.schedule(self.id)) else {
            return;
        };
        let (mut low, mut high) = paramaxis_core::COLUMN_WIDTHS;
        while high - low > 0.1 {
            let middle = (low + high) / 2.0;
            self.grab = Some(Grab {
                width: Some(middle),
                ..grab
            });
            let widths = self.widths(&schedule.fields, grab.room);
            let side = widths[..=grab.field].iter().sum::<f32>() + ROW_PADDING.left;
            match side < x {
                true => low = middle,
                false => high = middle,
            }
        }
        self.grab = Some(Grab {
            width: Some(high.round()),
            ..grab
        });
    }

    /// Lets go of a column, and says how wide which is now if it has changed.
    pub fn dropped(&mut self) -> Option<(usize, f64)> {
        let grab = self.grab.take()?;
        Some((grab.field, grab.width?))
    }

    /// How wide each column is on the screen. Those that are hidden are 0.
    fn widths(&self, fields: &[ScheduleField], room: f32) -> Vec<f32> {
        const LEAST: f32 = 40.0;
        let grabbed = |i: usize| self.grab.filter(|g| g.field == i).and_then(|g| g.width);
        let all = fields.iter().zip(&self.kinds).enumerate();
        // Those without a width of their own share what is left.
        let each: Vec<_> = all
            .map(|(i, (f, kind))| match (f.hidden, grabbed(i).or(f.width)) {
                (true, _) => (0.0, 0.0),
                (_, Some(width)) => (width as f32 * PER_MM, 0.0),
                _ => (0.0, if is_number(*kind) { 3.0 } else { 4.0 }),
            })
            .collect();
        let (fixed, parts) = each
            .iter()
            .fold((0.0, 0.0), |(a, b), (c, d)| (a + c, b + d));
        let least = each.iter().filter(|(_, part)| *part > 0.0).count() as f32 * LEAST;
        let scale = match fixed > 0.0 {
            true => ((room - least).max(LEAST) / fixed).min(1.0),
            false => 1.0,
        };
        let left = (room - fixed * scale).max(least);
        let width = |(fixed, part): (f32, f32)| match part > 0.0 {
            true => left * part / parts,
            false => fixed * scale,
        };
        each.into_iter().map(width).collect()
    }

    fn scroll_id(&self) -> Id {
        Id::from(format!("{:?}", self.id))
    }

    pub fn scroll_to<T>(&self, y: f32) -> Task<T> {
        operation::scroll_to(self.scroll_id(), AbsoluteOffset { x: 0.0, y })
    }

    /// Puts the scroll position back after the table has been rebuilt.
    pub fn restore<T>(&self) -> Task<T> {
        self.scroll_to(self.offset)
    }

    pub fn max_offset(&self) -> f32 {
        (self.rows.len() as f32 * ROW_HEIGHT - self.height).max(0.0)
    }

    /// Scrolls to an element unless it is already on screen.
    pub fn reveal<T>(&self, id: ElementId) -> Task<T> {
        let mut rows = self.rows.iter();
        let Some(i) =
            rows.position(|r| matches!(r, ScheduleRow::Elements(ids) if ids.contains(&id)))
        else {
            return Task::none();
        };
        let top = i as f32 * ROW_HEIGHT;
        if top >= self.offset && top + ROW_HEIGHT <= self.offset + self.height {
            return Task::none();
        }
        self.scroll_to((top - self.height / 2.0).clamp(0.0, self.max_offset()))
    }

    pub fn view<'a>(
        &'a self,
        doc: &'a Document,
        model: &'a BuildingModel,
        selected: &'a BTreeSet<ElementId>,
    ) -> Element<'a, Message> {
        let Ok(schedule) = doc.schedule(self.id) else {
            return space().into();
        };
        let count = match self.rows.len() {
            1 => "1 row".to_string(),
            n => format!("{n} rows"),
        };
        let strip = row![
            button(text("Edit schedule").size(TEXT_SIZE))
                .padding([2, 8])
                .style(button::subtle)
                .on_press(Message::Edit),
            button(text("Export…").size(TEXT_SIZE))
                .padding([2, 8])
                .style(button::subtle)
                .on_press(Message::Export),
            text(count).size(TEXT_SIZE).style(text::secondary),
        ]
        .align_y(Center)
        .spacing(8)
        .padding([2, 0]);
        let body = responsive(move |size| {
            let room = size.width - ROW_PADDING.left - ROW_PADDING.right;
            let widths = self.widths(&schedule.fields, room);
            let header = self.headings(schedule, &widths, room);
            let table = self.table(doc, model, selected, size, widths);
            let all = mouse_area(column![header, rule::horizontal(1), table])
                .on_release(Message::Dropped)
                .on_exit(Message::Dropped);
            if self.grab.is_none() {
                return all.into();
            }
            all.on_move(|at| Message::Dragged(at.x))
                .interaction(Interaction::ResizingHorizontally)
                .into()
        });
        column![strip, body].into()
    }

    /// What each column is called, with sides that can be dragged.
    fn headings<'a>(
        &self,
        schedule: &paramaxis_core::Schedule,
        widths: &[f32],
        room: f32,
    ) -> Element<'a, Message> {
        let fields = schedule.fields.iter().zip(&self.kinds).zip(widths);
        let shown = fields.enumerate().filter(|(_, ((f, _), _))| !f.hidden);
        let cells = shown.map(|(i, ((field, kind), width))| {
            let unit = unit(*kind);
            let heading = match unit.is_empty() {
                _ if schedule.is_share(field.column) => format!("{} (%)", field.heading),
                true => field.heading.clone(),
                false => format!("{} ({unit})", field.heading),
            };
            let side = mouse_area(container(rule::vertical(1)).center_x(HANDLE).height(16))
                .on_press(Message::Grab(i, room))
                .on_double_click(Message::Fit(i))
                .interaction(Interaction::ResizingHorizontally);
            let name = cell(align_of(field, *kind), *width, label(heading, true));
            stack![name, right(side)].width(*width).into()
        });
        let names = row(cells.collect::<Vec<_>>());
        let mut widths = schedule
            .fields
            .iter()
            .zip(widths)
            .filter(|(f, _)| !f.hidden)
            .map(|(_, width)| *width);
        let over = schedule.headings_over().into_iter().map(|(name, count)| {
            let width: f32 = widths.by_ref().take(count).sum();
            let Some(name) = name else {
                return space().width(width).into();
            };
            let name = label(name.into(), true);
            column![
                cell(CellAlign::Centre, width, name),
                container(rule::horizontal(1)).padding([0, 6])
            ]
            .width(width)
            .into()
        });
        let over: Vec<_> = over.collect();
        column![(!over.is_empty()).then(|| row(over)), names]
            .spacing(2)
            .padding(ROW_PADDING.top(4).bottom(4))
            .into()
    }

    fn table<'a>(
        &'a self,
        doc: &'a Document,
        model: &'a BuildingModel,
        selected: &'a BTreeSet<ElementId>,
        size: Size,
        widths: Vec<f32>,
    ) -> Element<'a, Message> {
        let count = self.rows.len();
        // A couple of spare rows either side hide the frame it takes to catch up.
        let first = ((self.offset / ROW_HEIGHT) as usize)
            .saturating_sub(2)
            .min(count);
        let shown = (size.height / ROW_HEIGHT) as usize + 5;
        let last = (first + shown).min(count);
        let blank = |rows: usize| space().height(rows as f32 * ROW_HEIGHT);
        let rows = (first..last).map(|i| match &self.rows[i] {
            ScheduleRow::Elements(ids) => {
                self.elements_row(doc, model, selected, (i, ids), &widths)
            }
            ScheduleRow::Blank => blank(1).into(),
            ScheduleRow::Header(title) => {
                let title = if title.is_empty() { "(none)" } else { title };
                container(label(title.into(), true))
                    .padding(ROW_PADDING)
                    .height(ROW_HEIGHT)
                    .into()
            }
            ScheduleRow::Footer {
                title,
                count,
                totals,
            } => self.footer(doc, (title, *count, totals), &widths),
        });
        scrollable(column![blank(first), column(rows), blank(count - last)])
            .id(self.scroll_id())
            .on_scroll(Message::Scrolled)
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn elements_row<'a>(
        &'a self,
        doc: &'a Document,
        model: &BuildingModel,
        selected: &BTreeSet<ElementId>,
        (index, ids): (usize, &[ElementId]),
        widths: &[f32],
    ) -> Element<'a, Message> {
        let is_selected = ids.iter().any(|id| selected.contains(id));
        // Cells can be typed in once their row, and nothing else, is selected.
        let editing = selected.len() == ids.len() && ids.iter().all(|id| selected.contains(id));
        let schedule = doc.schedule(self.id).ok();
        let fields = schedule.map_or(&[][..], |s| &s.fields);
        let stripes = schedule.is_some_and(|s| s.look.stripes) && index % 2 == 1;
        // Stripes of a colour of their own are that, lighter, so that what is
        // written on them still reads in a dark theme.
        let tint = schedule.and_then(|s| s.look.tint).filter(|_| stripes);
        let tint = tint.map(|c| iced::Color::from_rgb8(c.r, c.g, c.b).scale_alpha(TINT));
        let cells = fields.iter().zip(&self.kinds).zip(widths).enumerate();
        let cells = cells.filter(|(_, ((f, _), _))| !f.hidden);
        let cells = cells.map(|(i, ((field, kind), width))| {
            let width = *width;
            let value =
                schedule.and_then(|s| doc.schedule_cell(s, field, ids, model, &self.worked));
            let color = doc.highlight_of(field, value.as_ref());
            // One that adds up several has no value of its own to change.
            let can_change = editing && !(field.total && ids.len() > 1);
            if can_change
                && let Some(picked) = picker(doc, (index, i), ids, field, *kind, value.as_ref())
            {
                let side = match align_of(field, *kind) {
                    CellAlign::Left => iced::Left,
                    CellAlign::Centre => Center.into(),
                    CellAlign::Right => Right,
                };
                return container(picked).width(width).align_x(side).into();
            }
            if can_change && is_editable(doc, ids, field.column, *kind) {
                let draft = self.draft.as_ref();
                let draft = draft.filter(|d| (d.row, d.field) == (index, i));
                let shown = draft.map_or_else(
                    || properties::shown(doc, value.as_ref()),
                    |d| d.typed.clone(),
                );
                let input = text_input("", &shown)
                    .id(format!("{} cell", field.heading))
                    .size(TEXT_SIZE)
                    .padding([0, 4])
                    .on_input(move |typed| Message::Typed(index, i, typed))
                    .on_submit(Message::Submitted);
                return container(input).width(width).into();
            }
            // Elements in a shared row may differ.
            let shown = match &value {
                None if ids.len() > 1 => "varies".into(),
                Some(v) if schedule.is_some_and(|s| s.is_share(field.column)) => percentage(v),
                value => in_cell(doc, value.as_ref()),
            };
            let shown = cell(align_of(field, *kind), width, label(shown, false));
            match color {
                None => shown,
                Some(c) => container(shown)
                    .width(width)
                    .style(move |_: &Theme| {
                        container::background(iced::Color::from_rgb8(c.r, c.g, c.b))
                    })
                    .into(),
            }
        });
        button(row(cells))
            .padding(ROW_PADDING)
            .height(ROW_HEIGHT)
            .width(Fill)
            .style(move |theme: &Theme, status| {
                let palette = theme.extended_palette();
                let pair = match (is_selected, status) {
                    (true, _) => palette.primary.weak,
                    (false, button::Status::Hovered) => palette.background.weak,
                    _ if stripes => palette.background.weakest,
                    _ => palette.background.base,
                };
                let color = match (is_selected, status, tint) {
                    (false, button::Status::Active, Some(tint)) => over(tint, pair.color),
                    _ => pair.color,
                };
                button::Style {
                    background: Some(color.into()),
                    text_color: pair.text,
                    ..Default::default()
                }
            })
            .on_press(Message::Selected(index))
            .into()
    }

    fn footer<'a>(
        &'a self,
        doc: &Document,
        (title, count, totals): (&str, usize, &[Option<Value>]),
        widths: &[f32],
    ) -> Element<'a, Message> {
        let schedule = doc.schedule(self.id).ok();
        let fields = schedule.map_or(&[][..], |s| &s.fields);
        let title = if title.is_empty() { "(none)" } else { title };
        let mut title = Some(format!("{title}: {count}"));
        let cells = totals
            .iter()
            .zip(&self.kinds)
            .zip(fields.iter().zip(widths));
        let cells = cells.filter(|(_, (f, _))| !f.hidden);
        let cells = cells.map(|((total, kind), (field, width))| {
            let shown = match total {
                Some(v) if schedule.is_some_and(|s| s.is_share(field.column)) => percentage(v),
                Some(v) => number_in_cell(v),
                // The title goes in the first cell that has room for it.
                None => title.take().unwrap_or_default(),
            };
            cell(align_of(field, *kind), *width, label(shown, true))
        });
        container(row(cells))
            .padding(ROW_PADDING)
            .height(ROW_HEIGHT)
            .width(Fill)
            .style(|theme: &Theme| {
                container::background(theme.extended_palette().background.weakest.color)
            })
            .into()
    }
}

/// What holds a parameter for some elements: they themselves, or their types.
pub fn holders(doc: &Document, ids: &[ElementId], parameter: ParameterId) -> Vec<ElementId> {
    match doc.scope_of(parameter) {
        Err(_) => vec![],
        Ok(ParameterScope::Instance) => ids.to_vec(),
        Ok(ParameterScope::Type) => {
            let types = ids.iter().filter_map(|id| doc.type_of(*id).ok());
            types.collect::<BTreeSet<_>>().into_iter().collect()
        }
    }
}

/// Whether a parameter can be changed for all of some elements.
fn is_open(doc: &Document, ids: &[ElementId], parameter: ParameterId) -> bool {
    let holders = holders(doc, ids, parameter);
    !holders.is_empty()
        && holders.iter().all(|id| {
            let parameter = doc.parameter(*id, parameter);
            parameter.is_ok_and(|p| !p.read_only)
        })
}

/// Whether a cell can be typed in.
fn is_editable(doc: &Document, ids: &[ElementId], column: Column, kind: DataType) -> bool {
    let Column::Parameter(parameter) = column else {
        return false;
    };
    let typed = !matches!(
        kind,
        DataType::YesNo | DataType::Element | DataType::Material | DataType::Choice
    );
    typed && is_open(doc, ids, parameter)
}

/// What to change a cell with that is picked rather than typed: a type, a
/// level or the like, one of a few names, or yes or no.
fn picker<'a>(
    doc: &Document,
    (row, at): (usize, usize),
    ids: &[ElementId],
    field: &ScheduleField,
    kind: DataType,
    value: Option<&Value>,
) -> Option<Element<'a, Message>> {
    let parameter = match field.column {
        Column::Parameter(parameter) => parameter,
        Column::Type => {
            let family = doc.family_of(*ids.first()?).ok()?;
            if ids.iter().any(|id| doc.family_of(*id) != Ok(family)) {
                return None;
            }
            let choice = |id| Choice {
                id: Some(id),
                name: doc.name(id).unwrap_or_default().into(),
            };
            let types: Vec<_> = doc.types_of(family).into_iter().map(choice).collect();
            let current = doc.type_of(ids[0]).ok();
            let same = ids.iter().all(|id| doc.type_of(*id).ok() == current);
            let current = current.filter(|_| same).map(choice);
            return Some(list(types, current, move |c| {
                Message::TypeChose(row, c.id.expect("types always have an id"))
            }));
        }
        _ => return None,
    };
    if !is_open(doc, ids, parameter) {
        return None;
    }
    Some(match kind {
        DataType::YesNo => {
            let on = matches!(value, Some(Value::YesNo(true)));
            let toggle = checkbox(on)
                .size(14)
                .on_toggle(move |on| Message::Chose(row, at, Value::YesNo(on)));
            container(toggle).padding([0, 4]).into()
        }
        DataType::Choice => {
            let ParameterId::BuiltIn(b) = parameter else {
                return None;
            };
            let current = match value {
                Some(Value::Choice(name)) => Some(name.clone()),
                _ => None,
            };
            list(doc.choices(b), current, move |name| {
                Message::Chose(row, at, Value::Choice(name))
            })
        }
        DataType::Element => {
            let all = properties::elements_for(doc, parameter);
            let current = match value {
                Some(Value::Element(current)) => all.iter().find(|c| c.id == *current).cloned(),
                _ => None,
            };
            list(all, current, move |c| {
                Message::Chose(row, at, Value::Element(c.id))
            })
        }
        _ => return None,
    })
}

fn list<'a, T: ToString + PartialEq + Clone + 'a>(
    all: Vec<T>,
    current: Option<T>,
    chose: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    pick_list(all, current, chose)
        .placeholder("varies")
        .text_size(TEXT_SIZE)
        .padding([0, 4])
        .width(Fill)
        .into()
}

fn unit(kind: DataType) -> &'static str {
    match kind {
        DataType::Length => "mm",
        DataType::Area => "m²",
        DataType::Volume => "m³",
        DataType::Angle => "°",
        _ => "",
    }
}

fn is_number(kind: DataType) -> bool {
    !unit(kind).is_empty()
        || matches!(
            kind,
            DataType::Number | DataType::Integer | DataType::Currency
        )
}

/// A column as it is headed, for printing.
pub struct Heading {
    pub heading: String,
    pub align: CellAlign,
    /// On paper, if it has one of its own.
    pub width: Option<f64>,
}

/// The columns that are not hidden.
pub fn columns(doc: &Document, schedule: &paramaxis_core::Schedule) -> Vec<Heading> {
    let columns = doc.columns_of(schedule);
    let fields = shown(schedule).map(|field| {
        let found = columns.iter().find(|(c, _, _)| *c == field.column);
        let kind = found.map_or(DataType::Text, |(_, _, kind)| *kind);
        Heading {
            heading: match unit(kind) {
                _ if schedule.is_share(field.column) => format!("{} (%)", field.heading),
                "" => field.heading.clone(),
                unit => format!("{} ({unit})", field.heading),
            },
            align: align_of(field, kind),
            width: field.width,
        }
    });
    fields.collect()
}

/// The colour that each column of a row is picked out in, if any.
pub fn highlights(
    doc: &Document,
    model: &BuildingModel,
    schedule: &paramaxis_core::Schedule,
    worked: &Worked,
    row: &ScheduleRow,
) -> Vec<Option<paramaxis_core::Color>> {
    let ScheduleRow::Elements(ids) = row else {
        return vec![None; shown(schedule).count()];
    };
    let fields = shown(schedule).map(|f| {
        f.highlight.as_ref()?;
        let value = doc.schedule_cell(schedule, f, ids, model, worked);
        doc.highlight_of(f, value.as_ref())
    });
    fields.collect()
}

/// What each column says in a row.
pub fn cells(
    doc: &Document,
    model: &BuildingModel,
    schedule: &paramaxis_core::Schedule,
    worked: &Worked,
    row: &ScheduleRow,
) -> Vec<String> {
    match row {
        ScheduleRow::Elements(ids) => {
            let fields = shown(schedule).map(|f| {
                let value = doc.schedule_cell(schedule, f, ids, model, worked);
                match &value {
                    None if ids.len() > 1 => "varies".into(),
                    Some(v) if schedule.is_share(f.column) => percentage(v),
                    value => in_cell(doc, value.as_ref()),
                }
            });
            fields.collect()
        }
        ScheduleRow::Footer {
            title,
            count,
            totals,
        } => {
            let mut title = Some(format!("{title}: {count}"));
            let cells = totals.iter().zip(&schedule.fields);
            let cells = cells.filter(|(_, f)| !f.hidden);
            let cells = cells.map(|(total, f)| match total {
                Some(v) if schedule.is_share(f.column) => percentage(v),
                Some(v) => number_in_cell(v),
                None => title.take().unwrap_or_default(),
            });
            cells.collect()
        }
        ScheduleRow::Header(title) => vec![title.clone()],
        ScheduleRow::Blank => vec![String::new(); shown(schedule).count()],
    }
}

fn shown(schedule: &paramaxis_core::Schedule) -> impl Iterator<Item = &ScheduleField> {
    schedule.fields.iter().filter(|f| !f.hidden)
}

fn align_of(field: &ScheduleField, kind: DataType) -> CellAlign {
    // Numbers line up on the right.
    let usual = match is_number(kind) {
        true => CellAlign::Right,
        false => CellAlign::Left,
    };
    field.align.unwrap_or(usual)
}

/// The whole schedule as text that spreadsheets open, with commas between.
pub fn delimited(doc: &Document, model: &BuildingModel, id: ElementId) -> Option<String> {
    let schedule = doc.schedule(id).ok()?;
    let line = |cells: Vec<String>| {
        let cells = cells.into_iter().map(|c| {
            let plain = !c.contains([',', '"', '\n', '\r']);
            // Spreadsheets run text that starts like this as a formula.
            let risky =
                c.starts_with(['=', '+', '@']) || c.starts_with('-') && c.parse::<f64>().is_err();
            match (plain, risky) {
                (true, false) => c,
                (_, true) => format!("\"'{}\"", c.replace('"', "\"\"")),
                _ => format!("\"{}\"", c.replace('"', "\"\"")),
            }
        });
        cells.collect::<Vec<_>>().join(",") + "\r\n"
    };
    let headings = columns(doc, schedule).into_iter().map(|h| h.heading);
    // So that spreadsheets know it is UTF-8.
    let mut out = String::from("\u{feff}") + &line(headings.collect());
    let model = &*doc.model_listed(id, model);
    let rows = doc.schedule_rows(id, model).ok()?;
    let worked = doc.schedule_worked(schedule, &rows, model);
    for row in rows {
        out += &line(cells(doc, model, schedule, &worked, &row));
    }
    Some(out)
}

/// A value without its unit, which the heading gives.
fn in_cell(doc: &Document, value: Option<&Value>) -> String {
    match value {
        Some(v) if is_number(v.data_type()) => number_in_cell(v),
        value => properties::shown(doc, value),
    }
}

/// A percentage, whose sign is in the heading.
fn percentage(value: &Value) -> String {
    match value {
        Value::Number(v) => format!("{v:.1}"),
        other => number_in_cell(other),
    }
}

/// Numbers in a column have as many places as each other, so they line up.
fn number_in_cell(value: &Value) -> String {
    match value {
        Value::Length(v) => format!("{v:.0}"),
        Value::Area(v) => format!("{:.2}", v / 1e6),
        Value::Volume(v) => format!("{:.3}", v / 1e9),
        Value::Angle(v) => format!("{:.2}", v.to_degrees()),
        Value::Currency(v) => format!("{v:.2}"),
        Value::Number(v) => properties::number(*v, ""),
        Value::Integer(v) => v.to_string(),
        _ => String::new(),
    }
}

fn label<'a>(value: String, heading: bool) -> text::Text<'a> {
    let label = text(value).size(TEXT_SIZE).wrapping(text::Wrapping::None);
    // The bundled font has no bold, so headings and totals are coloured.
    if heading {
        label.style(text::primary)
    } else {
        label
    }
}

fn cell<'a>(align: CellAlign, width: f32, label: text::Text<'a>) -> Element<'a, Message> {
    // Clear of the side that is dragged.
    let padding = Padding::ZERO.right(HANDLE);
    let cell = container(label).width(width).padding(padding).clip(true);
    match align {
        CellAlign::Left => cell,
        CellAlign::Centre => cell.align_x(Center),
        CellAlign::Right => cell.align_x(Right),
    }
    .into()
}

#[cfg(test)]
mod colour_tests {
    use super::*;

    #[test]
    fn stripes_show_through_to_what_is_under_them() {
        let red = iced::Color::from_rgb(1.0, 0.0, 0.0).scale_alpha(TINT);
        let mixed = over(red, iced::Color::WHITE);
        assert!((mixed.r - 1.0).abs() < 1e-6);
        assert!((mixed.g - (1.0 - TINT)).abs() < 1e-6);
        let dark = over(red, iced::Color::BLACK);
        assert!((dark.r - TINT).abs() < 1e-6 && dark.g.abs() < 1e-6);
    }
}
