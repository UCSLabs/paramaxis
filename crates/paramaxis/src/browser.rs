//! Project Browser: opens views and palettes.

use iced::widget::{button, column, scrollable, text};
use iced::{Element, Fill, Theme, padding};
use paramaxis_core::Document;

use crate::dock::{Dock, Panel};

#[derive(Debug, Clone)]
pub struct Open(pub Panel);

pub fn view<'a>(doc: &'a Document, dock: &Dock) -> Element<'a, Open> {
    let heading = |label| text(label).size(12).style(text::secondary);
    let item = |label: String, panel| {
        let visible = dock.is_visible(panel);
        button(text(label).size(12))
            .padding([2, 8])
            .width(Fill)
            .style(move |theme: &Theme, status| {
                let palette = theme.extended_palette();
                let hovered = status == button::Status::Hovered;
                button::Style {
                    background: hovered.then(|| palette.background.weak.color.into()),
                    text_color: if visible {
                        palette.primary.base.color
                    } else {
                        palette.background.base.text
                    },
                    ..Default::default()
                }
            })
            .on_press(Open(panel))
            .into()
    };
    let plans = doc.levels().into_iter().map(|level| {
        let name = doc.name(level).unwrap_or_default();
        item(name.to_string(), Panel::Plan(level))
    });
    let others = [Panel::Schedule, Panel::Properties, Panel::History]
        .map(|panel| item(panel.title(doc), panel));
    let indent = padding::left(8);
    scrollable(
        column![
            heading("Floor Plans"),
            column(plans).padding(indent),
            heading("3D Views"),
            column([item(Panel::View.title(doc), Panel::View)]).padding(indent),
            heading("Schedules and palettes"),
            column(others).padding(indent),
        ]
        .spacing(3)
        .padding(8),
    )
    .width(Fill)
    .height(Fill)
    .into()
}
