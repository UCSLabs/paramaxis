//! Writing on views: how it is laid out on paper, the options for placing it
//! and the dialog that changes it.

use std::fmt;
use std::ops::Range;

use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::widget::{button, canvas, column, pick_list, row, space, text, text_editor, text_input};
use iced::{Center, Element, Fill, Font, Length, Rectangle, Renderer, Theme, mouse};
use paramaxis_core::{
    Category, Document, ElementId, Lettering, Line2, ListKind, Note, NoteShape, Point2, TextAlign,
    Value,
};
use paramaxis_tools::NoteTool;

use crate::app::App;
use crate::dialog::{cancel, main, title};
use crate::drawing::{Align, p, width_in};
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

/// How thick the line under a word is, for each millimetre of its height.
pub const UNDERLINE: f64 = 0.07;
/// How far in each list is from the one it is in, likewise.
const INDENT: f64 = 2.6;

/// Letters in a row that look alike, in place.
pub struct Run {
    /// The middle of their height, at the end or middle that they are lined
    /// up by.
    pub at: Point2,
    pub text: String,
    pub look: Lettering,
    pub align: Align,
    /// On paper.
    width: f64,
}

impl Run {
    /// The line under it, if it has one.
    pub fn underline(&self, height: f64, paper: f64) -> Option<[Point2; 2]> {
        let width = self.width * paper;
        let left = match self.align {
            Align::Left => self.at.x,
            Align::Centre => self.at.x - width / 2.0,
            Align::Right => self.at.x - width,
        };
        let y = self.at.y - height * 0.72 * paper;
        self.look
            .underline
            .then(|| [p(left, y), p(left + width, y)])
    }
}

/// One that is as wide as that of PDFs in each of its looks, and that the
/// computer has. The usual one of a Mac has no bold letters to be found.
const FAMILY: &str = match cfg!(any(target_os = "macos", windows)) {
    true => "Arial",
    false => "Liberation Sans",
};

/// The font that letters on drawings are shown in.
pub fn font(look: Lettering) -> Font {
    Font {
        weight: match look.bold {
            true => iced::font::Weight::Bold,
            false => iced::font::Weight::Normal,
        },
        style: match look.italic {
            true => iced::font::Style::Italic,
            false => iced::font::Style::Normal,
        },
        ..Font::with_name(FAMILY)
    }
}

/// One line as it is on paper.
struct Line {
    /// Any bullet or number comes before the words.
    mark: Option<String>,
    /// How far in from the left the words start.
    indent: f64,
    words: Range<usize>,
    width: f64,
}

