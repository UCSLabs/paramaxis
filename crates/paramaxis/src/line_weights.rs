//! The dialog for how thick each of the sixteen pens draws on paper.

use std::collections::BTreeMap;

use iced::widget::{button, column, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{DataType, LineWeights, Value};

use crate::app::App;
use crate::dialog::{self, action};
use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// What some thicknesses are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Column {
    Scale(u32),
    Perspective,
    Annotation,
}

/// Which thicknesses the dialog shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Model,
    Perspective,
    Annotation,
}

/// Where a thickness is: what it is for, and the pen.
type Place = (Column, usize);

/// What has been changed, but not yet kept.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    weights: LineWeights,
    tab: Tab,
    typed: BTreeMap<Place, String>,
    scale: String,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Show(Tab),
    Typed(Place, String),
    Scale(String),
    AddScale,
    RemoveScale(u32),
    Default,
    Apply,
    Cancel,
}

impl Draft {
    pub fn new(weights: LineWeights) -> Self {
        Self {
            weights,
            ..Self::default()
        }
    }

    /// Takes in what has been typed. False if some of it is no thickness.
    fn read(&mut self) -> bool {
        for (&(column, pen), typed) in &self.typed {
            let Some(Value::Length(width)) = properties::parse(DataType::Length, typed.trim())
            else {
                self.problem = Some(format!("{typed:?} is no thickness. Type one such as 0.35."));
                return false;
            };
            let pens = match column {
                Column::Annotation => Some(&mut self.weights.annotation),
                Column::Perspective => Some(&mut self.weights.perspective),
                Column::Scale(scale) => self.weights.model.get_mut(&scale),
            };
            if let Some(width_of) = pens.and_then(|p| p.get_mut(pen)) {
                *width_of = width;
            }
        }
        self.typed.clear();
        self.problem = None;
        true
    }

    /// Adds a column, which starts like the one that did for it until now.
    fn add_scale(&mut self) {
        let typed = self.scale.trim().trim_start_matches("1").trim_start();
        let typed = typed.strip_prefix(':').unwrap_or(self.scale.trim()).trim();
        match typed.parse::<u32>() {
            Ok(scale) if self.weights.model.contains_key(&scale) => {
                self.problem = Some(format!("1 : {scale} is there already."));
            }
            Ok(scale) if (1..=100_000).contains(&scale) && self.weights.model.len() < 20 => {
                let pens = *self.weights.at(scale);
                self.weights.model.insert(scale, pens);
                self.scale.clear();
            }
            Ok(_) if self.weights.model.len() >= 20 => {
                self.problem = Some("There can be no more than 20 scales.".into());
            }
            _ => self.problem = Some("Type a scale such as 50, for 1 : 50.".into()),
        }
    }

    #[cfg(test)]
    pub fn problem(&self) -> &str {
        self.problem.as_deref().unwrap_or_default()
    }
}

impl App {
    pub fn update_line_weights(&mut self, message: Message) {
        let draft = &mut self.review.line_weights;
        match message {
            Message::Help => {}
            Message::Typed(place, typed) => {
                draft.problem = None;
                draft.typed.insert(place, typed);
            }
            Message::Scale(typed) => (draft.scale, draft.problem) = (typed, None),
            Message::Default => *draft = Draft::default(),
            Message::Cancel => self.review.page = None,
            // Everything else needs what was typed to make sense.
            _ if !draft.read() => {}
            Message::Show(tab) => draft.tab = tab,
            Message::AddScale => draft.add_scale(),
            Message::RemoveScale(scale) => {
                if draft.weights.model.len() > 1 {
                    draft.weights.model.remove(&scale);
                }
            }
            Message::Apply => {
                let weights = draft.weights.clone();
                if weights != self.doc.line_weights() {
                    self.notice = None;
                    self.change("Line Weights", |t| t.set_line_weights(weights));
                    if let Some(problem) = self.notice.take() {
                        self.review.line_weights.problem = Some(problem);
                        return;
                    }
                }
                self.review.page = None;
            }
        }
    }
}

