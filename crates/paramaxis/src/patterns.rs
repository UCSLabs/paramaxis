//! The dialog for a project's own patterns, which materials are hatched with.

use std::fmt;

use iced::widget::{
    button, canvas, column, container, pick_list, row, rule, scrollable, text, text_input,
};
use iced::{Center, Element, Fill, Point, Rectangle, Renderer, Task, Theme, mouse};
use paramaxis_core::{
    DataType, Document, ElementId, Hatch, Pattern, Patterns, Point2, Sizes, Value, read_patterns,
    write_patterns,
};

use crate::app::{App, Message as AppMessage};
use crate::dialog::{action, main, title};
use crate::properties;
use crate::review::Page;

const TEXT_SIZE: f32 = 12.0;

/// The boxes that are typed in, which count once Enter is pressed or something
/// else is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Angle,
    Spacing,
    Across,
    Enlarge,
}

#[derive(Debug, Clone, Default)]
pub struct Draft {
    chosen: Option<ElementId>,
    typed: [String; 5],
    /// What was filled in, so that what is not typed stays exact.
    filled: [String; 5],
    problem: Option<String>,
    /// The dialog to go back to.
    from: Option<Page>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Choose(ElementId),
    Typed(Field, String),
    Enter,
    Real(bool),
    New,
    Duplicate,
    Delete,
    Load,
    /// Puts them all in a file, or only the chosen one.
    Save(bool),
    /// What was in a file, or why it could not be read.
    Loaded(Result<Option<String>, String>),
    Close,
}

/// What the sizes of a pattern are of.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Measured(bool);

impl fmt::Display for Measured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            true => "Real things",
            false => "Lines on paper",
        })
    }
}

/// The project's own patterns by name.
fn sorted(doc: &Document) -> Vec<(ElementId, String)> {
    let all = doc.hatches().into_iter();
    let own = all.filter_map(|(hatch, name)| match hatch {
        Hatch::Own(id) => Some((id, name)),
        _ => None,
    });
    own.collect()
}

/// A name that no pattern has yet.
fn free_name(doc: &Document, like: &str) -> String {
    let mut names = (2..).map(|n| format!("{like} {n}"));
    match doc.hatch_named(like) {
        None => like.into(),
        Some(_) => {
            let found = names.find(|n| doc.hatch_named(n).is_none());
            found.unwrap_or_default()
        }
    }
}

impl Draft {
    pub fn new(doc: &Document, chosen: Option<ElementId>, from: Option<Page>) -> Self {
        let mut draft = Self {
            from,
            ..Self::default()
        };
        let there = chosen.filter(|id| doc.pattern(*id).is_ok());
        draft.choose(doc, there.or_else(|| Some(sorted(doc).first()?.0)));
        draft
    }

    fn choose(&mut self, doc: &Document, id: Option<ElementId>) {
        let found = id.and_then(|id| doc.pattern(id).ok());
        self.chosen = id.filter(|_| found.is_some());
        let mut typed = <[String; 5]>::default();
        if let Some(pattern) = found {
            typed[Field::Name as usize].clone_from(&pattern.name);
            if let Some((angle, spacing, across)) = pattern.basics() {
                let length = |v| properties::number(v, " mm");
                typed[Field::Angle as usize] = properties::number(angle, "°");
                typed[Field::Spacing as usize] = length(spacing);
                typed[Field::Across as usize] = across.map(length).unwrap_or_default();
            }
            typed[Field::Enlarge as usize] = "1".into();
        }
        self.filled.clone_from(&typed);
        self.typed = typed;
    }

    #[cfg(test)]
    pub fn problem(&self) -> &str {
        self.problem.as_deref().unwrap_or_default()
    }

