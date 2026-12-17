//! The table of a property line's sides, by distances and bearings.

use std::f64::consts::TAU;

use iced::widget::{button, column, row, scrollable, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{Bend, Course, Document, ElementId, Point2, boundary_of};

use crate::dialog::action;

const TEXT_SIZE: f32 = 12.0;

/// One side as typed: metres, and a bearing as a quadrant and an angle.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub distance: String,
    pub north: bool,
    pub angle: String,
    pub east: bool,
    pub arc: bool,
    pub radius: String,
    pub left: bool,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            distance: String::new(),
            north: true,
            angle: String::new(),
            east: true,
            arc: false,
            radius: String::new(),
            left: false,
        }
    }
}

impl Row {
    /// The row that says a side.
    pub fn of(side: &Course) -> Self {
        let degrees = side.bearing.rem_euclid(TAU).to_degrees();
        let (north, east, angle) = match degrees {
            d if d <= 90.0 => (true, true, d),
            d if d <= 180.0 => (false, true, 180.0 - d),
            d if d <= 270.0 => (false, false, d - 180.0),
            d => (true, false, 360.0 - d),
        };
        Self {
            distance: metres(side.length),
            north,
            angle: dms(angle),
            east,
            arc: side.arc.is_some(),
            radius: side.arc.map(|b| metres(b.radius)).unwrap_or_default(),
            left: side.arc.is_some_and(|b| b.left),
        }
    }

    /// The side that it says, or what is wrong with it.
    fn read(&self) -> Result<Course, String> {
        let distance = number(&self.distance).filter(|d| *d > 0.0);
        let distance = distance.ok_or("type a distance in metres")?;
        let angle = read_angle(&self.angle).ok_or("type a bearing such as 45°30'15\"")?;
        let degrees = match (self.north, self.east) {
            (true, true) => angle,
            (false, true) => 180.0 - angle,
            (false, false) => 180.0 + angle,
            (true, false) => 360.0 - angle,
        };
        let arc = match self.arc {
            false => None,
            true => {
                let radius = number(&self.radius).filter(|r| *r > 0.0);
                let radius = radius.ok_or("type the radius of the arc in metres")?;
                if radius * 2.0 < distance - 1e-9 {
                    return Err("an arc's radius must be at least half its distance".into());
                }
                Some(Bend {
                    radius: radius * 1000.0,
                    left: self.left,
                })
            }
        };
        Ok(Course {
            length: distance * 1000.0,
            bearing: degrees.rem_euclid(360.0).to_radians(),
            arc,
        })
    }
}

