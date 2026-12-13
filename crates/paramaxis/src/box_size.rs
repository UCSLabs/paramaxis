//! The dialog for how large a section box is, and which way round.

use iced::widget::{column, row, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{DataType, SectionBox, Value};

use crate::app::App;
use crate::dialog::{cancel, main, title};
use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// What is typed, in the order of the boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Width,
    Depth,
    Height,
    Bottom,
    Turn,
}

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// The box as it was. `None` if there is nothing to put one round.
    from: Option<SectionBox>,
    typed: [String; 5],
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Typed(Field, String),
    Apply,
    Ok,
    Cancel,
}

fn typed(of: &SectionBox) -> [String; 5] {
    let [width, depth, height] = of.size();
    let length = |v| properties::number(v, " mm");
    [
        length(width),
        length(depth),
        length(height),
        length(of.low[2]),
        properties::number(of.turn.to_degrees(), "°"),
    ]
}

impl Draft {
    pub fn new(from: Option<SectionBox>) -> Self {
        Self {
            typed: from.as_ref().map(typed).unwrap_or_default(),
            from,
            problem: None,
        }
    }

    #[cfg(test)]
    pub fn problem(&self) -> &str {
        self.problem.as_deref().unwrap_or_default()
    }

    fn read(&self) -> Result<SectionBox, String> {
        let from = self.from.ok_or("There is nothing in 3D to cut.")?;
        // As exact as it was, where nothing has been typed.
        if self.typed == typed(&from) {
            return Ok(SectionBox { off: false, ..from });
        }
        let length =
            |field: Field| match properties::parse(DataType::Length, &self.typed[field as usize]) {
                Some(Value::Length(v)) if v.is_finite() => Ok(v),
                _ => Err(format!("{field:?} needs a length, such as 4500 mm.")),
            };
        let size = |field| {
            length(field).and_then(|v| match v >= SectionBox::LEAST {
                true => Ok(v),
                false => Err(format!("{field:?} has to be 100 mm or more.")),
            })
        };
        let size = [
            size(Field::Width)?,
            size(Field::Depth)?,
            size(Field::Height)?,
        ];
        let turn = &self.typed[Field::Turn as usize];
        let turn = match properties::parse(DataType::Angle, turn) {
            Some(Value::Angle(v)) if v.is_finite() => v,
            _ => return Err("Turned needs an angle, such as 30°.".into()),
        };
        Ok(from.resized(size, length(Field::Bottom)?, turn))
    }
}

impl App {
    pub fn update_box_size(&mut self, message: Message) {
        let draft = &mut self.review.box_size;
        draft.problem = None;
        match message {
            Message::Help => {}
            Message::Typed(field, value) => draft.typed[field as usize] = value,
            Message::Cancel => self.review.page = None,
            Message::Apply | Message::Ok => match draft.read() {
                Err(problem) => draft.problem = Some(problem),
                Ok(to) => {
                    self.notice = None;
                    let mut upright = self.doc.upright(self.shown_3d());
                    if upright.section_box != Some(to) {
                        upright.section_box = Some(to);
                        self.change("Section Box", |t| t.set_upright(upright));
                    }
                    if let Some(problem) = self.notice.take() {
                        self.review.box_size.problem = Some(problem);
                    } else if matches!(message, Message::Ok) {
                        self.review.page = None;
                    } else {
                        self.review.box_size = Draft::new(Some(to));
                    }
                }
            },
        }
    }
}

pub fn view(draft: &Draft) -> Element<'_, Message> {
    let field = |label: &'static str, id: &'static str, field: Field| {
        let value = &draft.typed[field as usize];
        row![
            text(label).size(TEXT_SIZE).style(text::secondary).width(64),
            text_input("", value)
                .id(id)
                .size(TEXT_SIZE)
                .padding([4, 8])
                .width(110)
                .on_input(move |v| Message::Typed(field, v))
                .on_submit(Message::Ok),
        ]
        .spacing(8)
        .align_y(Center)
    };
    let note = |words: &'static str| text(words).size(TEXT_SIZE).style(text::secondary);
    column![
        title("Section Box", Some(Message::Cancel), Some(Message::Help)),
        row![
            field("Width", "Box Width", Field::Width),
            field("Depth", "Box Depth", Field::Depth),
        ]
        .spacing(24),
        row![
            field("Height", "Box Height", Field::Height),
            field("Bottom", "Box Bottom", Field::Bottom),
        ]
        .spacing(24),
        field("Turned", "Box Turn", Field::Turn),
        note(
            "Its middle stays where it is on plan. It turns anticlockwise from along the plan, \
             and its height is measured up from the bottom."
        ),
    ]
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(space().height(Fill))
    .push(
        row![
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            cancel("Apply", Message::Apply),
            main("OK", draft.from.map(|_| Message::Ok)),
        ]
        .spacing(8),
    )
    .spacing(12)
    .into()
}