    /// A pattern with what has been typed.
    fn read(&self, now: &Pattern) -> Result<Pattern, String> {
        let typed = |field: Field| self.typed[field as usize].trim();
        let changed = |f: &Field| self.typed[*f as usize] != self.filled[*f as usize];
        let mut new = now.clone();
        if let Some((mut angle, mut spacing, mut across)) = now.basics() {
            let length = |field| match properties::parse(DataType::Length, typed(field)) {
                Some(Value::Length(v)) if v >= 0.05 => Ok(v),
                _ => Err("A spacing is 0.05 mm or more, such as 3 mm."),
            };
            if changed(&Field::Angle) {
                angle = match properties::parse(DataType::Angle, typed(Field::Angle)) {
                    Some(Value::Angle(v)) if v.is_finite() => v.to_degrees(),
                    _ => return Err("The angle has to be a number, such as 45°.".into()),
                };
            }
            if changed(&Field::Spacing) {
                spacing = length(Field::Spacing)?;
            }
            if changed(&Field::Across) {
                across = match typed(Field::Across).is_empty() {
                    true => None,
                    false => Some(length(Field::Across)?),
                };
            }
            new.families = Pattern::plain("", angle, spacing, across).families;
        } else if changed(&Field::Enlarge) {
            let by = typed(Field::Enlarge).parse::<f64>().ok();
            let by = by.filter(|v| (1.0e-4..=1.0e4).contains(v));
            new = new.scaled(by.ok_or("Enlarge by a number more than 0, such as 25.4.")?);
        }
        new.name = typed(Field::Name).into();
        Ok(new)
    }
}

impl App {
    pub fn open_patterns(&mut self, chosen: Option<ElementId>, from: Option<Page>) {
        self.review.patterns = Draft::new(&self.doc, chosen, from);
    }

    /// Keeps what is typed. Gives whether it could be.
    fn keep_pattern(&mut self, change: impl FnOnce(&mut Pattern)) -> bool {
        let draft = &mut self.review.patterns;
        draft.problem = None;
        let Some((id, now)) = draft
            .chosen
            .and_then(|id| Some((id, self.doc.pattern(id).ok()?)))
        else {
            return true;
        };
        let mut new = match draft.read(now) {
            Ok(new) => new,
            Err(problem) => {
                draft.problem = Some(problem);
                return false;
            }
        };
        change(&mut new);
        if new == *now {
            return true;
        }
        self.notice = None;
        self.change("Edit Pattern", |t| t.set_pattern(id, new));
        let problem = self.notice.take();
        let kept = problem.is_none();
        let draft = &mut self.review.patterns;
        draft.problem = problem;
        if kept {
            draft.choose(&self.doc, Some(id));
        }
        kept
    }

    fn add_own_pattern(&mut self, pattern: Pattern) {
        let name = free_name(&self.doc, &pattern.name);
        let mut made = None;
        self.change("New Pattern", |t| {
            made = Some(t.add_pattern(Pattern { name, ..pattern })?);
            Ok(())
        });
        if made.is_some() {
            self.review.patterns.choose(&self.doc, made);
        }
    }

    /// Adds what is in a file, but nothing that is there already.
    fn load_patterns(&mut self, text: &str) {
        let found = match read_patterns(text) {
            Ok(found) => found,
            Err(problem) => {
                self.review.patterns.problem = Some(format!("Not loaded: {problem}"));
                return;
            }
        };
        let there = sorted(&self.doc);
        let there = there
            .iter()
            .filter_map(|(id, _)| self.doc.pattern(*id).ok());
        let there: Vec<_> = there.cloned().collect();
        let total = found.len();
        let new: Vec<_> = found
            .into_iter()
            .filter(|p| !there.iter().any(|t| t.is_drawn_like(p)))
            .collect();
        let (known, mut made, mut bad) = (total - new.len(), vec![], 0);
        if !new.is_empty() {
            self.change("Load Patterns", |t| {
                for pattern in new {
                    let name = free_name(t, &pattern.name);
                    match t.add_pattern(Pattern { name, ..pattern }) {
                        Ok(id) => made.push(id),
                        Err(_) => bad += 1,
                    }
                }
                Ok(())
            });
        }
        if let Some(first) = made.first() {
            self.review.patterns.choose(&self.doc, Some(*first));
        }
        let mut said = format!("{} loaded.", made.len());
        if known > 0 {
            said += &format!(" {known} already here.");
        }
        if bad > 0 {
            said += &format!(" {bad} left out, as their lines have no spacing.");
        }
        self.review.patterns.problem = Some(said);
    }

    /// A name for a file, and what is to be in it.
    pub fn patterns_to_save(&self, all: bool) -> Option<(String, String)> {
        let chosen = self.review.patterns.chosen;
        let ids = sorted(&self.doc).into_iter().map(|(id, _)| id);
        let ids = ids.filter(|id| all || Some(*id) == chosen);
        let found: Vec<_> = ids.filter_map(|id| self.doc.pattern(id).ok()).collect();
        let name = match all {
            true => "Patterns".into(),
            false => crate::walk::plain(&found.first()?.name),
        };
        (!found.is_empty()).then(|| (name, write_patterns(found)))
    }

