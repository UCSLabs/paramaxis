//! Writing on views: how it is laid out on paper, the options for placing it
//! and the dialog that changes it.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::widget::{button, canvas, column, pick_list, row, space, text, text_editor, text_input};
use iced::{Center, Element, Fill, Font, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use paramaxis_core::{
    Category, Document, Drawn, ElementId, Lettering, Line2, ListKind, MarkShape, Meets, Note,
    NoteShape, Point2, TagEnd, TagLine, TextAlign, Value, ViewMark,
};
use paramaxis_tools::NoteTool;

use crate::app::App;
use crate::dialog::{cancel, main, title};
use crate::drawing::{Align, p, width_in};
use crate::plan::{self, ACCENT, BOX_THRESHOLD, Mark, Transform};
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
    /// How tall its capitals are, on paper.
    pub height: f64,
    width: f64,
    /// How far up it is from the rest of its line, on paper.
    up: f64,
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
        let y = self.at.y - (self.up + height * 0.72) * paper;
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

/// How tall raised and lowered letters are, as part of the rest.
const SMALL: f64 = 0.62;
/// How far up the middle of them goes, for each millimetre of that.
const RAISE: f64 = 0.4;

/// What some words say, how tall they are and how far up they go.
fn lettered(text: &str, height: f64, look: Lettering) -> (String, f64, f64) {
    let text = match look.capitals {
        true => text.to_uppercase(),
        false => text.into(),
    };
    match (look.raised, look.lowered) {
        (true, _) => (text, height * SMALL, height * RAISE),
        (_, true) => (text, height * SMALL, -height * RAISE),
        _ => (text, height, 0.0),
    }
}

fn wide(text: &str, height: f64, look: Lettering) -> f64 {
    let (text, height, _) = lettered(text, height, look);
    width_in(&text, height, look)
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
            .map(|(r, look)| wide(&note.text[r], shape.height, look))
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
        let lift = |at: Point2, up: f64| p(at.x, at.y + up * paper);
        if let Some(mark) = line.mark {
            let look = Lettering {
                underline: false,
                capitals: false,
                raised: false,
                lowered: false,
                ..note.look_of(line.words.start..(line.words.start + 1).min(line.words.end))
            };
            let width = width_in(&mark, shape.height, look);
            runs.push(Run {
                at: place(start - (INDENT * shape.height).max(width + shape.height * GAP)),
                text: mark,
                look,
                align: Align::Left,
                height: shape.height,
                width,
                up: 0.0,
            });
        }
        let parts = note.stretches(line.words);
        if let [(range, look)] = &parts[..]
            && line.indent == 0.0
        {
            // All in one, it is lined up whatever font it is shown in.
            let (text, height, up) = lettered(&note.text[range.clone()], shape.height, *look);
            runs.push(Run {
                at: lift(place(0.0), up),
                text,
                look: *look,
                align: align(note.align),
                height,
                width: line.width,
                up,
            });
            continue;
        }
        let mut across = start;
        for (range, look) in parts {
            let (text, height, up) = lettered(&note.text[range], shape.height, look);
            let width = width_in(&text, height, look);
            runs.push(Run {
                at: lift(place(across), up),
                text,
                look,
                align: Align::Left,
                height,
                width,
                up,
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

/// Where leaders that come from the left meet it, and those from the right.
fn meeting(shape: &NoteShape, paper: f64) -> [Point2; 2] {
    let [low, high] = extent(shape, paper);
    let gap = shape.height * GAP * paper;
    let half = shape.height * paper / 2.0;
    let y = |side: usize| match shape.note.meets[side] {
        Meets::First => high.y - half,
        Meets::Middle => (low.y + high.y) / 2.0,
        Meets::Last => low.y + half,
    };
    [p(low.x - gap, y(0)), p(high.x + gap, y(1))]
}

/// Which side a leader comes from: 0 for the left.
fn side_of(shape: &NoteShape, paper: f64, leader: &[Point2]) -> usize {
    let [low, high] = extent(shape, paper);
    let from = leader.last().map_or(low.x, |q| q.x);
    usize::from(from > (low.x + high.x) / 2.0)
}

/// How many lines a leader that bends is made of.
const BENDS: usize = 24;

/// From each thing that a note points to, to the nearer side of it.
pub fn leaders(shape: &NoteShape, paper: f64) -> Vec<Leader> {
    let ends = meeting(shape, paper);
    let all = shape.note.leaders();
    let all = all.map(|leader| {
        let end = ends[side_of(shape, paper, leader)];
        match leader[..] {
            [tip, corner] if shape.note.curved => {
                let bent = (0..=BENDS).map(|i| {
                    let t = i as f64 / BENDS as f64;
                    let [a, b, c] = [(1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t];
                    p(
                        a * tip.x + b * corner.x + c * end.x,
                        a * tip.y + b * corner.y + c * end.y,
                    )
                });
                pointing(bent.collect(), paper)
            }
            _ => pointing(leader.iter().copied().chain([end]).collect(), paper),
        }
    });
    all.collect()
}

/// A leader by those points, the first of which is its tip.
pub fn pointing(points: Vec<Point2>, paper: f64) -> Leader {
    let tip = points[0];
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
    Leader {
        points,
        head: [tip, corner(1.0), corner(-1.0)],
    }
}

// ---- Dragging ----

/// Part of a note that can be dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// A point of one of its leaders: 0 for the tip, or 1 for the corner.
    Leader(usize, usize),
    /// How wide it can be.
    Width,
    /// The number of a cloud, which is no note.
    Number,
    /// A corner of a mark for another view, in order round it, or an end: 0
    /// for where it starts, and 2 for the other.
    Corner(usize),
    /// Where one of the lines of a tag ends, or bends.
    End(usize),
    Bend(usize),
}

/// What is selected, if parts of it can be dragged.
#[derive(Clone, Copy)]
pub enum Chosen<'a> {
    Note(&'a NoteShape),
    /// A cloud with a number beside it.
    Cloud(&'a Drawn),
    /// What stands for another view, where it starts, and its name.
    Mark(Point2, ViewMark, &'a str),
    /// A tag with lines to what it is about, and where that tag is.
    Tag(&'a Mark, Point2, &'a [TagEnd]),
}

/// What it becomes by that.
#[derive(Debug, Clone)]
pub enum Reshaped {
    Note(Box<Note>),
    /// Where the number of a cloud goes.
    Number(Point2),
    /// Where a mark for another view starts and ends.
    Mark(Point2, Point2),
    /// How the line of a tag goes to something.
    Tag(ElementId, TagLine),
}

/// What is held of the note that is selected, where that was pressed and where
/// it has been taken to.
#[derive(Debug, Clone, Copy)]
pub struct Held {
    hold: Hold,
    from: Point,
    to: Option<Point2>,
}

impl Held {
    pub fn drag(&mut self, at: Point, to: Point2) {
        if self.to.is_some() || self.from.distance(at) >= BOX_THRESHOLD {
            self.to = Some(to);
        }
    }

    /// What was held once it is let go, if it was dragged at all.
    pub fn done(self, chosen: Chosen<'_>, paper: f64) -> Option<Reshaped> {
        let to = self.to?;
        Some(match chosen {
            Chosen::Note(shape) => Reshaped::Note(Box::new(dragged(shape, paper, self.hold, to))),
            Chosen::Cloud(drawn) => {
                let (at, foot) = (drawn.label.as_ref()?.0, foot(drawn)?);
                Reshaped::Number(p(to.x + at.x - foot.x, to.y + at.y - foot.y))
            }
            Chosen::Mark(start, mark, _) => {
                let [start, end] = remarked(start, mark, paper, self.hold, to);
                Reshaped::Mark(start, end)
            }
            Chosen::Tag(_, at, ends) => {
                let (Hold::End(i) | Hold::Bend(i)) = self.hold else {
                    return None;
                };
                let end = *ends.get(i)?;
                Reshaped::Tag(end.of, relined(at, end, paper, self.hold, to))
            }
        })
    }
}

/// How the line of a tag goes once part of it is dragged.
fn relined(at: Point2, leader: TagEnd, paper: f64, hold: Hold, to: Point2) -> TagLine {
    let mut line = leader.line;
    let close = |a: Point2, b: Point2| Line2::new(a, b).length() < 1.5 * paper;
    if matches!(hold, Hold::End(_)) {
        // Back where it would be by itself, it follows that again.
        line.end = (!close(to, leader.anchor)).then_some(to);
        return line;
    }
    let end = line.end.unwrap_or(leader.anchor);
    let mut to = to;
    if (to.y - at.y).abs() < 1.5 * paper {
        to.y = at.y;
    }
    // Pulled straight, or on to either end, it is no corner.
    line.corner = (!close(Line2::new(at, end).nearest(to), to)).then_some(to);
    line
}

/// Where a mark for another view starts and ends once part of it is dragged.
fn remarked(start: Point2, mark: ViewMark, paper: f64, hold: Hold, to: Point2) -> [Point2; 2] {
    let (mut start, mut end) = (start, mark.end);
    if mark.shape == MarkShape::Callout {
        // Each corner has the one before and the one after level with it.
        match hold {
            Hold::Corner(0) => start = to,
            Hold::Corner(1) => (end.x, start.y) = (to.x, to.y),
            Hold::Corner(2) => end = to,
            _ => (start.x, end.y) = (to.x, to.y),
        }
        return [start, end];
    }
    // The other end stays, and it settles level or upright with that.
    let other = if hold == Hold::Corner(0) { end } else { start };
    let mut to = to;
    if (to.y - other.y).abs() < 1.5 * paper {
        to.y = other.y;
    } else if (to.x - other.x).abs() < 1.5 * paper {
        to.x = other.x;
    }
    match hold {
        Hold::Corner(0) => [to, end],
        _ => [start, to],
    }
}

/// The note, cloud or mark that is selected, if nothing else is.
pub fn chosen<'a>(
    marks: &'a [(ElementId, Mark)],
    selected: &BTreeSet<ElementId>,
) -> Option<(ElementId, Chosen<'a>)> {
    let id = selected.first().filter(|_| selected.len() == 1)?;
    let (_, mark) = marks.iter().find(|(mark, _)| mark == id)?;
    let loose = match mark {
        Mark::Drawn(_, drawn) if drawn.is_loose => Some(Chosen::Cloud(drawn)),
        Mark::Drawn(_, drawn) => drawn.mark.map(|(start, mark)| {
            let says = drawn.label.as_ref().map_or("", |(_, says)| says);
            Chosen::Mark(start, mark, says)
        }),
        Mark::Tag { at, leaders, .. } => {
            (!leaders.is_empty()).then(|| Chosen::Tag(mark, *at, leaders))
        }
        _ => None,
    };
    Some((*id, mark.note().map(Chosen::Note).or(loose)?))
}

/// The middle of the bottom of the triangle round a cloud's number, where it is
/// held without hiding it.
fn foot(drawn: &Drawn) -> Option<Point2> {
    let (round, _) = drawn.lines.last()?;
    let [a, b] = [*round.first()?, *round.get(1)?];
    Some(p((a.x + b.x) / 2.0, (a.y + b.y) / 2.0))
}

fn holds(chosen: Chosen<'_>, paper: f64) -> Vec<(Hold, Point2)> {
    let shape = match chosen {
        Chosen::Note(shape) => shape,
        Chosen::Tag(_, at, ends) => {
            let ends = ends.iter().enumerate().flat_map(|(i, leader)| {
                let line = leader.line;
                let end = line.end.unwrap_or(leader.anchor);
                // Halfway along a straight one is where to bend it.
                let half = p((at.x + end.x) / 2.0, (at.y + end.y) / 2.0);
                let bend = line.corner.unwrap_or(half);
                [(Hold::End(i), end), (Hold::Bend(i), bend)]
            });
            return ends.collect();
        }
        Chosen::Cloud(drawn) => {
            let at = foot(drawn).into_iter();
            return at.map(|at| (Hold::Number, at)).collect();
        }
        Chosen::Mark(start, mark, _) => {
            let end = mark.end;
            let places = match mark.shape {
                MarkShape::Callout => {
                    vec![start, p(end.x, start.y), end, p(start.x, end.y)]
                }
                MarkShape::Section => vec![start, start, end],
                // By the tip of its arrow, however far off it looks.
                MarkShape::Elevation => {
                    let (x, y) = Line2::new(start, end).direction_at(0.0);
                    let tip = p(start.x + x * 6.0 * paper, start.y + y * 6.0 * paper);
                    vec![start, start, tip]
                }
            };
            let places = places.into_iter().enumerate();
            let is_held = |i: &usize| *i != 1 || mark.shape == MarkShape::Callout;
            let places = places.filter(|(i, _)| is_held(i));
            return places.map(|(i, at)| (Hold::Corner(i), at)).collect();
        }
    };
    let [low, high] = extent(shape, paper);
    let x = match shape.note.align {
        TextAlign::Right => low.x,
        _ => high.x,
    };
    let leaders = shape.note.leaders().enumerate();
    let leaders = leaders.flat_map(|(i, leader)| {
        let points = leader.iter().enumerate();
        points.map(move |(j, q)| (Hold::Leader(i, j), *q))
    });
    let width = (Hold::Width, p(x, (low.y + high.y) / 2.0));
    leaders.chain([width]).collect()
}

/// What would be dragged from a place on the screen.
pub fn held_at(
    chosen: Chosen<'_>,
    paper: f64,
    (view, size): (Transform, Size),
    at: Point,
) -> Option<Held> {
    let holds = holds(chosen, paper).into_iter();
    let near = holds.map(|(hold, q)| (view.to_screen(q, size).distance(at), hold));
    let near = near.filter(|(off, _)| *off <= 7.0);
    let (_, hold) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(Held {
        hold,
        from: at,
        to: None,
    })
}

fn dragged(shape: &NoteShape, paper: f64, hold: Hold, to: Point2) -> Note {
    let mut note = shape.note.clone();
    match hold {
        Hold::Leader(i, j) => {
            let mut all: Vec<_> = note.leaders().cloned().collect();
            let Some(point) = all.get_mut(i).and_then(|l| l.get_mut(j)) else {
                return note;
            };
            *point = to;
            // A corner settles level with the line that the leader goes to.
            let level = meeting(shape, paper)[side_of(shape, paper, &all[i])].y;
            if j == 1 && (to.y - level).abs() < 1.5 * paper {
                all[i][j].y = level;
            }
            note.set_leaders(all);
        }
        Hold::Width => {
            let [low, high] = extent(shape, paper);
            let wide = match note.align {
                TextAlign::Left => to.x - low.x,
                TextAlign::Center => 2.0 * (to.x - note.at.x),
                TextAlign::Right => high.x - to.x,
            };
            let wide = (wide / paper).max(shape.height * 2.0);
            note.width = Some((wide * 2.0).round() / 2.0);
        }
        Hold::Number | Hold::Corner(_) | Hold::End(_) | Hold::Bend(_) => {}
    }
    note
}

/// Draws the dots to drag the selected note by, and how it would be.
pub fn draw_holds(
    frame: &mut canvas::Frame,
    chosen: Chosen<'_>,
    scale: u32,
    view: Transform,
    held: Option<&Held>,
) {
    let (paper, size) = (f64::from(scale), frame.size());
    let moved = held.and_then(|held| held.done(chosen, paper));
    let places = match (chosen, moved) {
        (Chosen::Note(shape), Some(Reshaped::Note(note))) => {
            let height = shape.height;
            let moved = NoteShape {
                note: *note,
                height,
            };
            plan::draw_note(frame, &moved, view, scale, ACCENT.into());
            holds(Chosen::Note(&moved), paper)
        }
        (Chosen::Cloud(drawn), Some(Reshaped::Number(to))) => {
            // The triangle that goes round it.
            let by = drawn
                .label
                .as_ref()
                .map(|(at, _)| (to.x - at.x, to.y - at.y));
            let (x, y) = by.unwrap_or_default();
            let carried = |q: &Point2| p(q.x + x, q.y + y);
            if let Some((round, _)) = drawn.lines.last() {
                let points: Vec<_> = round.iter().map(carried).collect();
                let path = canvas::Path::new(|path| plan::add_line(path, &points, view, size));
                let pen = canvas::Stroke::default().with_color(plan::tone(ACCENT));
                frame.stroke(&path, pen.with_width(1.5));
            }
            let foot = foot(drawn).iter().map(carried).collect::<Vec<_>>();
            foot.into_iter().map(|at| (Hold::Number, at)).collect()
        }
        (Chosen::Mark(_, mark, says), Some(Reshaped::Mark(start, end))) => {
            let moved = ViewMark { end, ..mark };
            let drawn = moved.drawn(start, says.into(), paper);
            let drawn = Mark::Drawn(paramaxis_core::Category::Tags, drawn);
            drawn.draw(frame, view, scale, ACCENT);
            holds(Chosen::Mark(start, moved, says), paper)
        }
        (Chosen::Tag(mark, at, ends), Some(Reshaped::Tag(of, line))) => {
            let mut ends = ends.to_vec();
            let mut held = ends.iter_mut().filter(|e| e.of == of);
            held.by_ref().for_each(|e| e.line = line);
            let mut moved = mark.clone();
            if let Mark::Tag { leaders, .. } = &mut moved {
                leaders.clone_from(&ends);
            }
            moved.draw(frame, view, scale, ACCENT);
            holds(Chosen::Tag(&moved, at, &ends), paper)
        }
        _ => holds(chosen, paper),
    };
    for (_, at) in places {
        let dot = canvas::Path::circle(view.to_screen(at, size), 4.5);
        frame.fill(&dot, plan::tone(ACCENT));
        let rim = canvas::Stroke::default().with_color(plan::tone(plan::SHEET));
        frame.stroke(&dot, rim.with_width(1.0));
    }
}

// ---- Leaders of one that is there already ----

/// What the leaders of a note are like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointing {
    Nothing,
    Straight,
    Corner,
    Curved,
}

impl Pointing {
    const ALL: [Self; 4] = [Self::Nothing, Self::Straight, Self::Corner, Self::Curved];

    fn of(note: &Note) -> Self {
        match note.leaders().map(Vec::len).max() {
            None => Self::Nothing,
            Some(2) if note.curved => Self::Curved,
            Some(2) => Self::Corner,
            Some(_) => Self::Straight,
        }
    }

    /// How many clicks they take, and whether they bend.
    pub fn parts(self) -> (usize, bool) {
        match self {
            Self::Nothing => (0, false),
            Self::Straight => (1, false),
            Self::Corner => (2, false),
            Self::Curved => (2, true),
        }
    }
}

impl fmt::Display for Pointing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "No leader",
            Self::Straight => "Straight leader",
            Self::Corner => "Leader with a corner",
            Self::Curved => "Curved leader",
        })
    }
}

/// The note with leaders of another kind to the same places.
fn repointed(shape: &NoteShape, paper: f64, to: Pointing) -> Note {
    let mut note = shape.note.clone();
    let (corners, curved) = to.parts();
    note.curved = curved;
    if corners == 0 {
        note.set_leaders(vec![]);
        return note;
    }
    if note.leader.is_empty() {
        note = with_leader(shape, paper, 0);
        note.curved = curved;
    }
    let ends = meeting(shape, paper);
    let all = note.leaders().map(|leader| {
        let end = ends[side_of(shape, paper, leader)];
        match leader[..] {
            [tip] if corners == 2 => {
                // Level with the writing for a short way.
                let by = tip.x - end.x;
                let by = by.signum() * (by.abs() / 2.0).min(5.0 * paper);
                vec![tip, p(end.x + by, end.y)]
            }
            _ => leader[..leader.len().min(corners)].to_vec(),
        }
    });
    let all = all.collect();
    note.set_leaders(all);
    note
}

/// The note with another leader out to the left (0) or the right, below any
/// that are there, to be dragged to what it is about.
fn with_leader(shape: &NoteShape, paper: f64, side: usize) -> Note {
    let mut note = shape.note.clone();
    let mut all: Vec<_> = note.leaders().cloned().collect();
    let beside = all.iter().filter(|l| side_of(shape, paper, l) == side);
    let down = 10.0 + 6.0 * beside.count() as f64;
    let end = meeting(shape, paper)[side];
    let out = if side == 0 { -paper } else { paper };
    let tip = p(end.x + 15.0 * out, end.y - down * paper);
    all.push(match Pointing::of(&note).parts() {
        (2, _) => vec![tip, p(end.x + 5.0 * out, end.y)],
        _ => vec![tip],
    });
    note.set_leaders(all);
    note
}

/// What can be done to the leaders of the note that is selected.
pub fn bar<'a>(shape: &NoteShape, paper: f64) -> Element<'a, Box<Note>> {
    let note = &shape.note;
    let press = |label: &'static str, to: Option<Note>| {
        button(text(label).size(TEXT_SIZE))
            .padding([3, 8])
            .style(button::subtle)
            .on_press_maybe(to.map(Box::new))
    };
    let removed = (!note.leader.is_empty()).then(|| {
        let mut note = note.clone();
        let mut all: Vec<_> = note.leaders().cloned().collect();
        all.pop();
        note.set_leaders(all);
        note
    });
    let changed = shape.clone();
    let names = ["first line", "middle", "last line"];
    let meets = [0, 1].map(|side| {
        let mut leaders = note.leaders();
        let used = leaders.any(|l| side_of(shape, paper, l) == side);
        used.then(|| {
            let prefix = ["Left to", "Right to"][side];
            let named = |m: Meets| Named(m, format!("{prefix} {}", names[m as usize]));
            let note = note.clone();
            pick_list(Meets::ALL.map(named), Some(named(note.meets[side])), {
                move |to| {
                    let mut note = note.clone();
                    note.meets[side] = to.0;
                    Box::new(note)
                }
            })
            .text_size(TEXT_SIZE)
            .padding([3, 8])
        })
    });
    let [left, right] = meets;
    row![
        pick_list(Pointing::ALL, Some(Pointing::of(note)), move |to| {
            Box::new(repointed(&changed, paper, to))
        })
        .text_size(TEXT_SIZE)
        .padding([3, 8]),
        press("Add on left", Some(with_leader(shape, paper, 0))),
        press("Add on right", Some(with_leader(shape, paper, 1))),
        press("Remove last", removed),
    ]
    .push(left)
    .push(right)
    .spacing(8)
    .align_y(Center)
    .into()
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
    let mut leaders = leaders(shape, paper).into_iter();
    on || leaders.any(|l| l.points.windows(2).any(near))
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
    Pointing(Pointing),
    Look(Which),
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
    let parts = (tool.corners(), tool.curved());
    let leader = Pointing::ALL.into_iter().find(|p| p.parts() == parts);
    let looks = [
        (Which::Bold, "B"),
        (Which::Italic, "I"),
        (Which::Underline, "U"),
    ];
    let looks = looks.map(|(which, letter)| {
        let mut look = tool.look;
        let on = *which.of(&mut look);
        let shown = Lettering {
            underline: false,
            ..look_of(which)
        };
        button(text(letter).size(TEXT_SIZE).font(font(shown)))
            .padding([3, 8])
            .style(crate::ribbon::flat(on))
            .on_press(Edit::Look(which))
            .into()
    });
    let kinds = kinds(doc);
    let kind = tool.kind.or_else(|| first_type(doc));
    let kind = kinds.iter().find(|k| Some(k.0) == kind).cloned();
    let width = typed.cloned().unwrap_or_else(|| shown_width(tool.width));
    row![
        pick_list(Pointing::ALL, leader, Edit::Pointing)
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
    .push(tool.is_writing().then(|| row(looks).spacing(2)))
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
    /// Makes the first of them start from the next number, or the one before.
    Count(bool),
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
    Capitals,
    Raised,
    Lowered,
}

impl Which {
    pub fn flip(self, look: &mut Lettering) {
        let on = !*self.of(look);
        self.set(look, on);
    }

    /// Changes one thing about how letters look.
    fn set(self, look: &mut Lettering, on: bool) {
        match self {
            Self::Raised => look.lowered = false,
            Self::Lowered => look.raised = false,
            _ => {}
        }
        *self.of(look) = on;
    }

    pub fn of(self, look: &mut Lettering) -> &mut bool {
        match self {
            Self::Bold => &mut look.bold,
            Self::Italic => &mut look.italic,
            Self::Underline => &mut look.underline,
            Self::Capitals => &mut look.capitals,
            Self::Raised => &mut look.raised,
            Self::Lowered => &mut look.lowered,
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
        which.set(&mut look, on);
        let range = self.range();
        match (&mut self.note, range.is_empty()) {
            (Some(note), false) => note.set_look(range, |l| which.set(l, on)),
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
            Message::Count(further) => {
                let line = *draft.lines().start();
                if let Some(note) = &mut draft.note {
                    note.count(line, further);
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
            Edit::Pointing(to) => {
                let (corners, curved) = to.parts();
                tool.set_corners(corners, curved);
            }
            Edit::Look(which) => {
                which.flip(&mut tool.look);
            }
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
    let counted = listed.filter(|l| l.kind != ListKind::Bullets);
    let count = |label: &'static str, further: bool| {
        button(text(label).size(TEXT_SIZE))
            .padding([4, 8])
            .style(button::subtle)
            .on_press_maybe(counted.map(|_| Message::Count(further)))
    };
    let height = draft
        .kind
        .map_or(paramaxis_core::NOTE_HEIGHT, |k| doc.note_height(k));
    let preview = draft.note.as_ref().map(|note| {
        let note = Note {
            at: p(0.0, 0.0),
            leader: vec![],
            more: vec![],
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
            press("AA", Which::Capitals, look.capitals),
            press("x²", Which::Raised, look.raised),
            press("x₂", Which::Lowered, look.lowered),
            space().width(8),
            pick_list(lists, list, |l| Message::List(l.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8]),
            step("Further in", true),
            step("Further out", false),
            count("Number +", true),
            count("Number −", false),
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
                    iced::keyboard::Key::Character("a" | "A") if press.modifiers.shift() => {
                        Some(Which::Capitals)
                    }
                    iced::keyboard::Key::Character("=" | "+") => match press.modifiers.shift() {
                        true => Some(Which::Raised),
                        false => Some(Which::Lowered),
                    },
                    _ => None,
                };
                let held = press.modifiers.command() && !press.modifiers.alt();
                match which.filter(|_| held) {
                    Some(which) => Some(text_editor::Binding::Custom(Message::Look(which))),
                    None => text_editor::Binding::from_key_press(press),
                }
            })
            .highlight_with::<Shown>(draft.note.clone(), |look, theme: &Theme| Format {
                // It cannot draw lines under words, or letters of other sizes.
                color: (look.underline || look.capitals || look.raised || look.lowered)
                    .then(|| theme.palette().primary),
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
    fn raised_letters_are_small_and_high() {
        let mut note = shape("12 m2 of h2o", None);
        let usual = lines(&note)[0].width;
        note.note.set_look(4..5, |l| Which::Raised.set(l, true));
        note.note.set_look(10..11, |l| Which::Lowered.set(l, true));
        note.note.set_look(9..12, |l| Which::Capitals.set(l, true));
        let runs = placed(&note, 100.0);
        let says: Vec<_> = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(says, ["12 m", "2", " of ", "H", "2", "O"]);
        assert!(runs[1].height < 2.0 && runs[0].height == 2.5);
        assert!(runs[1].at.y > 50.0 && runs[4].at.y < -50.0 && runs[2].at.y == 0.0);
        assert!(runs[2].at.x - runs[1].at.x < runs[1].width * 101.0);
        assert!((lines(&note)[0].width - usual).abs() > 0.1);
        // One way or the other.
        note.note.set_look(4..5, |l| Which::Lowered.set(l, true));
        assert!(!note.note.look_of(4..5).raised);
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
            let found = leaders(&note, 50.0).remove(0);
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

    #[test]
    fn leaders_are_added_bent_and_dragged() {
        let mut note = shape("Text\nbelow", None);
        let [low, high] = extent(&note, 50.0);
        let change = |note: &mut NoteShape, to: Note| {
            note.note = to;
        };
        for side in [0, 1, 1] {
            let to = with_leader(&note, 50.0, side);
            change(&mut note, to);
        }
        let ends = |note: &NoteShape| -> Vec<Point2> {
            let all = leaders(note, 50.0).into_iter();
            all.map(|l| *l.points.last().unwrap()).collect()
        };
        let all = ends(&note);
        assert!(all[0].x < low.x && all[1].x > high.x && all[1] == all[2]);
        note.note.meets = [Meets::Last, Meets::Middle];
        let all = ends(&note);
        assert!((all[0].y + 206.25).abs() < 1e-6 && (all[1].y + 103.125).abs() < 1e-6);

        let to = repointed(&note, 50.0, Pointing::Curved);
        change(&mut note, to);
        let bent = &leaders(&note, 50.0)[0];
        let corner = note.note.leader[1];
        // It starts towards its corner, and never quite gets there.
        let near = bent.points.iter().map(|q| Line2::new(*q, corner).length());
        assert!(near.fold(f64::MAX, f64::min) > 20.0);
        assert_eq!(
            (bent.points[0], bent.points.len()),
            (note.note.leader[0], 25)
        );

        let to = dragged(&note, 50.0, Hold::Leader(2, 0), p(7.0, 8.0));
        assert_eq!(to.leaders().nth(2).unwrap()[0], p(7.0, 8.0));
        let level = all[0].y;
        let to = dragged(&note, 50.0, Hold::Leader(0, 1), p(-400.0, level + 40.0));
        assert_eq!(to.leader[1], p(-400.0, level));
        let to = dragged(&note, 50.0, Hold::Width, p(low.x + 1012.0, 0.0));
        assert_eq!(to.width, Some(20.0));
        let to = repointed(&note, 50.0, Pointing::Straight);
        assert!(to.leaders().all(|l| l.len() == 1) && !to.curved);
        let to = repointed(&note, 50.0, Pointing::Nothing);
        assert_eq!(to.leaders().count(), 0);
    }
}