fn number(typed: &str) -> Option<f64> {
    let typed = typed.trim().trim_end_matches('m').trim();
    typed.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn metres(mm: f64) -> String {
    let text = format!("{:.3}", mm / 1000.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// An angle as degrees, minutes and seconds.
pub fn dms(degrees: f64) -> String {
    let seconds = (degrees * 3600.0).round() as i64;
    format!(
        "{}°{:02}'{:02}\"",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// Degrees from up to three numbers, of degrees, minutes and seconds, from 0 to 90.
pub fn read_angle(typed: &str) -> Option<f64> {
    let parts: Vec<f64> = typed
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f64>().ok())
        .collect::<Option<_>>()?;
    let (d, m, s) = match parts[..] {
        [d] => (d, 0.0, 0.0),
        [d, m] => (d, m, 0.0),
        [d, m, s] => (d, m, s),
        _ => return None,
    };
    let sound = m < 60.0 && s < 60.0 && (parts.len() == 1 || d.fract() == 0.0);
    let angle = d + m / 60.0 + s / 3600.0;
    (sound && (0.0..=90.0).contains(&angle)).then_some(angle)
}

/// What is typed in the table, and which property line it is of, if any.
#[derive(Debug, Clone)]
pub struct Draft {
    pub rows: Vec<Row>,
    pub chosen: usize,
    pub editing: Option<ElementId>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            rows: vec![Row::default()],
            chosen: 0,
            editing: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Choose(usize),
    Distance(usize, String),
    Angle(usize, String),
    Radius(usize, String),
    North(usize, bool),
    East(usize, bool),
    Arc(usize, bool),
    Left(usize, bool),
    /// Adds the side that goes back to the start.
    Close,
    Insert,
    Delete,
    Up,
    Down,
}

impl Draft {
    /// For a new property line, or with the sides of one that there is.
    pub fn new(doc: &Document, editing: Option<ElementId>) -> Self {
        let sides = editing.and_then(|id| doc.property_sides(id).ok());
        match sides {
            Some(sides) if !sides.is_empty() => Self {
                rows: sides.iter().map(Row::of).collect(),
                chosen: 0,
                editing,
            },
            _ => Self::default(),
        }
    }

    /// The sides, or the first row that is wrong and why. Empty rows are left out.
    pub fn read(&self) -> Result<Vec<Course>, String> {
        let typed = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| **r != Row::default());
        let sides = typed.map(|(i, row)| row.read().map_err(|why| format!("row {}: {why}", i + 1)));
        let sides: Vec<_> = sides.collect::<Result<_, _>>()?;
        match sides.len() {
            0..=1 => Err("a property line needs at least two sides".into()),
            _ => Ok(sides),
        }
    }

    /// How far the last point is from the first.
    pub fn closure(&self) -> String {
        let sides = match self.read() {
            Ok(sides) => sides,
            Err(why) => return why,
        };
        let start = Point2::new(0.0, 0.0);
        match boundary_of(start, &sides) {
            Ok((_, gap)) if closes(&sides, gap) => "From last to first point: Closed".into(),
            Ok((_, gap)) => format!("From last to first point: {} m", metres(gap)),
            Err(why) => why.to_string(),
        }
    }

    pub fn update(&mut self, message: Message) {
        let last = self.rows.len().saturating_sub(1);
        match message {
            Message::Choose(i) => self.chosen = i.min(last),
            Message::Distance(i, typed) => self.edit(i, |r| r.distance = typed),
            Message::Angle(i, typed) => self.edit(i, |r| r.angle = typed),
            Message::Radius(i, typed) => self.edit(i, |r| r.radius = typed),
            Message::North(i, on) => self.edit(i, |r| r.north = on),
            Message::East(i, on) => self.edit(i, |r| r.east = on),
            Message::Arc(i, on) => self.edit(i, |r| r.arc = on),
            Message::Left(i, on) => self.edit(i, |r| r.left = on),
            Message::Close => self.close(),
            Message::Insert => {
                let at = (self.chosen + 1).min(self.rows.len());
                self.rows.insert(at, Row::default());
                self.chosen = at;
            }
            Message::Delete => {
                if self.rows.len() > 1 {
                    self.rows.remove(self.chosen);
                } else {
                    self.rows = vec![Row::default()];
                }
                self.chosen = self.chosen.min(self.rows.len() - 1);
            }
            Message::Up if self.chosen > 0 => {
                self.rows.swap(self.chosen, self.chosen - 1);
                self.chosen -= 1;
            }
            Message::Down if self.chosen < last => {
                self.rows.swap(self.chosen, self.chosen + 1);
                self.chosen += 1;
            }
            Message::Up | Message::Down => {}
        }
    }

    fn edit(&mut self, i: usize, change: impl FnOnce(&mut Row)) {
        if let Some(row) = self.rows.get_mut(i) {
            change(row);
            self.chosen = i;
        }
    }

    /// Adds a straight side from the end of the others back to the start.
    fn close(&mut self) {
        let typed = self.rows.iter().filter(|r| **r != Row::default());
        let Ok(sides) = typed.map(Row::read).collect::<Result<Vec<_>, _>>() else {
            return;
        };
        let start = Point2::new(0.0, 0.0);
        let Ok((outline, gap)) = boundary_of(start, &sides) else {
            return;
        };
        if closes(&sides, gap) {
            return;
        }
        let end = outline[outline.len() - 1];
        let bearing = (start.x - end.x).atan2(start.y - end.y);
        self.rows.retain(|r| *r != Row::default());
        self.rows.push(Row::of(&Course::line(gap, bearing)));
        self.chosen = self.rows.len() - 1;
    }
}

/// Whether sides end near enough their start to be taken as closed, as
/// measured sides rounded to the millimetre never quite meet.
fn closes(sides: &[Course], gap: f64) -> bool {
    let around: f64 = sides.iter().map(|s| s.length).sum();
    gap < (around / 1000.0).max(10.0)
}

fn toggle<'a>(label: &'a str, on: bool, message: Message) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE).width(Fill).align_x(Center))
        .padding([3, 0])
        .width(30)
        .style(if on {
            button::primary
        } else {
            button::secondary
        })
        .on_press(message)
        .into()
}