pub fn view<'a>(draft: &'a Draft) -> Element<'a, Message> {
    let tab = |label, tab| {
        button(text(label).size(13))
            .padding([4, 12])
            .style(if draft.tab == tab {
                button::primary
            } else {
                button::text
            })
            .on_press(Message::Show(tab))
    };
    let columns: Vec<_> = match draft.tab {
        Tab::Annotation => vec![(Column::Annotation, &draft.weights.annotation)],
        Tab::Perspective => vec![(Column::Perspective, &draft.weights.perspective)],
        Tab::Model => {
            let all = draft.weights.model.iter();
            all.map(|(s, pens)| (Column::Scale(*s), pens)).collect()
        }
    };
    let many = draft.weights.model.len() > 1;
    let mut heading = row![text("Pen").size(TEXT_SIZE).width(40)]
        .spacing(8)
        .align_y(Center);
    for (column, _) in &columns {
        let (label, remove) = match column {
            Column::Scale(scale) => (
                format!("1 : {scale}"),
                many.then(|| action("×", Some(Message::RemoveScale(*scale)))),
            ),
            Column::Annotation => ("Every scale".into(), None),
            Column::Perspective => ("3D views".into(), None),
        };
        let name = text(label).size(TEXT_SIZE).style(text::primary);
        let name = row![name, space().width(Fill), remove].align_y(Center);
        heading = heading.push(name.width(90));
    }
    let mut rows = column![heading].spacing(5).padding([0, 14]);
    for pen in 0..16 {
        let mut line = row![text(pen + 1).size(TEXT_SIZE).width(40)]
            .spacing(8)
            .align_y(Center);
        for (column, pens) in &columns {
            let place = (*column, pen);
            let shown = match draft.typed.get(&place) {
                Some(typed) => typed.clone(),
                None => format!("{} mm", pens[pen]),
            };
            let id = match column {
                Column::Scale(scale) => format!("Pen {} at {scale}", pen + 1),
                _ => format!("Pen {}", pen + 1),
            };
            let input = text_input("", &shown)
                .id(id)
                .size(TEXT_SIZE)
                .padding([2, 6])
                .width(90)
                .on_input(move |typed| Message::Typed(place, typed))
                .on_submit(Message::Show(draft.tab));
            line = line.push(input);
        }
        rows = rows.push(line);
    }
    let both = scrollable::Direction::Both {
        vertical: scrollable::Scrollbar::default(),
        horizontal: scrollable::Scrollbar::default(),
    };
    let says = match &draft.problem {
        Some(problem) => text(problem).style(text::danger),
        None if draft.tab == Tab::Perspective => {
            text("For 3D views on the screen, which have no scale.").style(text::secondary)
        }
        None if draft.tab == Tab::Annotation => {
            text("For dimensions, tags, notes, grids and other marks, at every scale.")
                .style(text::secondary)
        }
        None => text(
            "For the building. Each column is for its scale and larger ones, as far as the \
             next. The last is for the rest as well.",
        )
        .style(text::secondary),
    };
    let scales = (draft.tab == Tab::Model).then(|| {
        row![
            text_input("Scale, such as 50", &draft.scale)
                .id("New Scale")
                .size(TEXT_SIZE)
                .padding([4, 8])
                .width(150)
                .on_input(Message::Scale)
                .on_submit(Message::AddScale),
            action("Add a scale", Some(Message::AddScale)),
        ]
        .spacing(8)
        .align_y(Center)
    });
    column![
        dialog::title("Line Weights", Some(Message::Cancel), Some(Message::Help)),
        row![
            tab("Model", Tab::Model),
            tab("Perspective", Tab::Perspective),
            tab("Annotation", Tab::Annotation),
        ]
        .spacing(4),
        says.size(TEXT_SIZE),
        scrollable(rows).direction(both).height(Fill).width(Fill),
        scales,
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
