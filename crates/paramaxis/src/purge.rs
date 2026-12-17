//! Purge unused: what nothing in the project uses, chosen to take out.

use std::collections::BTreeSet;

use iced::widget::{checkbox, column, row, scrollable, space, text};
use iced::{Element, Fill};
use paramaxis_core::{Document, ElementId};

use crate::app::App;
use crate::dialog::{self, action};

const TEXT_SIZE: f32 = 12.0;

/// What was found unused, and which of it is to go.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub found: Vec<(ElementId, &'static str)>,
    pub checked: BTreeSet<ElementId>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Check(ElementId, bool),
    All(bool),
    Cancel,
    Purge,
}

pub fn view<'a>(draft: &'a Draft, doc: &'a Document) -> Element<'a, Message> {
    let mut list = column![].spacing(3);
    let mut kind = "";
    for (id, of) in &draft.found {
        if *of != kind {
            kind = of;
            list = list.push(text(*of).size(TEXT_SIZE).style(text::primary));
        }
        let name = doc.name(*id).unwrap_or_default();
        let label = match doc.family_of(*id).ok().filter(|_| *of == "Types") {
            Some(family) => format!("{}: {name}", doc.name(family).unwrap_or_default()),
            None => name.to_string(),
        };
        let id = *id;
        list = list.push(row![
            space().width(12),
            checkbox(draft.checked.contains(&id))
                .label(label)
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| Message::Check(id, on))
        ]);
    }
    let body: Element<'a, Message> = match draft.found.is_empty() {
        true => text("Everything in the project is in use.")
            .size(TEXT_SIZE)
            .into(),
        false => scrollable(list).height(Fill).width(Fill).into(),
    };
    let checked = draft.checked.len();
    column![
        text(
            "Only what nothing uses, and whose going changes nothing else, is listed. Taking \
             some out can leave more unused, so look again afterwards."
        )
        .size(TEXT_SIZE),
        body,
        row![
            action("Check all", Some(Message::All(true))),
            action("Check none", Some(Message::All(false))),
            space().width(Fill),
            text(format!("Number of items checked: {checked}")).size(TEXT_SIZE),
        ]
        .spacing(6)
        .align_y(iced::Center),
        row![
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("Purge", (checked > 0).then_some(Message::Purge)),
        ]
        .spacing(6),
    ]
    .spacing(10)
    .into()
}

impl App {
    pub fn open_purge(&mut self) {
        let found = self.doc.unused();
        let checked = found.iter().map(|(id, _)| *id).collect();
        self.review.purge = Draft { found, checked };
    }

    pub fn update_purge(&mut self, message: Message) {
        let draft = &mut self.review.purge;
        match message {
            Message::Check(id, true) => drop(draft.checked.insert(id)),
            Message::Check(id, false) => drop(draft.checked.remove(&id)),
            Message::All(true) => draft.checked = draft.found.iter().map(|(id, _)| *id).collect(),
            Message::All(false) => draft.checked.clear(),
            Message::Cancel => self.review.page = None,
            Message::Purge => {
                let chosen = draft.checked.clone();
                self.notice = None;
                let mut gone = 0;
                self.change("Purge Unused", |t| {
                    gone = t.purge(&chosen)?;
                    Ok(())
                });
                if self.notice.is_none() {
                    self.review.page = None;
                    let more = self.doc.unused().len();
                    self.notice = Some(match more {
                        0 => format!("Purged {gone}."),
                        n => format!(
                            "Purged {gone}. That leaves {n} more unused: purge again for those."
                        ),
                    });
                }
            }
        }
    }
}