pub fn view(draft: &Draft) -> Element<'_, Message> {
    let heading = |label, width| {
        text(label)
            .size(TEXT_SIZE)
            .style(text::secondary)
            .width(width)
    };
    let head = row![
        heading("", 28.0),
        heading("Distance (m)", 96.0),
        heading("N/S", 64.0),
        heading("Bearing", 104.0),
        heading("E/W", 64.0),
        heading("Type", 74.0),
        heading("Radius (m)", 86.0),
        heading("L/R", 64.0),
    ]
    .spacing(6);
    let mut rows = column![].spacing(4);
    for (i, r) in draft.rows.iter().enumerate() {
        let input = |id: String, value: &str, width: f32, message: fn(usize, String) -> Message| {
            text_input("", value)
                .id(id)
                .size(TEXT_SIZE)
                .padding([2, 6])
                .width(width)
                .on_input(move |typed| message(i, typed))
        };
        let number = button(text(i + 1).size(TEXT_SIZE))
            .padding([3, 6])
            .width(28)
            .style(if i == draft.chosen {
                button::primary
            } else {
                button::text
            })
            .on_press(Message::Choose(i));
        let pair = |a, b, on, message: fn(usize, bool) -> Message| {
            row![
                toggle(a, on, message(i, true)),
                toggle(b, !on, message(i, false))
            ]
            .spacing(2)
            .width(64)
        };
        let kind = row![
            toggle("—", !r.arc, Message::Arc(i, false)),
            toggle("◠", r.arc, Message::Arc(i, true)),
        ]
        .spacing(2)
        .width(74);
        let radius: Element<'_, Message> = match r.arc {
            true => input(
                format!("radius {}", i + 1),
                &r.radius,
                86.0,
                Message::Radius,
            )
            .into(),
            false => text("").width(86).into(),
        };
        let turn: Element<'_, Message> = match r.arc {
            true => pair("L", "R", r.left, Message::Left).into(),
            false => text("").width(64).into(),
        };
        rows = rows.push(
            row![
                number,
                input(
                    format!("distance {}", i + 1),
                    &r.distance,
                    96.0,
                    Message::Distance
                ),
                pair("N", "S", r.north, Message::North),
                input(
                    format!("bearing {}", i + 1),
                    &r.angle,
                    104.0,
                    Message::Angle
                ),
                pair("E", "W", r.east, Message::East),
                kind,
                radius,
                turn,
            ]
            .spacing(6)
            .align_y(Center),
        );
    }
    let last = draft.rows.len() - 1;
    let buttons = row![
        action("Add line to close", Some(Message::Close)),
        action("Insert", Some(Message::Insert)),
        action("Delete", Some(Message::Delete)),
        action("Up", (draft.chosen > 0).then_some(Message::Up)),
        action("Down", (draft.chosen < last).then_some(Message::Down)),
    ]
    .spacing(6);
    column![
        head,
        scrollable(rows).height(Fill),
        buttons,
        text(draft.closure()).size(TEXT_SIZE),
    ]
    .spacing(8)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearings_are_quadrants_and_degrees_minutes_and_seconds() {
        assert_eq!(
            read_angle("45°30'15\""),
            Some(45.0 + 30.0 / 60.0 + 15.0 / 3600.0)
        );
        assert_eq!(read_angle("12.5"), Some(12.5));
        assert_eq!(read_angle("45 30"), Some(45.5));
        assert_eq!(read_angle("91"), None);
        assert_eq!(read_angle("45 61"), None);
        assert_eq!(read_angle("north"), None);
        assert_eq!(dms(45.504_166_666), "45°30'15\"");
        // South 30° west is 210° from north, and back again.
        let row = Row {
            distance: "12.5".into(),
            north: false,
            angle: "30".into(),
            east: false,
            ..Row::default()
        };
        let side = row.read().unwrap();
        assert!((side.bearing.to_degrees() - 210.0).abs() < 1e-9);
        assert!((side.length - 12_500.0).abs() < 1e-9);
        assert_eq!(
            Row::of(&side),
            Row {
                angle: "30°00'00\"".into(),
                ..row
            }
        );
    }

    #[test]
    fn the_table_closes_and_moves_its_rows() {
        let mut draft = Draft::default();
        let typed = |draft: &mut Draft, i, d: &str, north, a: &str, east| {
            if i == draft.rows.len() {
                draft.update(Message::Insert);
            }
            draft.update(Message::Distance(i, d.into()));
            draft.update(Message::North(i, north));
            draft.update(Message::Angle(i, a.into()));
            draft.update(Message::East(i, east));
        };
        typed(&mut draft, 0, "30", true, "90", true);
        assert!(draft.closure().contains("at least two"));
        typed(&mut draft, 1, "20", true, "0", true);
        typed(&mut draft, 2, "30", true, "90", false);
        assert_eq!(draft.closure(), "From last to first point: 20 m");
        draft.update(Message::Close);
        assert_eq!(draft.rows.len(), 4);
        assert!(!draft.rows[3].north);
        assert_eq!(draft.closure(), "From last to first point: Closed");
        // Closed already: nothing is added.
        draft.update(Message::Close);
        assert_eq!(draft.rows.len(), 4);
        draft.update(Message::Up);
        assert_eq!(draft.chosen, 2);
        assert_eq!(draft.rows[2].distance, "20");
        draft.update(Message::Delete);
        assert_eq!(draft.rows.len(), 3);
        draft.update(Message::Distance(1, "nothing".into()));
        assert!(draft.read().unwrap_err().starts_with("row 2"));
    }
}
