//! Wall schedule: a table of every wall that only builds the rows on screen.

use std::collections::BTreeSet;

use iced::widget::scrollable::{AbsoluteOffset, Viewport};
use iced::widget::{
    Id, button, column, container, operation, responsive, row, rule, scrollable, space, text,
};
use iced::{Element, Fill, Padding, Right, Size, Task, Theme};
use paramaxis_core::{BuiltIn, Document, ElementId, Value};

use crate::plan::Shapes;

const ROW_HEIGHT: f32 = 22.0;
const TEXT_SIZE: f32 = 12.0;
/// Leaves room on the right for the scrollbar.
const ROW_PADDING: Padding = Padding {
    top: 2.0,
    bottom: 2.0,
    left: 8.0,
    right: 18.0,
};
const COLUMNS: [(&str, u16); 7] = [
    ("Mark", 3),
    ("Base level", 3),
    ("Type", 5),
    ("Length (mm)", 3),
    ("Height (mm)", 3),
    ("Area (m²)", 3),
    ("Volume (m³)", 3),
];

#[derive(Debug, Clone)]
pub enum Message {
    Scrolled(Viewport),
    Selected(ElementId),
}

pub struct Schedule {
    pub walls: Vec<ElementId>,
    /// Kept here because iced forgets a scrollable's position when its tab is hidden.
    offset: f32,
    height: f32,
}

impl Schedule {
    pub fn new(doc: &Document) -> Self {
        let mut schedule = Self {
            walls: vec![],
            offset: 0.0,
            height: 300.0,
        };
        schedule.refresh(doc);
        schedule
    }

    pub fn refresh(&mut self, doc: &Document) {
        self.walls = doc
            .types_of(doc.wall_family())
            .into_iter()
            .flat_map(|t| doc.instances_of(t))
            .collect();
    }

    pub fn scrolled(&mut self, viewport: Viewport) {
        self.offset = viewport.absolute_offset().y;
        self.height = viewport.bounds().height;
    }

    pub fn scroll_to<T>(&self, y: f32) -> Task<T> {
        operation::scroll_to(Id::new("schedule"), AbsoluteOffset { x: 0.0, y })
    }

    /// Puts the scroll position back after the table has been rebuilt.
    pub fn restore<T>(&self) -> Task<T> {
        self.scroll_to(self.offset)
    }

    pub fn max_offset(&self) -> f32 {
        (self.walls.len() as f32 * ROW_HEIGHT - self.height).max(0.0)
    }

    /// Scrolls to a wall unless it is already on screen.
    pub fn reveal<T>(&self, wall: ElementId) -> Task<T> {
        let Some(i) = self.walls.iter().position(|w| *w == wall) else {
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
        shapes: &'a Shapes,
        selected: &'a BTreeSet<ElementId>,
    ) -> Element<'a, Message> {
        let header = row(COLUMNS
            .iter()
            .enumerate()
            .map(|(i, (title, width))| cell(i, title.to_string(), *width)))
        .padding(ROW_PADDING.top(4).bottom(4));
        let body = responsive(move |size| self.rows(doc, shapes, selected, size));
        column![header, rule::horizontal(1), body].into()
    }

    fn rows<'a>(
        &'a self,
        doc: &'a Document,
        shapes: &'a Shapes,
        selected: &'a BTreeSet<ElementId>,
        size: Size,
    ) -> Element<'a, Message> {
        let count = self.walls.len();
        // A couple of spare rows either side hide the frame it takes to catch up.
        let first = ((self.offset / ROW_HEIGHT) as usize)
            .saturating_sub(2)
            .min(count);
        let shown = (size.height / ROW_HEIGHT) as usize + 5;
        let last = (first + shown).min(count);
        let blank = |rows: usize| space().height(rows as f32 * ROW_HEIGHT);
        let rows = self.walls[first..last]
            .iter()
            .map(|&wall| table_row(doc, shapes, wall, selected.contains(&wall)));
        scrollable(column![blank(first), column(rows), blank(count - last)])
            .id(Id::new("schedule"))
            .on_scroll(Message::Scrolled)
            .width(Fill)
            .height(Fill)
            .into()
    }
}

fn table_row<'a>(
    doc: &'a Document,
    shapes: &Shapes,
    wall: ElementId,
    selected: bool,
) -> Element<'a, Message> {
    let number = |v: f64, places| format!("{v:.places$}");
    let mark = match doc.parameter(wall, BuiltIn::Mark).map(|p| p.value) {
        Ok(Some(Value::Text(mark))) => mark,
        _ => String::new(),
    };
    let name = |id| doc.name(id).unwrap_or_default().to_string();
    let base = match doc
        .parameter(wall, BuiltIn::BaseConstraint)
        .map(|p| p.value)
    {
        Ok(Some(Value::Element(Some(level)))) => name(level),
        _ => String::new(),
    };
    let kind = doc.type_of(wall).map(name).unwrap_or_default();
    let cells = match shapes.get(&wall) {
        Some(s) => [
            mark,
            base,
            kind,
            number(s.geometry.length(), 0),
            number(s.geometry.height(), 0),
            number(s.area() / 1e6, 2),
            number(s.volume() / 1e9, 3),
        ],
        None => Default::default(),
    };
    let cells = cells
        .into_iter()
        .enumerate()
        .map(|(i, value)| cell(i, value, COLUMNS[i].1));
    button(row(cells))
        .padding(ROW_PADDING)
        .height(ROW_HEIGHT)
        .width(Fill)
        .style(move |theme: &Theme, status| {
            let palette = theme.extended_palette();
            let pair = match (selected, status) {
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
        .on_press(Message::Selected(wall))
        .into()
}

fn cell<'a>(index: usize, value: String, width: u16) -> Element<'a, Message> {
    let label = text(value).size(TEXT_SIZE).wrapping(text::Wrapping::None);
    let cell = container(label).width(iced::FillPortion(width)).clip(true);
    // Numbers line up on the right.
    if index >= 3 {
        cell.align_x(Right)
    } else {
        cell
    }
    .into()
}
