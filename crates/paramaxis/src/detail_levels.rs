//! The dialog for which level of detail suits each scale.

use iced::widget::{column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill};
use paramaxis_core::{DetailLevel, DetailScales, Document};

use crate::app::App;
use crate::dialog::{self, action};
use crate::properties::SCALES;

const TEXT_SIZE: f32 = 12.0;

/// The scales as they have been moved about, but not yet kept.
#[derive(Debug, Clone, Copy, Default)]
pub struct Draft(DetailScales);

#[derive(Debug, Clone, Copy)]
pub enum Message {
    Help,
    /// Moves the scale nearest the next list over to it, towards fine.
    Finer(DetailLevel),
    /// The same towards coarse.
    Coarser(DetailLevel),
    Default,
    Apply,
    Cancel,
}

/// The scales that a level suits, the smallest drawings first.
fn scales(all: DetailScales, level: DetailLevel) -> impl DoubleEndedIterator<Item = u32> {
    let suits = move |scale: &u32| all.at(*scale) == level;
    SCALES.into_iter().rev().filter(suits)
}

/// What one level gives up, and which limit that moves.
fn moved(all: DetailScales, message: Message) -> Option<DetailScales> {
    // Just below a scale in the list, which is then coarser than the limit.
    let below = |scale: u32| {
        let finer = SCALES.into_iter().filter(|s| *s < scale);
        finer.max().unwrap_or(0)
    };
    match message {
        Message::Finer(DetailLevel::Coarse) => {
            let medium = scales(all, DetailLevel::Coarse).next_back()?;
            Some(DetailScales { medium, ..all })
        }
        Message::Finer(DetailLevel::Medium) => {
            let fine = scales(all, DetailLevel::Medium).next_back()?;
            Some(DetailScales { fine, ..all })
        }
        Message::Coarser(DetailLevel::Medium) => {
            let medium = below(scales(all, DetailLevel::Medium).next()?);
            Some(DetailScales { medium, ..all })
        }
        Message::Coarser(DetailLevel::Fine) => {
            let fine = below(scales(all, DetailLevel::Fine).next()?);
            Some(DetailScales { fine, ..all })
        }
        _ => None,
    }
}

impl Draft {
    pub fn new(doc: &Document) -> Self {
        Self(doc.detail_scales())
    }
}

impl App {
    pub fn update_detail_levels(&mut self, message: Message) {
        let scales = self.review.detail.0;
        match message {
            Message::Help => {}
            Message::Default => self.review.detail = Draft::default(),
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                if scales != self.doc.detail_scales() {
                    self.change("Detail Levels", |t| t.set_detail_scales(scales));
                }
                self.review.page = None;
            }
            message => {
                if let Some(scales) = moved(scales, message) {
                    self.review.detail = Draft(scales);
                }
            }
        }
    }
}

pub fn view<'a>(draft: &Draft) -> Element<'a, Message> {
    let all = draft.0;
    let list = |level: DetailLevel| {
        let scales = scales(all, level);
        let scales = scales.map(|s| text(format!("1 : {s}")).size(TEXT_SIZE).into());
        let scales = scrollable(column(scales).spacing(5).width(Fill));
        let scales = container(scales.height(Fill)).padding(8);
        column![
            text(level.name()).size(13),
            scales.style(container::bordered_box),
        ]
        .spacing(6)
        .width(Fill)
    };
    let between = |from: DetailLevel, to: DetailLevel| {
        let there = |message| moved(all, message).map(|_| message);
        let buttons = column![
            action(">>", there(Message::Finer(from))),
            action("<<", there(Message::Coarser(to))),
        ];
        container(buttons.spacing(8)).center_y(Fill)
    };
    use DetailLevel::{Coarse, Fine, Medium};
    column![
        dialog::title("Detail Levels", Some(Message::Cancel), Some(Message::Help)),
        text("How much new plans show at each scale. Views there already keep their level.")
            .size(TEXT_SIZE)
            .style(text::secondary),
        row![
            list(Coarse),
            between(Coarse, Medium),
            list(Medium),
            between(Medium, Fine),
            list(Fine),
        ]
        .spacing(10)
        .height(Fill),
        row![
            action("Default", Some(Message::Default)),
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("OK", Some(Message::Apply)),
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}