    pub fn update_patterns(&mut self, message: Message) -> Task<AppMessage> {
        match message {
            Message::Help => {}
            Message::Typed(field, typed) => {
                self.review.patterns.problem = None;
                self.review.patterns.typed[field as usize] = typed;
            }
            Message::Choose(id) => {
                if self.keep_pattern(|_| {}) {
                    self.review.patterns.choose(&self.doc, Some(id));
                }
            }
            Message::Enter => {
                self.keep_pattern(|_| {});
            }
            Message::Real(is_real) => {
                self.keep_pattern(|p| p.is_real = is_real);
            }
            Message::New => {
                if self.keep_pattern(|_| {}) {
                    self.add_own_pattern(Pattern::plain("New Pattern", 45.0, 3.0, None));
                }
            }
            Message::Duplicate => {
                let chosen = self.review.patterns.chosen;
                if self.keep_pattern(|_| {})
                    && let Some(like) = chosen.and_then(|id| self.doc.pattern(id).ok())
                {
                    self.add_own_pattern(like.clone());
                }
            }
            Message::Delete => {
                if let Some(id) = self.review.patterns.chosen {
                    self.change("Delete Pattern", |t| t.delete(id));
                    let next = sorted(&self.doc).first().map(|(id, _)| *id);
                    self.review.patterns.problem = None;
                    self.review.patterns.choose(&self.doc, next);
                }
            }
            Message::Load => {
                if !self.keep_pattern(|_| {}) {
                    return Task::none();
                }
                let dialog = rfd::AsyncFileDialog::new().add_filter("Patterns", &["pat"]);
                let read = async move {
                    let Some(file) = dialog.pick_file().await else {
                        return Ok(None);
                    };
                    let text = std::fs::read(file.path()).map_err(|e| e.to_string())?;
                    Ok(Some(String::from_utf8_lossy(&text).into_owned()))
                };
                return Task::perform(read, |r| {
                    AppMessage::Review(crate::review::Message::Patterns(Message::Loaded(r)))
                });
            }
            Message::Save(all) => {
                if self.keep_pattern(|_| {})
                    && let Some((name, text)) = self.patterns_to_save(all)
                {
                    let bytes = text.into_bytes();
                    return crate::sheet::save(name, "Patterns", "pat", bytes)
                        .map(AppMessage::Exported);
                }
            }
            Message::Loaded(Ok(None)) => {}
            Message::Loaded(Ok(Some(text))) => self.load_patterns(&text),
            Message::Loaded(Err(problem)) => {
                self.review.patterns.problem = Some(format!("Not loaded: {problem}"));
            }
            Message::Close => {
                if self.keep_pattern(|_| {}) {
                    match self.review.patterns.from {
                        Some(page) => self.open_review(page),
                        None => self.review.page = None,
                    }
                }
            }
        }
        Task::none()
    }
}

