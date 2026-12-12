//! Project Browser: opens views and palettes.

use std::fmt;

use iced::widget::{button, column, container, pick_list, scrollable, text};
use iced::{Element, Fill, Theme, padding};
use paramaxis_core::{Category, CategoryKind, Document};

use paramaxis_tools::Facing;

use crate::dock::{Dock, Panel};
use crate::elevation::Source;

#[derive(Debug, Clone)]
pub enum Message {
    Open(Panel),
    NewSchedule(Category),
}

/// A category that can be scheduled.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scheduled(Category);

impl fmt::Display for Scheduled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

fn scheduled() -> Vec<Scheduled> {
    let categories = Category::ALL.iter().filter(|c| {
        (c.kind() == CategoryKind::Model && **c != Category::RoomSeparation)
            || matches!(c, Category::Levels | Category::Grids)
    });
    let mut categories: Vec<_> = categories.copied().map(Scheduled).collect();
    categories.sort_by_key(|c| c.0.name());
    categories
}

pub fn view<'a>(doc: &'a Document, dock: &Dock) -> Element<'a, Message> {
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
            .on_press(Message::Open(panel))
            .into()
    };
    let plans = |ceiling: bool| {
        let views = doc.views().into_iter();
        let views = views.filter(move |(_, kind)| kind.is_ceiling() == ceiling);
        let items = views.map(|(id, _)| {
            let name = doc.name(id).unwrap_or_default();
            item(name.to_string(), Panel::Plan(id))
        });
        column(items)
    };
    let elevations = Facing::ALL.map(|facing| {
        let panel = Panel::Elevation(Source::Facing(facing));
        item(facing.name().to_string(), panel)
    });
    let sections = doc.sections().into_iter().map(|id| {
        let name = doc.name(id).unwrap_or_default();
        item(name.to_string(), Panel::Elevation(Source::Section(id)))
    });
    let schedules = doc.schedules().into_iter().map(|id| {
        let name = doc.name(id).unwrap_or_default();
        item(name.to_string(), Panel::Schedule(id))
    });
    let new_schedule = pick_list(scheduled(), None::<Scheduled>, |c| {
        Message::NewSchedule(c.0)
    })
    .placeholder("New schedule…")
    .text_size(12)
    .padding([2, 8])
    .width(Fill);
    let others = [Panel::Properties, Panel::History].map(|panel| item(panel.title(doc), panel));
    let indent = padding::left(8);
    scrollable(
        column![
            heading("Floor Plans"),
            plans(false).padding(indent),
            heading("Ceiling Plans"),
            plans(true).padding(indent),
            heading("Elevations"),
            column(elevations).padding(indent),
            heading("Sections"),
            column(sections).padding(indent),
            heading("3D Views"),
            column([item(Panel::View.title(doc), Panel::View)]).padding(indent),
            heading("Schedules"),
            column(schedules).padding(indent),
            container(new_schedule).padding(indent),
            heading("Palettes"),
            column(others).padding(indent),
        ]
        .spacing(3)
        .padding(8),
    )
    .width(Fill)
    .height(Fill)
    .into()
}
