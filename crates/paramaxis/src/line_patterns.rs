//! The dialog for a project's own line patterns: dashes, dots and the spaces
//! between them.

use iced::widget::{
    button, canvas, column, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, Point, Rectangle, Renderer, Theme, mouse};
use paramaxis_core::{
    Dashes, DataType, Document, ElementId, LineMark, LinePattern, OwnLinePattern, Value,
};

use crate::app::App;
use crate::dialog::{self, action};
use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// How many dashes or dots a pattern can have, each with a space after it.
const MOST: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    chosen: Option<LinePattern>,
    name: String,
    /// Each dash or dot, with the length of it if it has one, and of the space
    /// after it.
    parts: Vec<(Kind, String, String)>,
    problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dash,
    Dot,
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Dash => "Dash",
            Self::Dot => "Dot",
        })
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Choose(LinePattern),
    Named(String),
    Part(usize, Kind),
    Length(usize, String),
    Space(usize, String),
    Add,
    Remove(usize),
    Enter,
    New,
    Duplicate,
    Delete,
    Close,
}

fn length(v: f64) -> String {
    properties::number(v, " mm")
}

fn parts_of(marks: &[LineMark]) -> Vec<(Kind, String, String)> {
    let pairs = marks.chunks(2).map(|pair| {
        let space = match pair.get(1) {
            Some(LineMark::Space(v)) => length(*v),
            _ => String::new(),
        };
        match pair[0] {
            LineMark::Dash(v) | LineMark::Space(v) => (Kind::Dash, length(v), space),
            LineMark::Dot => (Kind::Dot, String::new(), space),
        }
    });
    pairs.collect()
}

/// The same as a pattern that every project has, to start one from.
fn marks_of(dashes: Dashes) -> Vec<LineMark> {
    let marks = dashes.paper.iter().enumerate().map(|(i, v)| {
        let v = (f64::from(*v) * 100.0).round() / 100.0;
        match i % 2 {
            1 => LineMark::Space(v),
            _ if v < 0.5 => LineMark::Dot,
            _ => LineMark::Dash(v),
        }
    });
    marks.collect()
}

impl Draft {
    pub fn new(doc: &Document) -> Self {
        let mut draft = Self::default();
        draft.choose(doc, LinePattern::Dashed);
        draft
    }

    fn choose(&mut self, doc: &Document, pattern: LinePattern) {
        let all = doc.line_patterns();
        let Some((_, dashes)) = all.iter().find(|(p, _)| *p == pattern) else {
            return self.choose(doc, LinePattern::Dashed);
        };
        let marks = match self::own(pattern).map(|id| doc.line_pattern(id)) {
            Some(Ok(own)) => own.marks.clone(),
            _ => marks_of(*dashes),
        };
        *self = Self {
            chosen: Some(pattern),
            name: dashes.name.into(),
            parts: parts_of(&marks),
            problem: None,
        };
    }

    fn read(&self) -> Result<OwnLinePattern, String> {
        let length = |typed: &str| match properties::parse(DataType::Length, typed.trim()) {
            Some(Value::Length(v)) => Ok(v),
            _ => Err("Every dash and space needs a length, such as 3 mm.".to_string()),
        };
        let mut marks = vec![];
        for (kind, dash, space) in &self.parts {
            marks.push(match kind {
                Kind::Dash => LineMark::Dash(length(dash)?),
                Kind::Dot => LineMark::Dot,
            });
            marks.push(LineMark::Space(length(space)?));
        }
        Ok(OwnLinePattern {
            name: self.name.trim().into(),
            marks,
        })
    }

    #[cfg(test)]
    pub fn problem(&self) -> &str {
        self.problem.as_deref().unwrap_or_default()
    }
}

fn own(pattern: LinePattern) -> Option<ElementId> {
    match pattern {
        LinePattern::Own(id) => Some(id),
        _ => None,
    }
}

