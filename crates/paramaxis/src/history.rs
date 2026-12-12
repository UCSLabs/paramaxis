//! The undo history as a palette.

use iced::widget::{button, column, scrollable, text};
use iced::{Element, Fill, Theme};
use paramaxis_core::Document;

const SHOWN: usize = 200;

#[derive(Debug, Clone)]
pub enum Message {
    Undo(usize),
    Redo(usize),
}

/// Oldest at the top, undone steps greyed below. Clicking a step returns to just after it.
pub fn view(doc: &Document) -> Element<'_, Message> {
    let done: Vec<_> = doc.undo_names().take(SHOWN).collect();
    let undoable = done
        .iter()
        .enumerate()
        .rev()
        .map(|(i, name)| entry(name, true, (i > 0).then_some(Message::Undo(i))));
    let undone = doc
        .redo_names()
        .take(SHOWN)
        .enumerate()
        .map(|(i, name)| entry(name, false, Some(Message::Redo(i + 1))));
    scrollable(column(undoable.chain(undone)).width(Fill))
        .height(Fill)
        .into()
}

fn entry(name: &str, done: bool, message: Option<Message>) -> Element<'_, Message> {
    button(text(name.to_string()).size(12))
        .padding([3, 8])
        .width(Fill)
        .style(move |theme: &Theme, status| {
            let palette = theme.extended_palette();
            let hovered = status == button::Status::Hovered;
            button::Style {
                background: hovered.then(|| palette.background.weak.color.into()),
                text_color: if done {
                    palette.background.base.text
                } else {
                    palette.background.strong.color
                },
                ..Default::default()
            }
        })
        .on_press_maybe(message)
        .into()
}
