//! The dialog for where the project is in the world: what a survey has for one
//! place in it, and which way true north is.

use iced::widget::{column, row, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{DataType, Document, Draft as Drawn, Point2, Survey, SurveyPoint, Value};

use crate::app::App;
use crate::dialog::{action, cancel, main, title};
use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// What is typed, in the order of the boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    X,
    Y,
    East,
    North,
    Height,
    Turn,
    Grid,
}

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    from: Survey,
    /// Whether there is a survey point to forget.
    known: bool,
    /// Whether the place is that of a spot which is selected.
    picked: bool,
    typed: [String; 7],
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Typed(Field, String),
    Forget,
    Apply,
    Ok,
    Cancel,
}

/// In metres, as surveys have them.
fn metres(v: f64) -> String {
    format!("{:.3}", if v.abs() < 0.5 { 0.0 } else { v / 1000.0 })
}

fn typed(of: &Survey) -> [String; 7] {
    let point = &of.point;
    let length = |v| properties::number(v, " mm");
    [
        length(point.at.x),
        length(point.at.y),
        metres(point.east),
        metres(point.north),
        metres(point.height),
        properties::number(of.turn, "°"),
        point.grid.clone(),
    ]
}

impl Draft {
    /// About a place if one is selected, and otherwise the one it had last.
    pub fn new(doc: &Document, picked: Option<Point2>) -> Self {
        let mut from = doc.survey();
        if let Some(at) = picked {
            let there = from.of(at);
            from.point = SurveyPoint {
                at,
                east: there.x,
                north: there.y,
                ..from.point
            };
        }
        Self {
            typed: typed(&from),
            from,
            known: doc.survey_point().is_some(),
            picked: picked.is_some(),
            problem: None,
        }
    }

    #[cfg(test)]
    pub fn problem(&self) -> &str {
        self.problem.as_deref().unwrap_or_default()
    }

    fn read(&self) -> Result<Survey, String> {
        // As exact as they were, where nothing has been typed.
        let was = typed(&self.from);
        let read = |field: Field, kind: DataType, now: f64, wants: &str| {
            let shown = self.typed[field as usize].trim();
            if shown == was[field as usize] {
                return Ok(now);
            }
            let value = match properties::parse(kind, shown) {
                Some(Value::Length(v) | Value::Number(v)) => Some(v),
                // To radians and back leaves dust.
                Some(Value::Angle(v)) => Some((v.to_degrees() * 1e9).round() / 1e9),
                _ => None,
            };
            let value = value.filter(|v| v.is_finite());
            value.ok_or_else(|| format!("{wants}."))
        };
        let place = |field, now| {
            let wants = format!("{field:?} needs a length, such as 4500 mm");
            read(field, DataType::Length, now, &wants)
        };
        let metres = |field, now: f64| {
            let wants = format!("{field:?} needs a number of metres, such as 531234.567");
            let typed = read(field, DataType::Number, now / 1000.0, &wants)?;
            Ok::<_, String>(typed * 1000.0)
        };
        let from = &self.from.point;
        let wants = "True north needs an angle, such as 12.5°";
        Ok(Survey {
            point: SurveyPoint {
                at: Point2::new(place(Field::X, from.at.x)?, place(Field::Y, from.at.y)?),
                east: metres(Field::East, from.east)?,
                north: metres(Field::North, from.north)?,
                height: metres(Field::Height, from.height)?,
                grid: self.typed[Field::Grid as usize].trim().into(),
            },
            turn: read(Field::Turn, DataType::Angle, self.from.turn, wants)?,
        })
    }
}

impl App {
    /// Where a spot on a plan is, if that is all that is selected.
    fn selected_spot(&self) -> Option<Point2> {
        let mut selected = self.view.selected.iter();
        let id = selected.next().filter(|_| selected.next().is_none())?;
        match self.doc.draft(*id)? {
            Drawn::Spot { at, .. } => Some(*at),
            _ => None,
        }
    }

    pub fn open_coordinates(&mut self) {
        self.review.coordinates = Draft::new(&self.doc, self.selected_spot());
    }

    pub fn update_coordinates(&mut self, message: Message) {
        let draft = &mut self.review.coordinates;
        draft.problem = None;
        match message {
            Message::Help => {}
            Message::Typed(field, value) => draft.typed[field as usize] = value,
            Message::Cancel => self.review.page = None,
            Message::Forget => {
                self.change("Forget Survey Point", |t| t.set_survey_point(None));
                self.open_coordinates();
            }
            Message::Apply | Message::Ok => match draft.read() {
                Err(problem) => draft.problem = Some(problem),
                Ok(to) => {
                    self.notice = None;
                    // True north alone says nothing of where it is.
                    let blank = !self.review.coordinates.known
                        && SurveyPoint {
                            at: Point2::default(),
                            ..to.point.clone()
                        } == SurveyPoint::default();
                    self.change("Coordinates", |t| {
                        t.set_true_north(to.turn)?;
                        t.set_survey_point((!blank).then_some(to.point))
                    });
                    if let Some(problem) = self.notice.take() {
                        self.review.coordinates.problem = Some(problem);
                    } else if matches!(message, Message::Ok) {
                        self.review.page = None;
                    } else {
                        self.open_coordinates();
                    }
                }
            },
        }
    }
}

pub fn view<'a>(doc: &Document, draft: &'a Draft) -> Element<'a, Message> {
    let field = |label: &'static str, id: &'static str, field: Field, width: f32| {
        let value = &draft.typed[field as usize];
        row![
            text(label).size(TEXT_SIZE).style(text::secondary).width(72),
            text_input("", value)
                .id(id)
                .size(TEXT_SIZE)
                .padding([4, 8])
                .width(width)
                .on_input(move |v| Message::Typed(field, v))
                .on_submit(Message::Ok),
        ]
        .spacing(8)
        .align_y(Center)
    };
    let note = |words: String| text(words).size(TEXT_SIZE).style(text::secondary);
    let survey = doc.survey();
    let origin = survey.of(Point2::default());
    let now = match draft.known {
        true => format!(
            "The project's origin is at E {}  N {}, and its height of 0 is at {} m.",
            metres(origin.x),
            metres(origin.y),
            metres(survey.height(0.0)),
        ),
        false => "Nothing has been said yet, so coordinates are from the project's origin.".into(),
    };
    let place = match draft.picked {
        true => "The place in the plan is that of the spot you selected.",
        false => {
            "For a place on a plan, put Spot coordinates on it, leave them selected and open this."
        }
    };
    column![
        title("Coordinates", Some(Message::Cancel), Some(Message::Help)),
        note(place.into()),
        row![
            field("Across", "Survey X", Field::X, 130.0),
            field("Up", "Survey Y", Field::Y, 130.0),
        ]
        .spacing(24),
        text("What the survey has for it, in metres")
            .size(13)
            .style(text::primary),
        row![
            field("East", "Survey East", Field::East, 130.0),
            field("North", "Survey North", Field::North, 130.0),
        ]
        .spacing(24),
        row![
            field("Height of 0", "Survey Height", Field::Height, 130.0),
            field("Grid", "Survey Grid", Field::Grid, 130.0),
        ]
        .spacing(24),
        row![
            field("True north", "Survey Turn", Field::Turn, 130.0),
            note("clockwise from up the plan. The sun goes by it too.".into()),
        ]
        .spacing(12)
        .align_y(Center),
        note(now),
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
            action("Forget it", draft.known.then_some(Message::Forget)),
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            cancel("Apply", Message::Apply),
            main("OK", Some(Message::Ok)),
        ]
        .spacing(8),
    )
    .spacing(12)
    .into()
}