impl App {
    /// Keeps what is typed. Gives whether it could be.
    fn keep_line_pattern(&mut self) -> bool {
        let draft = &mut self.review.line_patterns;
        let Some(id) = draft.chosen.and_then(own) else {
            return true;
        };
        let Ok(now) = self.doc.line_pattern(id) else {
            return true;
        };
        let new = match draft.read() {
            Ok(new) => new,
            Err(problem) => {
                draft.problem = Some(problem);
                return false;
            }
        };
        if new == *now {
            draft.choose(&self.doc, LinePattern::Own(id));
            return true;
        }
        self.notice = None;
        self.change("Edit Line Pattern", |t| t.set_line_pattern(id, new));
        let problem = self.notice.take();
        let kept = problem.is_none();
        self.review.line_patterns.problem = problem;
        if kept {
            let draft = &mut self.review.line_patterns;
            draft.choose(&self.doc, LinePattern::Own(id));
        }
        kept
    }

    fn add_own_line_pattern(&mut self, like: &str, marks: Vec<LineMark>) {
        let all = self.doc.line_patterns();
        let taken = |n: &String| all.iter().any(|(_, d)| d.name.eq_ignore_ascii_case(n));
        let names = (2..).map(|n| format!("{like} {n}"));
        let mut names = std::iter::once(like.to_string()).chain(names);
        let name = names.find(|n| !taken(n)).unwrap_or_default();
        let mut made = None;
        self.change("New Line Pattern", |t| {
            made = Some(t.add_line_pattern(OwnLinePattern { name, marks })?);
            Ok(())
        });
        if let Some(id) = made {
            let draft = &mut self.review.line_patterns;
            draft.choose(&self.doc, LinePattern::Own(id));
        }
    }

    pub fn update_line_patterns(&mut self, message: Message) {
        let draft = &mut self.review.line_patterns;
        match message {
            Message::Help => {}
            Message::Named(name) => (draft.name, draft.problem) = (name, None),
            Message::Length(i, typed) => {
                draft.problem = None;
                if let Some(part) = draft.parts.get_mut(i) {
                    part.1 = typed;
                }
            }
            Message::Space(i, typed) => {
                draft.problem = None;
                if let Some(part) = draft.parts.get_mut(i) {
                    part.2 = typed;
                }
            }
            Message::Part(i, kind) => {
                if let Some(part) = draft.parts.get_mut(i) {
                    part.0 = kind;
                    if kind == Kind::Dash && part.1.is_empty() {
                        part.1 = length(3.0);
                    }
                }
                self.keep_line_pattern();
            }
            Message::Add => {
                draft.parts.push((Kind::Dash, length(3.0), length(1.5)));
                self.keep_line_pattern();
            }
            Message::Remove(i) => {
                if draft.parts.len() > 1 && i < draft.parts.len() {
                    draft.parts.remove(i);
                    self.keep_line_pattern();
                }
            }
            Message::Enter => drop(self.keep_line_pattern()),
            Message::Choose(pattern) => {
                if self.keep_line_pattern() {
                    self.review.line_patterns.choose(&self.doc, pattern);
                }
            }
            Message::New => {
                if self.keep_line_pattern() {
                    let marks = vec![LineMark::Dash(3.0), LineMark::Space(1.5)];
                    self.add_own_line_pattern("New Line Pattern", marks);
                }
            }
            Message::Duplicate => {
                if self.keep_line_pattern()
                    && let Ok(like) = self.review.line_patterns.read()
                {
                    self.add_own_line_pattern(&like.name, like.marks);
                }
            }
            Message::Delete => {
                if let Some(id) = draft.chosen.and_then(own) {
                    self.change("Delete Line Pattern", |t| t.delete(id));
                    self.review.line_patterns = Draft::new(&self.doc);
                }
            }
            Message::Close => {
                if self.keep_line_pattern() {
                    self.review.page = None;
                }
            }
        }
    }
}

/// Shows a pattern about twice as large as on paper.
struct Sample(Dashes);

