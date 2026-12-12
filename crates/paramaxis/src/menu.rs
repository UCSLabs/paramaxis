//! The right-click menu, and the dialog that narrows a selection by category.

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{
    Column, button, center, checkbox, column, container, mouse_area, opaque, pin, responsive, row,
    rule, space, text,
};
use iced::{Center, Element, Fill, Point, Theme, Vector, mouse};
use paramaxis_core::{Category, Document, ElementId};

use crate::dock::Panel;

const WIDTH: f32 = 250.0;
const ITEM_HEIGHT: f32 = 24.0;
const RULE_HEIGHT: f32 = 7.0;
const TEXT_SIZE: f32 = 12.0;
/// Pointer travel that turns a right click into a drag.
const THRESHOLD: f32 = 4.0;

/// Moving a view with the middle or right button. A right click that goes
/// nowhere opens the menu instead.
#[derive(Debug)]
pub struct Drag {
    button: mouse::Button,
    start: Point,
    last: Point,
    moving: bool,
}

impl Drag {
    pub fn new(button: mouse::Button, at: Point) -> Self {
        Self {
            button,
            start: at,
            last: at,
            moving: button != mouse::Button::Right,
        }
    }

    pub fn button(&self) -> mouse::Button {
        self.button
    }

    /// How far to move the view, once it is clear that it should.
    pub fn moved(&mut self, to: Point) -> Option<Vector> {
        self.moving |= self.start.distance(to) > THRESHOLD;
        if !self.moving {
            return None;
        }
        let moved = to - self.last;
        self.last = to;
        Some(moved)
    }

    /// Where to open the menu, if this was only a click.
    pub fn clicked(&self) -> Option<Point> {
        (!self.moving).then_some(self.start)
    }
}

/// The menu while it is open.
#[derive(Debug, Clone)]
pub struct Menu {
    /// In the window.
    pub at: Point,
    /// The view it was opened in.
    pub panel: Panel,
}

pub enum Item<M> {
    Action {
        label: String,
        shortcut: String,
        /// `None` if it cannot be done now.
        message: Option<M>,
    },
    Toggle(String, bool, M),
    Rule,
}

pub fn overlay<'a, M: Clone + 'a>(
    at: Point,
    items: impl Fn() -> Vec<Item<M>> + 'a,
    close: M,
) -> Element<'a, M> {
    let outside = close.clone();
    let placed = responsive(move |size| {
        let items = items();
        let heights = items.iter().map(|item| match item {
            Item::Rule => RULE_HEIGHT,
            _ => ITEM_HEIGHT,
        });
        let height: f32 = heights.sum::<f32>() + 10.0;
        // Kept on screen, however near an edge the click was.
        let x = at.x.min(size.width - WIDTH).max(0.0);
        let y = at.y.min(size.height - height).max(0.0);
        let list = Column::with_children(items.into_iter().map(draw));
        let card = container(list)
            .width(WIDTH)
            .padding(4)
            .style(container::bordered_box);
        pin(opaque(card)).position(Point::new(x, y)).into()
    });
    // A click anywhere else only closes the menu.
    opaque(
        mouse_area(placed)
            .on_press(outside)
            .on_right_press(close.clone())
            .on_middle_press(close),
    )
}

fn draw<'a, M: Clone + 'a>(item: Item<M>) -> Element<'a, M> {
    let (label, shortcut, message) = match item {
        Item::Rule => return container(rule::horizontal(1)).padding([3, 4]).into(),
        Item::Action {
            label,
            shortcut,
            message,
        } => (label, shortcut, message),
        Item::Toggle(label, on, message) => {
            let shown = if on { "shown" } else { "" };
            (label, shown.to_string(), Some(message))
        }
    };
    let label = text(label).size(TEXT_SIZE).wrapping(text::Wrapping::None);
    let shortcut = text(shortcut).size(TEXT_SIZE).style(text::secondary);
    button(row![container(label).width(Fill).clip(true), shortcut].align_y(Center))
        .width(Fill)
        .height(ITEM_HEIGHT)
        .padding([3, 10])
        .style(button::subtle)
        .on_press_maybe(message)
        .into()
}

