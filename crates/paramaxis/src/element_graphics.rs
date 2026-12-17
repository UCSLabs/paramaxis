//! What is selected, drawn otherwise in the view being worked in alone.

use std::collections::BTreeSet;

use iced::widget::{checkbox, column, row, space, text};
use iced::{Center, Element, Fill};
use paramaxis_core::{CategoryKind, Color, Document, ElementId, Graphics, LinePattern};

use crate::app::App;
use crate::dialog::{self, action};
use crate::dock::Panel;
use crate::visibility::{colors, line_patterns, pens};

const TEXT_SIZE: f32 = 12.0;

/// What is chosen, before it is kept.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub graphics: Graphics,
    /// How many are being changed, and in what view.
    count: usize,
    view: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    Color(Option<Color>),
    Faded(bool),
    Weight(Option<u8>),
    Cut(Option<u8>),
    Pattern(Option<LinePattern>),
    Usual,
    Cancel,
    Apply,
}

pub fn view<'a>(draft: &'a Draft, doc: &'a Document) -> Element<'a, Message> {
    let current = draft.graphics;
    let line = |label| text(label).size(TEXT_SIZE).width(200);
    let model = CategoryKind::Model;
    let (many, its) = match draft.count {
        1 => ("One element".to_string(), "its"),
        n => (format!("{n} elements"), "their"),
    };
    column![
        text(format!(
            "{many}, in {} only. This goes over {its} category and filters.",
            draft.view
        ))
        .size(TEXT_SIZE),
        row![line("Colour"), colors(current.color, Message::Color)].align_y(Center),
        row![
            line("Faded"),
            checkbox(current.halftone)
                .size(14)
                .on_toggle(Message::Faded)
        ]
        .align_y(Center),
        row![
            line("Thickness"),
            pens(doc, model, current.weight, Message::Weight)
        ]
        .align_y(Center),
        row![
            line("Thickness where cut through"),
            pens(doc, model, current.cut_weight, Message::Cut)
        ]
        .align_y(Center),
        row![
            line("Pattern"),
            line_patterns(doc, current.pattern, Message::Pattern)
        ]
        .align_y(Center),
        space().height(Fill),
        row![
            action("As usual", Some(Message::Usual)),
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("OK", Some(Message::Apply)),
        ]
        .spacing(6),
    ]
    .spacing(12)
    .into()
}

impl App {
    /// Starts from how the first of what is selected is drawn in the view.
    pub fn open_element_graphics(&mut self) {
        let selected: BTreeSet<_> = (*self.view.selected).clone();
        let first = selected.first().copied();
        let panel = self.active_view();
        let graphics = match (panel, first) {
            (Some(panel), Some(first)) => self.own_graphics(panel, first),
            _ => None,
        };
        let view = panel.map(|p| p.title(&self.doc)).unwrap_or_default();
        self.review.element_graphics = Draft {
            graphics: graphics.unwrap_or_default(),
            count: selected.len(),
            view,
        };
    }

    fn own_graphics(&self, panel: Panel, id: ElementId) -> Option<Graphics> {
        match panel {
            Panel::Plan(view) => self.doc.element_graphics_in(view).ok()?.get(&id).copied(),
            panel => {
                let side = self.side_of(panel)?;
                self.doc.upright(side).element_graphics.get(&id).copied()
            }
        }
    }

    /// Whether what is selected can be drawn otherwise where it is being worked on.
    pub fn can_draw_otherwise(&self) -> bool {
        let shown = self
            .active_view()
            .is_some_and(|panel| matches!(panel, Panel::Plan(_)) || self.side_of(panel).is_some());
        shown && !self.view.selected.is_empty()
    }

    pub fn update_element_graphics(&mut self, message: Message) {
        let draft = &mut self.review.element_graphics;
        let g = &mut draft.graphics;
        match message {
            Message::Color(color) => g.color = color,
            Message::Faded(on) => g.halftone = on,
            Message::Weight(weight) => g.weight = weight,
            Message::Cut(weight) => g.cut_weight = weight,
            Message::Pattern(pattern) => g.pattern = pattern,
            Message::Usual => *g = Graphics::default(),
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                let graphics = *g;
                self.draw_selected_otherwise(graphics);
                if self.notice.is_none() {
                    self.review.page = None;
                }
            }
        }
    }

    fn draw_selected_otherwise(&mut self, graphics: Graphics) {
        let selected: BTreeSet<_> = (*self.view.selected).clone();
        let Some(panel) = self.active_view().filter(|_| !selected.is_empty()) else {
            return;
        };
        self.notice = None;
        let name = "Override Graphics in View";
        if let Panel::Plan(view) = panel {
            self.change(name, |t| t.set_element_graphics(view, &selected, graphics));
        } else if let Some(side) = self.side_of(panel) {
            let mut upright = self.doc.upright(side);
            for id in selected {
                match graphics.is_usual() {
                    true => drop(upright.element_graphics.remove(&id)),
                    false => drop(upright.element_graphics.insert(id, graphics)),
                }
            }
            self.change(name, |t| t.set_upright(upright));
        }
    }
}