/// The lines of a note, carried on to others where they are too wide.
fn lines(shape: &NoteShape) -> Vec<Line> {
    let note = &shape.note;
    let width = |range: Range<usize>| -> f64 {
        let parts = note.stretches(range).into_iter();
        parts
            .map(|(r, look)| width_in(&note.text[r], shape.height, look))
            .sum()
    };
    let mut lines = vec![];
    let mut from = 0;
    for (typed, mark) in note.text.split('\n').zip(note.marks()) {
        let depth = mark
            .as_ref()
            .map_or(0.0, |(_, depth)| f64::from(*depth) + 1.0);
        let indent = depth * INDENT * shape.height;
        let most = note.width.map(|w| (w - indent).max(0.0));
        let mut mark = mark.map(|(mark, _)| mark);
        let mut add = |words: Range<usize>| {
            lines.push(Line {
                mark: mark.take(),
                indent,
                width: width(words.clone()),
                words,
            });
        };
        let (mut start, mut end, mut at) = (from, from, from);
        for word in typed.split(' ') {
            let to = at + word.len();
            if end > start && most.is_some_and(|most| width(start..to) > most) {
                add(start..end);
                start = at;
            }
            end = to;
            at = to + 1;
        }
        add(start..end);
        from += typed.len() + 1;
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

/// Where everything in a note goes. `paper` is how many millimetres each one
/// on paper stands for.
pub fn placed(shape: &NoteShape, paper: f64) -> Vec<Run> {
    let note = &shape.note;
    let pitch = shape.height * PITCH * paper;
    let mut runs = vec![];
    for (i, line) in lines(shape).into_iter().enumerate() {
        let y = note.at.y - pitch * i as f64;
        // From where they are all lined up to the start of the words.
        let start = match note.align {
            TextAlign::Left => line.indent,
            TextAlign::Center => -line.width / 2.0,
            TextAlign::Right => -line.width,
        };
        let place = |across: f64| p(note.at.x + across * paper, y);
        if let Some(mark) = line.mark {
            let look = Lettering {
                underline: false,
                ..note.look_of(line.words.start..(line.words.start + 1).min(line.words.end))
            };
            let width = width_in(&mark, shape.height, look);
            runs.push(Run {
                at: place(start - (INDENT * shape.height).max(width + shape.height * GAP)),
                text: mark,
                look,
                align: Align::Left,
                width,
            });
        }
        let parts = note.stretches(line.words);
        if let [(range, look)] = &parts[..]
            && line.indent == 0.0
        {
            // All in one, it is lined up whatever font it is shown in.
            runs.push(Run {
                at: place(0.0),
                text: note.text[range.clone()].into(),
                look: *look,
                align: align(note.align),
                width: line.width,
            });
            continue;
        }
        let mut across = start;
        for (range, look) in parts {
            let text = &note.text[range];
            let width = width_in(text, shape.height, look);
            runs.push(Run {
                at: place(across),
                text: text.into(),
                look,
                align: Align::Left,
                width,
            });
            across += width;
        }
    }
    runs
}

/// The bottom left and top right of what is written.
pub fn extent(shape: &NoteShape, paper: f64) -> [Point2; 2] {
    let (at, lines) = (shape.note.at, lines(shape));
    let most = |width: fn(&Line) -> f64| lines.iter().map(width).fold(0.0, f64::max) * paper;
    let (left, wide) = match shape.note.align {
        TextAlign::Left => (at.x, most(|l| l.indent + l.width)),
        // Numbers are out to the left of the words.
        TextAlign::Center => {
            let (words, all) = (most(|l| l.width), most(|l| l.width / 2.0 + l.indent));
            let before = all.max(words / 2.0);
            (at.x - before, before + words / 2.0)
        }
        TextAlign::Right => {
            let all = most(|l| l.width + l.indent);
            (at.x - all, all)
        }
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
    /// The same words with how they look and the lists they are in.
    note: Option<Note>,
    /// What is typed next looks like this, if not like what is before it.
    next: Option<Lettering>,
    kind: Option<ElementId>,
    align: TextAlign,
    width: String,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Words(text_editor::Action),
    /// Makes what is selected bold and so on, or no longer.
    Look(Which),
    /// Puts the lines that are selected in a list.
    List(Option<ListKind>),
    /// Moves them further in, or out again.
    Indent(bool),
    Kind(ElementId),
    Align(TextAlign),
    Width(String),
    Apply,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Bold,
    Italic,
    Underline,
}

impl Which {
    fn of(self, look: &mut Lettering) -> &mut bool {
        match self {
            Self::Bold => &mut look.bold,
            Self::Italic => &mut look.italic,
            Self::Underline => &mut look.underline,
        }
    }
}

impl Draft {
    fn typed(&self) -> String {
        let lines = self.words.lines().map(|l| l.text.into_owned());
        lines.collect::<Vec<_>>().join("\n")
    }

    /// What is selected, in bytes from the start, or where the next letter goes.
    fn range(&self) -> Range<usize> {
        let cursor = self.words.cursor();
        let place = |at: text_editor::Position| {
            let before = self.words.lines().take(at.line);
            before.map(|l| l.text.len() + 1).sum::<usize>() + at.column
        };
        let at = place(cursor.position);
        let other = cursor.selection.map_or(at, place);
        at.min(other)..at.max(other)
    }

    fn lines(&self) -> std::ops::RangeInclusive<usize> {
        let cursor = self.words.cursor();
        let at = cursor.position.line;
        let other = cursor.selection.map_or(at, |s| s.line);
        at.min(other)..=at.max(other)
    }

    /// How what is selected looks, or what is typed next.
    fn look(&self) -> Lettering {
        let now = || Some(self.note.as_ref()?.look_of(self.range()));
        self.next.or_else(now).unwrap_or_default()
    }

    fn perform(&mut self, action: text_editor::Action) {
        use text_editor::{Action, Edit};
        let line = self.words.cursor().position.line;
        let is_empty = self.words.line(line).is_some_and(|l| l.text.is_empty());
        // Enter on a line with nothing in it ends the list.
        if let (Action::Edit(Edit::Enter), true, Some(note)) =
            (&action, is_empty, self.note.as_mut())
            && note.list_of(line).is_some()
        {
            note.set_list(line..=line, None);
            return;
        }
        let edits = action.is_edit();
        self.words.perform(action);
        if !edits {
            self.next = None;
            return;
        }
        let typed = self.typed();
        let Some(note) = &mut self.note else {
            return;
        };
        let new = note.retype(&typed);
        if let Some(look) = self.next.filter(|_| !new.is_empty()) {
            note.set_look(new, |l| *l = look);
            self.next = None;
        }
    }

    fn change_look(&mut self, which: Which) {
        let mut look = self.look();
        let on = !*which.of(&mut look);
        *which.of(&mut look) = on;
        let range = self.range();
        match (&mut self.note, range.is_empty()) {
            (Some(note), false) => note.set_look(range, |l| *which.of(l) = on),
            _ => self.next = Some(look),
        }
    }
}

/// Shows the words being edited as they will look.
struct Shown {
    note: Option<Note>,
    line: usize,
}

impl Highlighter for Shown {
    type Settings = Option<Note>;
    type Highlight = Lettering;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Lettering)>;

    fn new(note: &Option<Note>) -> Self {
        Self {
            note: note.clone(),
            line: 0,
        }
    }

    fn update(&mut self, note: &Option<Note>) {
        self.note.clone_from(note);
        self.line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let mut found = vec![];
        if let Some(note) = &self.note {
            let before = note.text.split('\n').take(self.line);
            let from: usize = before.map(|l| l.len() + 1).sum();
            let to = (from + line.len()).min(note.text.len());
            if from <= to {
                let parts = note.stretches(from..to).into_iter();
                found = parts
                    .map(|(r, look)| (r.start - from..r.end - from, look))
                    .collect();
            }
        }
        self.line += 1;
        found.into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

/// The note as it will be on paper.
struct Preview(NoteShape);

impl<Message> canvas::Program<Message> for Preview {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let white = iced::Color::WHITE;
        frame.fill_rectangle(iced::Point::ORIGIN, bounds.size(), crate::plan::tone(white));
        let view = crate::plan::Transform::fit(&extent(&self.0, 1.0), bounds.size());
        // No larger than it is easy to read.
        let view = view.at_least(0.18);
        crate::plan::draw_note(&mut frame, &self.0, view, 1, iced::Color::BLACK.into());
        let edge =
            canvas::Stroke::default().with_color(theme.extended_palette().background.strong.color);
        frame.stroke_rectangle(iced::Point::ORIGIN, bounds.size(), edge);
        vec![frame.into_geometry()]
    }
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
            note: Some(note.clone()),
            next: None,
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
            Message::Words(action) => draft.perform(action),
            Message::Look(which) => draft.change_look(which),
            Message::List(kind) => {
                let lines = draft.lines();
                if let Some(note) = &mut draft.note {
                    note.set_list(lines, kind);
                }
            }
            Message::Indent(further) => {
                let lines = draft.lines();
                if let Some(note) = &mut draft.note {
                    note.indent(lines, further);
                }
            }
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
        let mut words = draft.note.clone().ok_or("Select one text note first.")?;
        // One letter at a time, so that those round them keep their looks.
        while let Some(i) = words.text.find('\t') {
            words.replace(i..i + 1, " ");
        }
        words.tidy();
        if words.text.is_empty() {
            return Err("Type what it says.".into());
        }
        let width = width_from(&draft.width);
        let width = width.ok_or("Wrap at needs a length, or nothing.")?;
        let note = self.doc.note(id).map_err(|e| e.to_string())?;
        let note = Note {
            text: words.text,
            looks: words.looks,
            lists: words.lists,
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

/// Only one thing about how letters look.
fn look_of(which: Which) -> Lettering {
    let mut look = Lettering::default();
    *which.of(&mut look) = true;
    look
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary);
    let kinds = kinds(doc);
    let kind = kinds.iter().find(|k| Some(k.0) == draft.kind).cloned();
    let align = Named(draft.align, draft.align.name().into());
    let look = draft.look();
    let press = |label: &'static str, which: Which, on: bool| {
        let shown = Lettering {
            underline: false,
            ..look_of(which)
        };
        button(text(label).size(13).font(font(shown)).center())
            .width(30)
            .padding([3, 0])
            .style(crate::ribbon::flat(on))
            .on_press(Message::Look(which))
    };
    let line = *draft.lines().start();
    let listed = draft.note.as_ref().and_then(|n| n.list_of(line));
    let lists: Vec<_> = std::iter::once(Named(None, "No list".to_string()))
        .chain(ListKind::ALL.map(|k| Named(Some(k), k.name().into())))
        .collect();
    let list = lists
        .iter()
        .find(|l| l.0 == listed.map(|l| l.kind))
        .cloned();
    let step = |label: &'static str, further: bool| {
        button(text(label).size(TEXT_SIZE))
            .padding([4, 8])
            .style(button::subtle)
            .on_press_maybe(listed.map(|_| Message::Indent(further)))
    };
    let height = draft
        .kind
        .map_or(paramaxis_core::NOTE_HEIGHT, |k| doc.note_height(k));
    let preview = draft.note.as_ref().map(|note| {
        let note = Note {
            at: p(0.0, 0.0),
            leader: vec![],
            align: draft.align,
            width: width_from(&draft.width).unwrap_or(note.width),
            ..note.clone()
        };
        canvas(Preview(NoteShape { note, height }))
            .width(Fill)
            .height(Fill)
    });
    column![
        title("Edit Text", Some(Message::Cancel), Some(Message::Help)),
        row![
            press("B", Which::Bold, look.bold),
            press("I", Which::Italic, look.italic),
            press("U", Which::Underline, look.underline),
            space().width(8),
            pick_list(lists, list, |l| Message::List(l.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8]),
            step("Further in", true),
            step("Further out", false),
        ]
        .spacing(4)
        .align_y(Center),
        text_editor(&draft.words)
            .id("Note Words")
            .size(14)
            .font(font(Lettering::default()))
            .height(Length::Fixed(130.0))
            .on_action(Message::Words)
            .key_binding(|press| {
                let which = match press.key.as_ref() {
                    iced::keyboard::Key::Character("b") => Some(Which::Bold),
                    iced::keyboard::Key::Character("i") => Some(Which::Italic),
                    iced::keyboard::Key::Character("u") => Some(Which::Underline),
                    _ => None,
                };
                let held = press.modifiers.command() && !press.modifiers.alt();
                match which.filter(|_| held) {
                    Some(which) => Some(text_editor::Binding::Custom(Message::Look(which))),
                    None => text_editor::Binding::from_key_press(press),
                }
            })
            .highlight_with::<Shown>(draft.note.clone(), |look, theme: &Theme| Format {
                // It cannot draw lines under words.
                color: look.underline.then(|| theme.palette().primary),
                font: Some(font(*look)),
            }),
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
    .push(preview)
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

    fn says(shape: &NoteShape) -> Vec<String> {
        let lines = lines(shape).into_iter();
        lines.map(|l| shape.note.text[l.words].into()).collect()
    }

    #[test]
    fn long_lines_carry_on() {
        let words = "Seal all round the frame with mastic";
        assert_eq!(says(&shape(words, None)).len(), 1);
        let mut note = shape(words, Some(25.0));
        let wrapped = says(&note);
        assert!(wrapped.len() > 2);
        assert!(lines(&note).iter().all(|l| l.width <= 25.0));
        assert_eq!(wrapped.join(" "), words);
        // Bold letters are wider, so fewer of them may fit.
        let usual = lines(&note)[0].width;
        note.note.set_look(0..words.len(), |l| l.bold = true);
        assert!(lines(&note).iter().all(|l| l.width <= 25.0));
        assert!(lines(&note)[0].width > usual || says(&note)[0] != wrapped[0]);
        // A word too long to fit has a line to itself.
        assert_eq!(says(&shape("a incomprehensible b", Some(3.0))).len(), 3);
        assert_eq!(says(&shape("a\n\nb", Some(30.0))), ["a", "", "b"]);
    }

    #[test]
    fn looks_and_lists_go_in_place() {
        let mut note = shape("Fit the door\nfirst fix here\nthen", None);
        note.note.set_look(4..7, |l| l.bold = true);
        note.note.set_look(8..12, |l| l.underline = true);
        note.note.set_list(1..=2, Some(ListKind::Numbers));
        let runs = placed(&note, 1.0);
        let words: Vec<_> = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(
            words,
            [
                "Fit ",
                "the",
                " ",
                "door",
                "1.",
                "first fix here",
                "2.",
                "then"
            ]
        );
        // Each starts where the last one ends.
        for pair in runs[..4].windows(2) {
            assert!((pair[0].at.x + pair[0].width - pair[1].at.x).abs() < 1e-9);
        }
        assert!(runs[1].look.bold && runs[2].underline(2.5, 1.0).is_none());
        let [a, b] = runs[3].underline(2.5, 1.0).unwrap();
        assert!(a.y < -1.25 && b.x > a.x);
        // Numbers are at the edge, and what they number is in from it.
        assert_eq!(runs[4].at.x, 0.0);
        assert_eq!(runs[5].at.x, runs[7].at.x);
        assert!(runs[5].at.x > runs[4].width);
        for align in TextAlign::ALL {
            note.note.align = align;
            let [low, high] = extent(&note, 1.0);
            for run in placed(&note, 1.0).iter().filter(|r| r.align == Align::Left) {
                assert!(run.at.x >= low.x - 1e-9, "{align:?} {}", run.text);
                assert!(run.at.x + run.width <= high.x + 1e-9, "{align:?}");
            }
        }
        // PDFs have the fonts that those are in.
        let mut d = crate::drawing::Drawing::default();
        crate::plan::Mark::Note(note).add_to(&mut d, 1.0, iced::Color::BLACK);
        let bytes = crate::pdf::write("Test", &[((100.0, 100.0), d)]);
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(pdf.contains("Helvetica-Bold") && pdf.contains("/F2 "));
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
