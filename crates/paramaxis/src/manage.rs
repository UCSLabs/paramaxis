//! The dialogs for phases and design options.

use std::collections::BTreeMap;

use iced::widget::{
    button, center, column, container, opaque, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{Document, ElementId};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Phases,
    Options,
}

/// A dialog while it is open.
#[derive(Debug, Clone)]
pub struct Manage {
    pub page: Page,
    /// Names typed but not yet applied.
    pub names: BTreeMap<ElementId, String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Typed(ElementId, String),
    Submitted,
    /// Adds a phase after another, or before them all.
    AddPhase(Option<ElementId>),
    /// Merges the first phase into the second.
    Combine(ElementId, ElementId),
    AddSet,
    AddOption(ElementId),
    DuplicateOption(ElementId),
    MakePrimary(ElementId),
    /// Goes to work on an option, or back to the main model.
    Edit(Option<ElementId>),
    /// Moves what is selected into an option, or the main model.
    Assign(Option<ElementId>),
    Accept(ElementId),
    /// Deletes an option or a whole set.
    Delete(ElementId),
    Close,
}

fn action<'a>(label: &'a str, message: Option<Message>) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([4, 10])
        .style(button::secondary)
        .on_press_maybe(message)
        .into()
}

impl Manage {
    pub fn new(page: Page) -> Self {
        Self {
            page,
            names: BTreeMap::new(),
        }
    }

    pub fn view<'a>(&'a self, doc: &'a Document, selected: usize) -> Element<'a, Message> {
        let contents = match self.page {
            Page::Phases => self.phases(doc),
            Page::Options => self.options(doc, selected),
        };
        let card = container(contents)
            .width(720)
            .height(520)
            .padding(18)
            .style(container::bordered_box);
        opaque(
            center(card).style(|theme: &Theme| {
                container::background(theme.palette().text.scale_alpha(0.35))
            }),
        )
    }

    fn name<'a>(&'a self, doc: &'a Document, id: ElementId) -> Element<'a, Message> {
        let current = doc.name(id).unwrap_or_default();
        let shown = self.names.get(&id).map_or(current, String::as_str);
        text_input("Name", shown)
            .id(format!("name {id}"))
            .size(TEXT_SIZE)
            .padding([3, 6])
            .on_input(move |typed| Message::Typed(id, typed))
            .on_submit(Message::Submitted)
            .into()
    }

    fn phases<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let phases = doc.phases();
        let rows = phases.iter().enumerate().map(|(i, id)| {
            let beside = |i: Option<usize>| i.and_then(|i| phases.get(i).copied());
            let combine = |to: Option<ElementId>| to.map(|to| Message::Combine(*id, to));
            row![
                text(i + 1).size(TEXT_SIZE).width(20),
                self.name(doc, *id),
                action("Add after", Some(Message::AddPhase(Some(*id)))),
                action("Merge into earlier", combine(beside(i.checked_sub(1)))),
                action("Merge into later", combine(beside(Some(i + 1)))),
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        });
        let faint = |label| text(label).size(11).style(text::secondary);
        column![
            text("Phases").size(16),
            text("The stages of the work, from the earliest to the latest.").size(TEXT_SIZE),
            row![
                faint("PAST"),
                space().width(Fill),
                action("Add before all", Some(Message::AddPhase(None))),
            ]
            .align_y(Center),
            scrollable(column(rows).spacing(6)).height(Fill),
            faint("FUTURE"),
            row![space().width(Fill), action("Done", Some(Message::Close))],
        ]
        .spacing(10)
        .into()
    }

    fn options<'a>(&'a self, doc: &'a Document, selected: usize) -> Element<'a, Message> {
        let active = doc.active_option();
        let any = selected > 0;
        let mut rows = column![].spacing(8);
        for set in doc.option_sets() {
            let primary = doc.option_set(set).map(|s| s.primary).ok();
            rows = rows.push(
                row![
                    self.name(doc, set),
                    action("Add option", Some(Message::AddOption(set))),
                    action("Accept primary", Some(Message::Accept(set))),
                    action("Delete set", Some(Message::Delete(set))),
                ]
                .spacing(6)
                .align_y(Center),
            );
            for option in doc.options_in(set) {
                let is_primary = primary == Some(option);
                let editing = active == Some(option);
                rows = rows.push(
                    row![
                        space().width(18),
                        self.name(doc, option),
                        action(
                            if editing { "Stop editing" } else { "Edit" },
                            Some(Message::Edit((!editing).then_some(option))),
                        ),
                        action(
                            if is_primary {
                                "Primary"
                            } else {
                                "Make primary"
                            },
                            (!is_primary).then_some(Message::MakePrimary(option)),
                        ),
                        action(
                            "Put selection in",
                            any.then_some(Message::Assign(Some(option))),
                        ),
                        action("Duplicate", Some(Message::DuplicateOption(option))),
                        action("Delete", (!is_primary).then_some(Message::Delete(option))),
                    ]
                    .spacing(6)
                    .align_y(Center),
                );
            }
        }
        let editing = match active {
            Some(option) => doc.name(option).unwrap_or_default(),
            None => "Main Model",
        };
        column![
            text("Design Options").size(16),
            row![
                text(format!("Now editing: {editing}"))
                    .size(TEXT_SIZE)
                    .width(Fill),
                action(
                    "Put selection in main model",
                    any.then_some(Message::Assign(None))
                ),
                action("New option set", Some(Message::AddSet)),
            ]
            .spacing(6)
            .align_y(Center),
            rule::horizontal(1),
            scrollable(rows).height(Fill),
            text("Views show the option being edited, and the primary one of every other set.")
                .size(11)
                .style(text::secondary),
            row![space().width(Fill), action("Done", Some(Message::Close))],
        ]
        .spacing(10)
        .into()
    }
}
