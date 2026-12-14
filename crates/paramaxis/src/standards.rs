//! Copying types, styles and settings in from another project.

use std::collections::BTreeSet;
use std::sync::Arc;

use iced::widget::{checkbox, column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill, Task};
use paramaxis_core::{Copied, Standard};

use crate::app::{App, Message as AppMessage};
use crate::bring::{Other, pick_project};
use crate::dialog::{self, action};
use crate::review::{self, Page};

const TEXT_SIZE: f32 = 12.0;

/// How many names are said before only counting the rest.
const NAMED: usize = 4;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    from: Option<Arc<Other>>,
    /// What there is to copy.
    found: Vec<(Standard, Copied)>,
    chosen: BTreeSet<Standard>,
    /// Whether it waits to hear what to do with those that are here already.
    asking: bool,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    /// Asks which file, and reads it.
    File,
    Read(Result<Option<Arc<Other>>, String>),
    Choose(Standard, bool),
    All(bool),
    Copy,
    /// Whether those that are here already are made the same.
    Go(bool),
    Back,
    Cancel,
}

impl Draft {
    /// How many of those chosen are here already, but different.
    fn different(&self) -> usize {
        let chosen = self.found.iter().filter(|(k, _)| self.chosen.contains(k));
        chosen.map(|(_, c)| c.different.len()).sum()
    }
}

impl App {
    pub fn update_standards(&mut self, message: Message) -> Task<AppMessage> {
        let draft = &mut self.review.standards;
        match message {
            Message::Help | Message::Read(Ok(None)) => {}
            Message::File => {
                return Task::perform(pick_project(), |read| {
                    AppMessage::Review(review::Message::Standards(Message::Read(read)))
                });
            }
            Message::Read(Ok(Some(other))) => {
                *draft = Draft {
                    found: self.doc.compare_standards(&other.doc),
                    from: Some(other),
                    ..Default::default()
                };
                self.review.page = Some(Page::Standards);
            }
            Message::Read(Err(problem)) => self.notice = Some(format!("Not opened: {problem}")),
            Message::Choose(kind, on) => {
                match on {
                    true => draft.chosen.insert(kind),
                    false => draft.chosen.remove(&kind),
                };
            }
            Message::All(on) => {
                let all = draft.found.iter().filter(|(_, c)| can_copy(c));
                draft.chosen = all.filter(|_| on).map(|(k, _)| *k).collect();
            }
            Message::Copy if draft.different() > 0 => draft.asking = true,
            Message::Copy => self.copy_standards(false),
            Message::Go(overwrite) => self.copy_standards(overwrite),
            Message::Back => draft.asking = false,
            Message::Cancel => {
                // The other project need not be kept in memory.
                *draft = Draft::default();
                self.review.page = None;
            }
        }
        Task::none()
    }

    fn copy_standards(&mut self, overwrite: bool) {
        let draft = &mut self.review.standards;
        draft.asking = false;
        let Some(other) = draft.from.clone() else {
            return;
        };
        let kinds = draft.chosen.clone();
        let mut copied = None;
        self.notice = None;
        self.change("Project Standards", |t| {
            copied = Some(t.copy_standards(&other.doc, &kinds, overwrite)?);
            Ok(())
        });
        // It is only said once the whole change has gone through.
        let problem = self.notice.take();
        let (Some(copied), None) = (copied, &problem) else {
            self.review.standards.problem = problem;
            return;
        };
        self.review.standards = Draft::default();
        self.review.page = None;
        let changed = match overwrite {
            true => format!(" and changed {}", copied.different.len()),
            false => String::new(),
        };
        self.notice = Some(format!(
            "Added {}{changed} from {}.",
            copied.new.len(),
            other.name
        ));
    }
}

fn can_copy(copied: &Copied) -> bool {
    !copied.new.is_empty() || !copied.different.is_empty()
}

/// Some names, and how many more there are.
fn names(heading: &str, names: &[String]) -> Option<String> {
    let said = names.iter().take(NAMED).cloned().collect::<Vec<_>>();
    let more = match names.len() - said.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    (!said.is_empty()).then(|| format!("{heading}: {}{more}", said.join(", ")))
}

pub fn view(draft: &Draft) -> Element<'_, Message> {
    let mut list = column![].spacing(10).width(Fill);
    for (kind, copied) in &draft.found {
        let choose = can_copy(copied) && !draft.asking;
        let lines = [
            names("New", &copied.new),
            names("Different here", &copied.different),
            names("Cannot be copied", &copied.left),
        ];
        let lines = lines.into_iter().flatten().map(|line| {
            let line = text(line).size(TEXT_SIZE).style(text::secondary);
            container(line).padding([0, 22]).into()
        });
        let kind = *kind;
        list = list.push(
            column![
                checkbox(draft.chosen.contains(&kind))
                    .label(kind.name())
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle_maybe(choose.then_some(move |on| Message::Choose(kind, on)))
            ]
            .extend(lines)
            .spacing(2),
        );
    }
    if draft.found.is_empty() {
        let none = "This project has all of its types, styles and settings already.";
        list = list.push(text(none).size(TEXT_SIZE));
    }
    let from = draft.from.as_ref().map_or("", |o| &o.name);
    let about = format!("Types, styles and settings to copy from {from}, with what they need.");
    let foot = match draft.asking {
        true => {
            let asks = match draft.different() {
                1 => "1 of these is here already, but different.".to_string(),
                n => format!("{n} of these are here already, but different."),
            };
            row![
                text(asks).size(TEXT_SIZE),
                space().width(Fill),
                dialog::cancel("Back", Message::Back),
                action("New only", Some(Message::Go(false))),
                dialog::main("Overwrite", Some(Message::Go(true))),
            ]
        }
        false => row![
            action("Choose all", Some(Message::All(true))),
            action("Choose none", Some(Message::All(false))),
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("Copy", (!draft.chosen.is_empty()).then_some(Message::Copy)),
        ],
    };
    column![
        dialog::title(
            "Project Standards",
            Some(Message::Cancel),
            Some(Message::Help)
        ),
        text(about).size(TEXT_SIZE).style(text::secondary),
        scrollable(list).height(Fill),
    ]
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(foot.spacing(8).align_y(Center))
    .spacing(10)
    .into()
}
