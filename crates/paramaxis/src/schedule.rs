//! A schedule as a table, which only builds the rows on screen.

use std::collections::BTreeSet;

use iced::widget::scrollable::{AbsoluteOffset, Viewport};
use iced::widget::{
    Id, button, column, container, operation, responsive, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Center, Element, Fill, FillPortion, Padding, Right, Size, Task, Theme};
use paramaxis_core::{
    BuildingModel, Column, DataType, Document, ElementId, ParameterId, ParameterScope, ScheduleRow,
    Value,
};

use crate::properties;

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
    /// Shows the schedule's settings.
    Edit,
    Export,
}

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
    /// Whether the model has changed since the rows were worked out.
    pub stale: bool,
    pub draft: Option<Draft>,
    /// Kept here because iced forgets a scrollable's position when its tab is hidden.
    offset: f32,
    height: f32,
}

impl Schedule {
    pub fn new(id: ElementId) -> Self {
        Self {
            id,
            rows: vec![],
            kinds: vec![],
            stale: true,
            draft: None,
            offset: 0.0,
            height: 300.0,
        }
    }

    pub fn refresh(&mut self, doc: &Document, model: &BuildingModel) {
        self.rows = doc.schedule_rows(self.id, model).unwrap_or_default();
        if let Ok(schedule) = doc.schedule(self.id) {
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
                elements: self.elements(row).to_vec(),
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
        let headings = schedule.fields.iter().zip(&self.kinds);
        let header = row(headings.map(|(field, kind)| {
            let unit = unit(*kind);
            let heading = match unit.is_empty() {
                true => field.heading.clone(),
                false => format!("{} ({unit})", field.heading),
            };
            cell(*kind, label(heading, true))
        }))
        .padding(ROW_PADDING.top(4).bottom(4));
        let body = responsive(move |size| self.table(doc, model, selected, size));
        column![strip, header, rule::horizontal(1), body].into()
    }

    fn table<'a>(
        &'a self,
        doc: &'a Document,
        model: &'a BuildingModel,
        selected: &'a BTreeSet<ElementId>,
        size: Size,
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
            ScheduleRow::Elements(ids) => self.elements_row(doc, model, selected, i, ids),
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
            } => self.footer(title, *count, totals),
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
        index: usize,
        ids: &[ElementId],
    ) -> Element<'a, Message> {
        let is_selected = ids.iter().any(|id| selected.contains(id));
        // Cells can be typed in once their row, and nothing else, is selected.
        let editing = selected.len() == ids.len() && ids.iter().all(|id| selected.contains(id));
        let schedule = doc.schedule(self.id).ok();
        let fields = schedule.map_or(&[][..], |s| &s.fields);
        let cells = fields.iter().zip(&self.kinds).enumerate();
        let cells = cells.map(|(i, (field, kind))| {
            let value = schedule.and_then(|s| doc.schedule_cell(s, field, ids, model));
            let color = doc.highlight_of(field, value.as_ref());
            if editing && is_editable(doc, ids, field.column, *kind) {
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
                return container(input).width(portion(*kind)).into();
            }
            // Elements in a shared row may differ.
            let shown = match &value {
                None if ids.len() > 1 => "varies".into(),
                value => in_cell(doc, value.as_ref()),
            };
            let shown = cell(*kind, label(shown, false));
            match color {
                None => shown,
                Some(c) => container(shown)
                    .width(portion(*kind))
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
                    _ => palette.background.base,
                };
                button::Style {
                    background: Some(pair.color.into()),
                    text_color: pair.text,
                    ..Default::default()
                }
            })
            .on_press(Message::Selected(index))
            .into()
    }

    fn footer<'a>(
        &'a self,
        title: &str,
        count: usize,
        totals: &[Option<Value>],
    ) -> Element<'a, Message> {
        let title = if title.is_empty() { "(none)" } else { title };
        let mut title = Some(format!("{title}: {count}"));
        let cells = totals.iter().zip(&self.kinds).map(|(total, kind)| {
            let shown = match total {
                Some(v) => number_in_cell(v),
                // The title goes in the first cell that has room for it.
                None => title.take().unwrap_or_default(),
            };
            cell(*kind, label(shown, true))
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

/// Whether a cell can be typed in. Type parameters are left to Edit Type, as
/// changing one reaches further than the row.
fn is_editable(doc: &Document, ids: &[ElementId], column: Column, kind: DataType) -> bool {
    let Column::Parameter(parameter) = column else {
        return false;
    };
    let typed = !matches!(
        kind,
        DataType::YesNo | DataType::Element | DataType::Material | DataType::Choice
    );
    let of_instances = match parameter {
        ParameterId::BuiltIn(b) => b.scope() == ParameterScope::Instance,
        ParameterId::User(_) => true,
    };
    typed
        && of_instances
        && ids.iter().all(|id| {
            let parameter = doc.parameter(*id, parameter);
            parameter.is_ok_and(|p| !p.read_only)
        })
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
    pub is_number: bool,
}

pub fn columns(doc: &Document, schedule: &paramaxis_core::Schedule) -> Vec<Heading> {
    let columns = doc.columns_of(schedule);
    let fields = schedule.fields.iter().map(|field| {
        let found = columns.iter().find(|(c, _, _)| *c == field.column);
        let kind = found.map_or(DataType::Text, |(_, _, kind)| *kind);
        Heading {
            heading: match unit(kind) {
                "" => field.heading.clone(),
                unit => format!("{} ({unit})", field.heading),
            },
            is_number: is_number(kind),
        }
    });
    fields.collect()
}

/// The colour that each column of a row is picked out in, if any.
pub fn highlights(
    doc: &Document,
    model: &BuildingModel,
    schedule: &paramaxis_core::Schedule,
    row: &ScheduleRow,
) -> Vec<Option<paramaxis_core::Color>> {
    let ScheduleRow::Elements(ids) = row else {
        return vec![None; schedule.fields.len()];
    };
    let fields = schedule.fields.iter().map(|f| {
        f.highlight.as_ref()?;
        let value = doc.schedule_cell(schedule, f, ids, model);
        doc.highlight_of(f, value.as_ref())
    });
    fields.collect()
}

/// What each column says in a row.
pub fn cells(
    doc: &Document,
    model: &BuildingModel,
    schedule: &paramaxis_core::Schedule,
    row: &ScheduleRow,
) -> Vec<String> {
    match row {
        ScheduleRow::Elements(ids) => {
            let fields = schedule.fields.iter().map(|f| {
                let value = doc.schedule_cell(schedule, f, ids, model);
                match &value {
                    None if ids.len() > 1 => "varies".into(),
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
            let cells = totals.iter().map(|total| match total {
                Some(v) => number_in_cell(v),
                None => title.take().unwrap_or_default(),
            });
            cells.collect()
        }
        ScheduleRow::Header(title) => vec![title.clone()],
    }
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
    for row in doc.schedule_rows(id, model).ok()? {
        out += &line(cells(doc, model, schedule, &row));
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

fn portion(kind: DataType) -> iced::Length {
    FillPortion(if is_number(kind) { 3 } else { 4 })
}

fn cell<'a>(kind: DataType, label: text::Text<'a>) -> Element<'a, Message> {
    let cell = container(label).width(portion(kind)).clip(true);
    // Numbers line up on the right.
    if is_number(kind) {
        cell.align_x(Right)
    } else {
        cell
    }
    .into()
}