/// Shows a pattern about as large as it is on paper, at 1:50 if it is of real
/// things.
pub struct Sample {
    pub patterns: Patterns,
    pub hatch: Hatch,
}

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
        const PIXELS: f64 = 4.0;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let (w, h) = (f64::from(bounds.width), f64::from(bounds.height));
        let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        let outline = corners.map(|(x, y)| Point2::new(x, y));
        let ink = theme.palette().text;
        let line = |width| canvas::Stroke::default().with_color(ink).with_width(width);
        let at = |p: Point2| Point::new(p.x as f32, (h - p.y) as f32);
        let sizes = Sizes {
            paper: PIXELS,
            real: PIXELS / 50.0,
        };
        // Closer than this is only grey.
        if self.patterns.closest(self.hatch, sizes) >= 1.5 {
            let path = canvas::Path::new(|path| {
                for [a, b] in self.patterns.lines(self.hatch, &[&outline], sizes) {
                    path.move_to(at(a));
                    path.line_to(at(b));
                }
            });
            frame.stroke(&path, line(0.6));
        }
        frame.stroke_rectangle(Point::ORIGIN, bounds.size(), line(1.0));
        vec![frame.into_geometry()]
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary).width(90);
    let note = |said: &'static str| text(said).size(TEXT_SIZE).style(text::secondary);
    let own = sorted(doc);
    let any = !own.is_empty();
    let list: Element<_> = match own.is_empty() {
        true => note("The project has none of its own yet.").into(),
        false => column(own.into_iter().map(|(id, name)| {
            button(text(name).size(TEXT_SIZE).wrapping(text::Wrapping::None))
                .padding([4, 8])
                .width(Fill)
                .style(crate::ribbon::flat(draft.chosen == Some(id)))
                .on_press(Message::Choose(id))
                .into()
        }))
        .into(),
    };
    let left = column![
        scrollable(list).height(Fill).width(Fill),
        row![
            action("New", Some(Message::New)),
            action("Duplicate", draft.chosen.map(|_| Message::Duplicate)),
            action("Delete", draft.chosen.map(|_| Message::Delete)),
        ]
        .spacing(6),
        action("Load a pattern file…", Some(Message::Load)),
        row![
            action("Save this…", draft.chosen.map(|_| Message::Save(false))),
            action("Save all…", any.then_some(Message::Save(true))),
        ]
        .spacing(6),
    ];
    let field = |id: &'static str, field: Field| {
        text_input("", &draft.typed[field as usize])
            .id(id)
            .size(TEXT_SIZE)
            .padding([4, 8])
            .on_input(move |typed| Message::Typed(field, typed))
            .on_submit(Message::Enter)
    };
    let chosen = draft.chosen;
    let chosen = chosen.and_then(|id| Some((id, doc.pattern(id).ok()?)));
    let right: Element<_> = match chosen {
        None => note("Add a pattern, or load a file of them.").into(),
        Some((id, pattern)) => {
            let line =
                |label, field: Element<'a, Message>| row![faint(label), field].align_y(Center);
            let short = |id, of| field(id, of).width(110).into();
            let sizes = match pattern.basics() {
                Some(_) => column![
                    line("Angle", short("Pattern Angle", Field::Angle)),
                    line("Spacing", short("Pattern Spacing", Field::Spacing)),
                    row![
                        line("Across", short("Pattern Across", Field::Across)),
                        note("Leave empty for lines one way only."),
                    ]
                    .spacing(10)
                    .align_y(Center),
                ],
                None => column![
                    row![
                        line("Enlarge by", short("Pattern Enlarge", Field::Enlarge)),
                        note("25.4 if its file was in inches."),
                    ]
                    .spacing(10)
                    .align_y(Center),
                ],
            };
            let uses = doc.uses_of_pattern(id);
            let names = uses.iter().filter_map(|m| doc.name(*m).ok());
            let used = match uses.is_empty() {
                true => "No material is hatched with it yet.".into(),
                false => names.collect::<Vec<_>>().join(", "),
            };
            let sample = Sample {
                patterns: doc.patterns(),
                hatch: Hatch::Own(id),
            };
            column![
                line("Name", field("Pattern Name", Field::Name).into()),
                sizes.spacing(10),
                row![
                    line(
                        "Sizes are of",
                        pick_list(
                            [false, true].map(Measured),
                            Some(Measured(pattern.is_real)),
                            |m| Message::Real(m.0)
                        )
                        .text_size(TEXT_SIZE)
                        .padding([4, 8])
                        .width(140)
                        .into()
                    ),
                    note(match pattern.is_real {
                        true => "Shown here at 1:50.",
                        false => "The same at every scale.",
                    }),
                ]
                .spacing(10)
                .align_y(Center),
                canvas(sample).width(Fill).height(120),
                rule::horizontal(1),
                text("Used by").size(TEXT_SIZE),
                scrollable(
                    text(used)
                        .size(TEXT_SIZE)
                        .style(text::secondary)
                        .width(Fill)
                )
                .height(Fill),
            ]
            .spacing(10)
            .into()
        }
    };
    let said = draft.problem.as_ref();
    column![
        title("Patterns", Some(Message::Close), Some(Message::Help)),
        row![
            left.spacing(8).width(220),
            rule::vertical(1),
            container(right).width(Fill).height(Fill),
        ]
        .spacing(14)
        .height(Fill),
        row![
            text(said.map_or("", String::as_str))
                .size(TEXT_SIZE)
                .width(Fill),
            main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ]
    .spacing(12)
    .into()
}