impl<Message> canvas::Program<Message> for Sample {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        const PIXELS: f32 = 7.0;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let y = bounds.height / 2.0;
        let dashes: Vec<_> = self.0.paper.iter().map(|v| v * PIXELS).collect();
        let line = canvas::Stroke {
            line_dash: canvas::LineDash {
                segments: &dashes,
                offset: 0,
            },
            ..canvas::Stroke::default()
                .with_color(theme.palette().text)
                .with_width(2.0)
        };
        let path = canvas::Path::line(Point::new(0.0, y), Point::new(bounds.width, y));
        frame.stroke(&path, line);
        vec![frame.into_geometry()]
    }
}

fn sample<'a>(dashes: Dashes, height: f32) -> Element<'a, Message> {
    canvas(Sample(dashes)).width(Fill).height(height).into()
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let note = |said: &'static str| text(said).size(TEXT_SIZE).style(text::secondary);
    let all = doc.line_patterns();
    let shown = all.iter().find(|(p, _)| draft.chosen == Some(*p));
    let shown = shown.map_or(Dashes::SOLID, |(_, d)| *d);
    let list = all.iter().map(|(pattern, dashes)| {
        button(
            text(dashes.name)
                .size(TEXT_SIZE)
                .wrapping(text::Wrapping::None),
        )
        .padding([4, 8])
        .width(Fill)
        .style(crate::ribbon::flat(draft.chosen == Some(*pattern)))
        .on_press(Message::Choose(*pattern))
        .into()
    });
    let is_own = draft.chosen.and_then(own).is_some();
    let is_solid = draft.chosen == Some(LinePattern::Solid);
    let left = column![
        scrollable(column(list)).height(Fill).width(Fill),
        row![
            action("New", Some(Message::New)),
            action("Duplicate", (!is_solid).then_some(Message::Duplicate)),
            action("Delete", is_own.then_some(Message::Delete)),
        ]
        .spacing(6),
    ];
    let only = draft.parts.len() < 2;
    let parts = draft
        .parts
        .iter()
        .enumerate()
        .map(|(i, (kind, dash, space))| {
            let typed = |id: String, value: &str, change: fn(usize, String) -> Message| {
                text_input("", value)
                    .id(id)
                    .size(TEXT_SIZE)
                    .padding([3, 8])
                    .width(90)
                    .on_input(move |typed| change(i, typed))
                    .on_submit(Message::Enter)
            };
            let length: Element<'_, _> = match kind {
                Kind::Dash => typed(format!("Dash {}", i + 1), dash, Message::Length).into(),
                Kind::Dot => space::horizontal().width(90).into(),
            };
            row![
                pick_list([Kind::Dash, Kind::Dot], Some(*kind), move |k| {
                    Message::Part(i, k)
                })
                .text_size(TEXT_SIZE)
                .padding([3, 8])
                .width(80),
                length,
                text("then a space of").size(TEXT_SIZE),
                typed(format!("Space {}", i + 1), space, Message::Space),
                action("×", (!only).then_some(Message::Remove(i))),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
    let right: Element<'_, _> = match is_own {
        false => column![
            text(shown.name).size(13),
            sample(shown, 40.0),
            note("Every project has this one, as it is. Duplicate it to make one to change."),
        ]
        .spacing(10)
        .into(),
        true => column![
            text_input("Name", &draft.name)
                .id("Line Pattern Name")
                .size(13)
                .padding([4, 8])
                .on_input(Message::Named)
                .on_submit(Message::Enter),
            sample(shown, 40.0),
            scrollable(column(parts).spacing(6).width(Fill)).height(Fill),
            action(
                "Add a dash",
                (draft.parts.len() < MOST).then_some(Message::Add)
            ),
            match &draft.problem {
                Some(problem) => text(problem).size(TEXT_SIZE).style(text::danger),
                None => note("Lengths are on paper, and the pattern starts again at the end."),
            },
        ]
        .spacing(10)
        .into(),
    };
    column![
        dialog::title("Line Patterns", Some(Message::Close), Some(Message::Help)),
        row![
            left.spacing(8).width(230),
            rule::vertical(1),
            iced::widget::container(right).width(Fill),
        ]
        .spacing(14)
        .height(Fill),
        row![
            space().width(Fill),
            dialog::main("Done", Some(Message::Close))
        ],
    ]
    .spacing(12)
    .into()
}
