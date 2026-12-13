//! The dialog for how thick each of the sixteen pens draws on paper.

use std::collections::BTreeMap;

use iced::widget::{button, column, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{DataType, LineWeights, Value};

use crate::app::App;
use crate::dialog::{self, action};
use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// Where a thickness is: the scale it is for, or none for writing, and the pen.
type Place = (Option<u32>, usize);

/// What has been changed, but not yet kept.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    weights: LineWeights,
    /// Whether the widths are of writing, rather than of the model.
    annotation: bool,
    typed: BTreeMap<Place, String>,
    scale: String,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Annotation(bool),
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
        for (&(scale, pen), typed) in &self.typed {
            let Some(Value::Length(width)) = properties::parse(DataType::Length, typed.trim())
            else {
                self.problem = Some(format!("{typed:?} is no thickness. Type one such as 0.35."));
                return false;
            };
            let pens = match scale {
                None => Some(&mut self.weights.annotation),
                Some(scale) => self.weights.model.get_mut(&scale),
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
            Message::Annotation(on) => draft.annotation = on,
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
    let tab = |label, on: bool, annotation| {
        button(text(label).size(13))
            .padding([4, 12])
            .style(if on { button::primary } else { button::text })
            .on_press(Message::Annotation(annotation))
    };
    let columns: Vec<_> = match draft.annotation {
        true => vec![(None, &draft.weights.annotation)],
        false => {
            let all = draft.weights.model.iter();
            all.map(|(s, pens)| (Some(*s), pens)).collect()
        }
    };
    let many = draft.weights.model.len() > 1;
    let mut heading = row![text("Pen").size(TEXT_SIZE).width(40)]
        .spacing(8)
        .align_y(Center);
    for (scale, _) in &columns {
        let label = match scale {
            Some(scale) => format!("1 : {scale}"),
            None => "Every scale".into(),
        };
        let remove = scale.filter(|_| many);
        let remove = remove.map(|s| action("×", Some(Message::RemoveScale(s))));
        let name = text(label).size(TEXT_SIZE).style(text::primary);
        let name = row![name, space().width(Fill), remove].align_y(Center);
        heading = heading.push(name.width(90));
    }
    let mut rows = column![heading].spacing(5).padding([0, 14]);
    for pen in 0..16 {
        let mut line = row![text(pen + 1).size(TEXT_SIZE).width(40)]
            .spacing(8)
            .align_y(Center);
        for (scale, pens) in &columns {
            let place = (*scale, pen);
            let shown = match draft.typed.get(&place) {
                Some(typed) => typed.clone(),
                None => format!("{} mm", pens[pen]),
            };
            let id = match scale {
                Some(scale) => format!("Pen {} at {scale}", pen + 1),
                None => format!("Pen {}", pen + 1),
            };
            let input = text_input("", &shown)
                .id(id)
                .size(TEXT_SIZE)
                .padding([2, 6])
                .width(90)
                .on_input(move |typed| Message::Typed(place, typed))
                .on_submit(Message::Annotation(draft.annotation));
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
        None if draft.annotation => {
            text("For dimensions, tags, notes, grids and other marks, at every scale.")
                .style(text::secondary)
        }
        None => text(
            "For the building. Each column is for its scale and larger ones, as far as the \
             next. The last is for the rest as well.",
        )
        .style(text::secondary),
    };
    let scales = (!draft.annotation).then(|| {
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
            tab("Model", !draft.annotation, false),
            tab("Annotation", draft.annotation, true),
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
