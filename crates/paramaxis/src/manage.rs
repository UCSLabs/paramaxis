//! The dialogs for phases and design options.

use std::collections::BTreeMap;

use iced::widget::{
    button, checkbox, column, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    CategoryKind, Document, ElementId, Graphics, PhaseFilter, PhaseStatus, Shown,
};

use crate::dialog::{self, action};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Phases,
    Options,
}

/// The pages of the dialog for phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PhaseTab {
    #[default]
    Phases,
    Filters,
    Graphics,
}

impl PhaseTab {
    const ALL: [Self; 3] = [Self::Phases, Self::Filters, Self::Graphics];

    fn name(self) -> &'static str {
        match self {
            Self::Phases => "Project phases",
            Self::Filters => "Phase filters",
            Self::Graphics => "Graphic overrides",
        }
    }
}

/// What a phase filter does with things of a status, by its name.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShownChoice(Shown);

impl std::fmt::Display for ShownChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

/// A dialog while it is open.
#[derive(Debug, Clone)]
pub struct Manage {
    pub page: Page,
    pub tab: PhaseTab,
    /// Names typed but not yet applied.
    pub names: BTreeMap<ElementId, String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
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
    /// Deletes an option or a whole set, or a phase filter.
    Delete(ElementId),
    Tab(PhaseTab),
    NewFilter,
    /// What a phase filter of the project's own does with things of a status.
    FilterShows(ElementId, PhaseStatus, Shown),
    /// How things of a status are drawn where a filter overrides them, or as
    /// usual.
    StatusLooks(PhaseStatus, Option<Graphics>),
    Close,
}

impl Manage {
    pub fn new(page: Page) -> Self {
        Self {
            page,
            tab: PhaseTab::default(),
            names: BTreeMap::new(),
        }
    }

    pub fn view<'a>(&'a self, doc: &'a Document, selected: usize) -> Element<'a, Message> {
        let contents = match self.page {
            Page::Phases => match self.tab {
                PhaseTab::Phases => self.phases(doc),
                PhaseTab::Filters => self.phase_filters(doc),
                PhaseTab::Graphics => self.status_looks(doc),
            },
            Page::Options => self.options(doc, selected),
        };
        let width = match (self.page, self.tab) {
            (Page::Phases, PhaseTab::Filters | PhaseTab::Graphics) => 900.0,
            _ => 720.0,
        };
        dialog::show(contents, width, 520.0)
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
            dialog::title("Phases", Some(Message::Close), Some(Message::Help)),
            self.tabs(),
            text("The stages of the work, from the earliest to the latest.").size(TEXT_SIZE),
            row![
                faint("PAST"),
                space().width(Fill),
                action("Add before all", Some(Message::AddPhase(None))),
            ]
            .align_y(Center),
            scrollable(column(rows).spacing(6)).height(Fill),
            faint("FUTURE"),
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(10)
        .into()
    }

    fn tabs<'a>(&self) -> Element<'a, Message> {
        let tab = |tab: PhaseTab| {
            button(text(tab.name()).size(13))
                .padding([4, 12])
                .style(if tab == self.tab {
                    button::primary
                } else {
                    button::text
                })
                .on_press(Message::Tab(tab))
                .into()
        };
        row(PhaseTab::ALL.map(tab)).spacing(4).into()
    }

    fn phase_filters<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let heading = |label: &'static str, width: f32| {
            text(label)
                .size(TEXT_SIZE)
                .width(width)
                .style(text::primary)
        };
        let mut rows = column![
            row![
                text("Filter name")
                    .size(TEXT_SIZE)
                    .width(Fill)
                    .style(text::primary),
                heading("New", 120.0),
                heading("Existing", 120.0),
                heading("Demolished", 120.0),
                heading("Temporary", 120.0),
                space().width(60),
            ]
            .spacing(6)
        ]
        .spacing(6);
        for (filter, name) in doc.phase_filters() {
            let shows = doc.phase_shows(filter);
            let own = match filter {
                PhaseFilter::Own(id) => Some(id),
                _ => None,
            };
            let named: Element<'_, _> = match own {
                Some(id) => self.name(doc, id),
                None => text(name).size(TEXT_SIZE).into(),
            };
            let cells = PhaseStatus::ALL.map(|status| -> Element<'_, Message> {
                let now = shows[PhaseStatus::ALL
                    .iter()
                    .position(|s| *s == status)
                    .unwrap_or(0)];
                match own {
                    Some(id) => pick_list(
                        Shown::ALL.map(ShownChoice),
                        Some(ShownChoice(now)),
                        move |c| Message::FilterShows(id, status, c.0),
                    )
                    .text_size(TEXT_SIZE)
                    .padding([1, 6])
                    .width(120)
                    .into(),
                    None => text(now.name())
                        .size(TEXT_SIZE)
                        .width(120)
                        .style(text::secondary)
                        .into(),
                }
            });
            let mut line = row![iced::widget::container(named).width(Fill)].spacing(6);
            for cell in cells {
                line = line.push(cell);
            }
            line = line.push(match own {
                Some(id) => action("Delete", Some(Message::Delete(id))),
                None => space().width(60).into(),
            });
            rows = rows.push(line.align_y(Center));
        }
        column![
            dialog::title("Phases", Some(Message::Close), Some(Message::Help)),
            self.tabs(),
            text(
                "What each filter shows of new, existing, demolished and temporary things. \
                  Those that come with every project cannot be changed."
            )
            .size(TEXT_SIZE),
            scrollable(rows).height(Fill),
            row![
                action("New filter", Some(Message::NewFilter)),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(10)
        .into()
    }

    fn status_looks<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        use crate::visibility::{colors, line_patterns, pens};
        let rows = PhaseStatus::ALL.map(|status| -> Element<'_, Message> {
            let now = doc.status_graphics(status);
            let set = move |graphics| Message::StatusLooks(status, Some(graphics));
            row![
                text(status.name()).size(TEXT_SIZE).width(Fill),
                colors(now.color, move |color| set(Graphics { color, ..now })),
                pens(doc, CategoryKind::Model, now.weight, move |weight| set(
                    Graphics { weight, ..now }
                )),
                line_patterns(doc, now.pattern, move |pattern| set(Graphics {
                    pattern,
                    ..now
                })),
                checkbox(now.halftone)
                    .label("Halftone")
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle(move |halftone| set(Graphics { halftone, ..now })),
                action("As usual", Some(Message::StatusLooks(status, None))),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        column![
            dialog::title("Phases", Some(Message::Close), Some(Message::Help)),
            self.tabs(),
            text("How filters draw what they say is overridden.").size(TEXT_SIZE),
            column(rows).spacing(8),
            space().height(Fill),
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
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
            dialog::title("Design Options", Some(Message::Close), Some(Message::Help)),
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
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(10)
        .into()
    }
}
