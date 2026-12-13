//! Writing on views: how it is laid out on paper, the options for placing it
//! and the dialog that changes it.

use std::fmt;

use iced::widget::{column, pick_list, row, space, text, text_editor, text_input};
use iced::{Center, Element, Fill, Length};
use paramaxis_core::{
    Category, Document, ElementId, Line2, Note, NoteShape, Point2, TextAlign, Value,
};
use paramaxis_tools::NoteTool;

use crate::app::App;
use crate::dialog::{cancel, main, title};
use crate::drawing::{Align, p, width_of};
use crate::properties;

const TEXT_SIZE: f32 = 12.0;
/// From one line to the next, for each millimetre that capitals are tall.
const PITCH: f64 = 1.65;
/// Between a leader and what is written, likewise.
const GAP: f64 = 0.5;

/// A leader, and the head of its arrow.
pub struct Leader {
    pub points: Vec<Point2>,
    pub head: [Point2; 3],
}

/// The lines of a note, carried on to others where they are too wide.
pub fn lines(shape: &NoteShape) -> Vec<String> {
    let mut lines = vec![];
    for typed in shape.note.text.split('\n') {
        let Some(most) = shape.note.width else {
            lines.push(typed.to_string());
            continue;
        };
        let mut line = String::new();
        for word in typed.split(' ') {
            let longer = match line.is_empty() {
                true => word.to_string(),
                false => format!("{line} {word}"),
            };
            if !line.is_empty() && width_of(&longer, shape.height) > most {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
    }
    lines
}

pub fn align(align: TextAlign) -> Align {
    match align {
        TextAlign::Left => Align::Left,
        TextAlign::Center => Align::Centre,
        TextAlign::Right => Align::Right,
    }
}

/// How far down each line is from the first, with what it says. `paper` is how
/// many millimetres each one on paper stands for.
pub fn placed(shape: &NoteShape, paper: f64) -> Vec<(Point2, String)> {
    let at = shape.note.at;
    let pitch = shape.height * PITCH * paper;
    let lines = lines(shape).into_iter().enumerate();
    lines
        .map(|(i, line)| (p(at.x, at.y - pitch * i as f64), line))
        .collect()
}

/// The bottom left and top right of what is written.
pub fn extent(shape: &NoteShape, paper: f64) -> [Point2; 2] {
    let (at, lines) = (shape.note.at, lines(shape));
    let widths = lines.iter().map(|l| width_of(l, shape.height));
    let wide = widths.fold(0.0, f64::max) * paper;
    let left = match shape.note.align {
        TextAlign::Left => at.x,
        TextAlign::Center => at.x - wide / 2.0,
        TextAlign::Right => at.x - wide,
    };
    let half = shape.height * paper / 2.0;
    let down = shape.height * PITCH * paper * (lines.len() - 1) as f64;
    [p(left, at.y - down - half), p(left + wide, at.y + half)]
}

/// From what a note points to, to the nearer side of its first line.
pub fn leader(shape: &NoteShape, paper: f64) -> Option<Leader> {
    let note = &shape.note;
    let (tip, from) = (*note.leader.first()?, *note.leader.last()?);
    let [low, high] = extent(shape, paper);
    let gap = shape.height * GAP * paper;
    let end = match from.x <= (low.x + high.x) / 2.0 {
        true => p(low.x - gap, note.at.y),
        false => p(high.x + gap, note.at.y),
    };
    let mut points = note.leader.clone();
    points.push(end);
    let first = Line2::new(tip, points[1]);
    let (x, y) = match first.length() > 1e-6 {
        true => first.direction_at(0.0),
        false => (1.0, 0.0),
    };
    let (long, half) = (2.5 * paper, 0.45 * paper);
    let corner = |side: f64| {
        p(
            tip.x + x * long - y * half * side,
            tip.y + y * long + x * half * side,
        )
    };
    Some(Leader {
        points,
        head: [tip, corner(1.0), corner(-1.0)],
    })
}

/// Whether a place is on the writing or its leader.
pub fn is_at(shape: &NoteShape, paper: f64, at: Point2, reach: f64) -> bool {
    let [low, high] = extent(shape, paper);
    let on = at.x >= low.x - reach
        && at.x <= high.x + reach
        && at.y >= low.y - reach
        && at.y <= high.y + reach;
    let near = |w: &[Point2]| {
        let line = Line2::new(w[0], w[1]);
        line.length() > 1e-6 && Line2::new(line.nearest(at), at).length() <= reach
    };
    on || leader(shape, paper).is_some_and(|l| l.points.windows(2).any(near))
}

/// What a note being typed would look like.
pub fn preview(doc: &Document, tool: &NoteTool) -> Option<NoteShape> {
    let kind = tool.kind.or_else(|| first_type(doc));
    Some(NoteShape {
        note: tool.writing()?,
        height: kind.map_or(paramaxis_core::NOTE_HEIGHT, |k| doc.note_height(k)),
    })
}

fn first_type(doc: &Document) -> Option<ElementId> {
    doc.types_in(Category::TextNotes).first().copied()
}

// ---- Options ----

#[derive(Debug, Clone)]
pub enum Edit {
    Corners(usize),
    Align(TextAlign),
    Kind(ElementId),
    Width(String),
}

#[derive(Debug, Clone, PartialEq)]
struct Named<T>(T, String);

impl<T> fmt::Display for Named<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// Reads how wide text can be. Blank is as wide as it needs.
fn width_from(typed: &str) -> Option<Option<f64>> {
    if typed.trim().is_empty() {
        return Some(None);
    }
    match properties::parse(paramaxis_core::DataType::Length, typed) {
        Some(Value::Length(v)) if v >= 1.0 => Some(Some(v)),
        _ => None,
    }
}

fn shown_width(width: Option<f64>) -> String {
    width.map_or(String::new(), |w| properties::number(w, " mm"))
}

fn kinds(doc: &Document) -> Vec<Named<ElementId>> {
    let kinds = doc.types_in(Category::TextNotes).into_iter();
    kinds
        .map(|id| {
            let height = properties::number(doc.note_height(id), " mm");
            Named(
                id,
                format!("{} ({height})", doc.name(id).unwrap_or_default()),
            )
        })
        .collect()
}

fn aligns() -> [Named<TextAlign>; 3] {
    TextAlign::ALL.map(|a| Named(a, a.name().into()))
}

pub fn strip<'a>(doc: &Document, tool: &NoteTool, typed: Option<&String>) -> Element<'a, Edit> {
    let leaders = ["No leader", "Straight leader", "Leader with a corner"];
    let leaders: Vec<_> = (0..3).map(|i| Named(i, leaders[i].into())).collect();
    let leader = leaders.get(tool.corners()).cloned();
    let kinds = kinds(doc);
    let kind = tool.kind.or_else(|| first_type(doc));
    let kind = kinds.iter().find(|k| Some(k.0) == kind).cloned();
    let width = typed.cloned().unwrap_or_else(|| shown_width(tool.width));
    row![
        pick_list(leaders, leader, |l| Edit::Corners(l.0))
            .text_size(TEXT_SIZE)
            .padding([3, 8]),
        pick_list(kinds, kind, |k| Edit::Kind(k.0))
            .text_size(TEXT_SIZE)
            .padding([3, 8]),
        pick_list(
            aligns(),
            Some(Named(tool.align, tool.align.name().into())),
            |a| Edit::Align(a.0)
        )
        .text_size(TEXT_SIZE)
        .padding([3, 8]),
        text("Wrap at").size(TEXT_SIZE),
        text_input("No limit", &width)
            .id("Note Wrap")
            .size(TEXT_SIZE)
            .padding([2, 6])
            .width(90)
            .on_input(Edit::Width),
        text("on paper").size(TEXT_SIZE).style(text::secondary),
    ]
    .spacing(10)
    .align_y(Center)
    .into()
}

// ---- The dialog ----

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    changes: Option<ElementId>,
    words: text_editor::Content,
    kind: Option<ElementId>,
    align: TextAlign,
    width: String,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Words(text_editor::Action),
    Kind(ElementId),
    Align(TextAlign),
    Width(String),
    Apply,
    Cancel,
}

impl App {
    /// Sets up the dialog for the note that is selected.
    pub fn edit_note(&mut self) {
        let one = self.view.selected.first().copied();
        let one = one.filter(|_| self.view.selected.len() == 1);
        let Some((id, note)) = one.and_then(|id| Some((id, self.doc.note(id).ok()?))) else {
            self.review.note = Draft::default();
            return;
        };
        self.review.note = Draft {
            changes: Some(id),
            words: text_editor::Content::with_text(&note.text),
            kind: self.doc.type_of(id).ok(),
            align: note.align,
            width: shown_width(note.width),
            problem: None,
        };
    }

    pub fn update_note(&mut self, message: Message) {
        let draft = &mut self.review.note;
        draft.problem = None;
        match message {
            Message::Help => {}
            Message::Words(action) => draft.words.perform(action),
            Message::Kind(kind) => draft.kind = Some(kind),
            Message::Align(align) => draft.align = align,
            Message::Width(typed) => draft.width = typed,
            Message::Cancel => self.review.page = None,
            Message::Apply => match self.apply_note() {
                Ok(()) => self.review.page = None,
                Err(problem) => self.review.note.problem = Some(problem),
            },
        }
    }

    fn apply_note(&mut self) -> Result<(), String> {
        let draft = &self.review.note;
        let (Some(id), Some(kind)) = (draft.changes, draft.kind) else {
            return Err("Select one text note first.".into());
        };
        let words = draft.words.text().trim().replace('\t', " ");
        if words.is_empty() {
            return Err("Type what it says.".into());
        }
        let width = width_from(&draft.width);
        let width = width.ok_or("Wrap at needs a length, or nothing.")?;
        let note = self.doc.note(id).map_err(|e| e.to_string())?;
        let note = Note {
            text: words,
            align: draft.align,
            width,
            ..note.clone()
        };
        self.notice = None;
        self.change("Edit Text", |t| {
            t.set_note(id, note)?;
            t.change_type(id, kind)
        });
        self.notice.take().map_or(Ok(()), Err)
    }

    pub fn update_note_options(&mut self, edit: Edit) {
        let Some(crate::tool::Tool::Note(tool)) = &mut self.tool else {
            return;
        };
        match edit {
            Edit::Corners(corners) => tool.set_corners(corners),
            Edit::Align(align) => tool.align = align,
            Edit::Kind(kind) => tool.kind = Some(kind),
            Edit::Width(typed) => {
                tool.width = width_from(&typed).unwrap_or(tool.width);
                self.texts.insert(crate::tool_options::Field::Wrap, typed);
            }
        }
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary);
    let kinds = kinds(doc);
    let kind = kinds.iter().find(|k| Some(k.0) == draft.kind).cloned();
    let align = Named(draft.align, draft.align.name().into());
    column![
        title("Edit Text", Some(Message::Cancel), Some(Message::Help)),
        text_editor(&draft.words)
            .id("Note Words")
            .size(14)
            .height(Length::Fixed(150.0))
            .on_action(Message::Words),
        row![
            faint("Type"),
            pick_list(kinds, kind, |k| Message::Kind(k.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8]),
            faint("Align"),
            pick_list(aligns(), Some(align), |a| Message::Align(a.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8]),
            faint("Wrap at"),
            text_input("No limit", &draft.width)
                .id("Note Width")
                .size(TEXT_SIZE)
                .padding([4, 8])
                .width(90)
                .on_input(Message::Width)
                .on_submit(Message::Apply),
        ]
        .spacing(8)
        .align_y(Center),
        faint(
            "How big it is belongs to its type: Edit type, in Properties, has its height on paper."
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
            main("OK", Some(Message::Apply)),
        ]
        .spacing(8),
    )
    .spacing(12)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(text: &str, width: Option<f64>) -> NoteShape {
        NoteShape {
            note: Note {
                width,
                ..Note::new(p(0.0, 0.0), text)
            },
            height: 2.5,
        }
    }

    #[test]
    fn long_lines_carry_on() {
        let words = "Seal all round the frame with mastic";
        assert_eq!(lines(&shape(words, None)).len(), 1);
        let wrapped = lines(&shape(words, Some(25.0)));
        assert!(wrapped.len() > 2);
        assert!(wrapped.iter().all(|l| width_of(l, 2.5) <= 25.0));
        assert_eq!(wrapped.join(" "), words);
        // A word too long to fit has a line to itself.
        assert_eq!(lines(&shape("a incomprehensible b", Some(3.0))).len(), 3);
        assert_eq!(lines(&shape("a\n\nb", Some(30.0))), ["a", "", "b"]);
    }

    #[test]
    fn notes_go_on_paper_at_the_size_of_their_type() {
        use crate::drawing::{Drawing, Item};
        let mut note = shape("One\ntwo", None);
        note.height = 5.0;
        note.note.leader = vec![p(-5000.0, 0.0)];
        let mut d = Drawing::default();
        let mark = crate::plan::Mark::Note(note);
        mark.add_to(&mut d, 50.0, iced::Color::BLACK);
        let texts = d.items.iter().filter_map(|i| match i {
            Item::Text {
                at, height, text, ..
            } => Some((at.y, *height, text.as_str())),
            _ => None,
        });
        assert_eq!(
            texts.collect::<Vec<_>>(),
            [(0.0, 5.0, "One"), (-8.25, 5.0, "two")]
        );
        assert!(d.items.iter().any(|i| matches!(i, Item::Fill { .. })));
    }

    #[test]
    fn leaders_reach_the_nearer_side() {
        let mut note = shape("Text\nbelow", None);
        for (x, from_left) in [(-5000.0, true), (9000.0, false)] {
            note.note.leader = vec![p(x, -900.0)];
            let [low, high] = extent(&note, 50.0);
            assert!((high.y - 62.5).abs() < 1e-9 && low.y < -200.0);
            let found = leader(&note, 50.0).unwrap();
            let end = found.points[1];
            assert_eq!(end.y, 0.0);
            assert_eq!(end.x < low.x, from_left);
            assert_eq!(end.x > high.x, !from_left);
            assert_eq!(found.head[0], p(x, -900.0));
            assert!(is_at(&note, 50.0, p(x, -900.0), 10.0));
        }
        assert!(is_at(&note, 50.0, p(20.0, -200.0), 10.0));
        assert!(!is_at(&note, 50.0, p(20.0, -2000.0), 10.0));
    }
}