/// The dialog that narrows a selection.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Categories to leave out.
    unchecked: BTreeSet<Category>,
}

#[derive(Debug, Clone)]
pub enum FilterMessage {
    Check(Category, bool),
    CheckAll(bool),
    Ok,
    Cancel,
    Apply,
}

/// How many of each category are selected.
fn counts(doc: &Document, selected: &BTreeSet<ElementId>) -> BTreeMap<Category, usize> {
    let mut counts = BTreeMap::new();
    for category in selected.iter().filter_map(|id| doc.category(*id).ok()) {
        *counts.entry(category).or_default() += 1;
    }
    counts
}

impl Filter {
    pub fn check(&mut self, category: Category, on: bool) {
        if on {
            self.unchecked.remove(&category);
        } else {
            self.unchecked.insert(category);
        }
    }

    pub fn check_all(&mut self, doc: &Document, selected: &BTreeSet<ElementId>, on: bool) {
        self.unchecked = if on {
            BTreeSet::new()
        } else {
            counts(doc, selected).into_keys().collect()
        };
    }

    /// What stays selected.
    pub fn apply(&self, doc: &Document, selected: &BTreeSet<ElementId>) -> BTreeSet<ElementId> {
        let kept = selected.iter().copied().filter(|id| {
            let category = doc.category(*id);
            category.is_ok_and(|c| !self.unchecked.contains(&c))
        });
        kept.collect()
    }

    pub fn view<'a>(
        &self,
        doc: &Document,
        selected: &BTreeSet<ElementId>,
    ) -> Element<'a, FilterMessage> {
        let counts = counts(doc, selected);
        let kept = counts.iter().filter(|(c, _)| !self.unchecked.contains(c));
        let total: usize = kept.map(|(_, n)| n).sum();
        let rows = counts.into_iter().map(|(category, count)| {
            let on = !self.unchecked.contains(&category);
            let check = checkbox(on)
                .label(category.name())
                .size(14)
                .text_size(13)
                .on_toggle(move |on| FilterMessage::Check(category, on));
            row![check, space().width(Fill), text(count).size(13)].into()
        });
        let action = |label, message, style: fn(&Theme, button::Status) -> button::Style| {
            button(text(label).size(13))
                .padding([5, 12])
                .style(style)
                .on_press(message)
        };
        let card = column![
            text("Filter selection").size(16),
            column(rows).spacing(6),
            row![
                action("Check all", FilterMessage::CheckAll(true), button::subtle),
                action("Check none", FilterMessage::CheckAll(false), button::subtle),
            ],
            rule::horizontal(1),
            row![
                text("Total selected").size(13),
                space().width(Fill),
                text(total).size(13)
            ],
            row![
                action("OK", FilterMessage::Ok, button::primary),
                action("Cancel", FilterMessage::Cancel, button::secondary),
                action("Apply", FilterMessage::Apply, button::secondary),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .width(300);
        let card = container(card).padding(20).style(container::bordered_box);
        opaque(
            center(card).style(|theme: &Theme| {
                container::background(theme.palette().text.scale_alpha(0.35))
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_right_click_becomes_a_drag_only_once_it_moves() {
        let at = |x| Point::new(x, 0.0);
        let mut drag = Drag::new(mouse::Button::Right, at(0.0));
        assert_eq!(drag.moved(at(2.0)), None);
        assert_eq!(drag.clicked(), Some(at(0.0)));
        // None of the movement is lost.
        assert_eq!(drag.moved(at(10.0)), Some(Vector::new(10.0, 0.0)));
        assert_eq!(drag.moved(at(9.0)), Some(Vector::new(-1.0, 0.0)));
        assert_eq!(drag.clicked(), None);
        let mut middle = Drag::new(mouse::Button::Middle, at(0.0));
        assert_eq!(middle.moved(at(1.0)), Some(Vector::new(1.0, 0.0)));
        assert_eq!(middle.clicked(), None);
    }
}
