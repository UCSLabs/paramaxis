//! Writing on a view: what it says, how it is set out and what it points to.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::Draft;
use crate::model::{Record, Shape};
use crate::transaction::{Transaction, check_points, check_size};
use crate::{
    BuiltIn, Category, Document, ElementId, Error, ParameterId, Point2, Result, Side, TextAlign,
    Transform, Value,
};

/// How tall capitals are on paper, where a type does not say.
pub const NOTE_HEIGHT: f64 = 2.5;

const MOST_LETTERS: usize = 10_000;

/// Writing on a plan, or at a place across and up on an upright view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The middle of the height of its first line, at whichever end or middle
    /// of it the rest are lined up with.
    pub at: Point2,
    /// With each new line on one of its own.
    pub text: String,
    #[serde(default = "left")]
    pub align: TextAlign,
    /// How wide it can be before it is carried on to another line, in
    /// millimetres on paper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// What it points to, and the corner on the way there if it has one.
    /// Empty if it points to nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leader: Vec<Point2>,
    /// The same for what else it points to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Vec<Point2>>,
    /// Whether its leaders bend round their corners rather than turn at them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub curved: bool,
    /// Which line of it leaders on the left go to, and those on the right.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub meets: [Meets; 2],
    /// The parts of it that are bold and so on, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<crate::Stretch>,
    /// The lines of it that are in lists, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<crate::Listed>,
}

/// The line of a note that a leader goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Meets {
    #[default]
    First,
    /// Half way down all of them.
    Middle,
    Last,
}

impl Meets {
    pub const ALL: [Self; 3] = [Self::First, Self::Middle, Self::Last];
}

fn is_usual(meets: &[Meets; 2]) -> bool {
    *meets == [Meets::First; 2]
}

const MOST_LEADERS: usize = 50;

fn left() -> TextAlign {
    TextAlign::Left
}

impl Note {
    pub fn new(at: Point2, text: &str) -> Self {
        Self {
            at,
            text: text.into(),
            align: TextAlign::Left,
            width: None,
            leader: vec![],
            more: vec![],
            curved: false,
            meets: Default::default(),
            looks: vec![],
            lists: vec![],
        }
    }

    pub(crate) fn points(&self) -> Vec<Point2> {
        let leaders = self.leaders().flatten().copied();
        std::iter::once(self.at).chain(leaders).collect()
    }

    /// Everything that it points to, each with any corner on the way.
    pub fn leaders(&self) -> impl Iterator<Item = &Vec<Point2>> {
        let first = Some(&self.leader).filter(|l| !l.is_empty());
        first.into_iter().chain(&self.more)
    }

    pub fn set_leaders(&mut self, all: Vec<Vec<Point2>>) {
        let mut all = all.into_iter();
        self.leader = all.next().unwrap_or_default();
        self.more = all.collect();
    }

    pub(crate) fn transform(&mut self, by: &Transform) {
        self.at = by.apply(self.at);
        let leaders = self.more.iter_mut().chain([&mut self.leader]);
        leaders.flatten().for_each(|p| *p = by.apply(*p));
    }

    /// Points at what it did before it was moved.
    pub(crate) fn point_as(&mut self, was: &Self) {
        let leaders = [&mut self.leader].into_iter().chain(&mut self.more);
        for (to, from) in leaders.zip([&was.leader].into_iter().chain(&was.more)) {
            if let (Some(to), Some(from)) = (to.first_mut(), from.first()) {
                *to = *from;
            }
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        let text = &self.text;
        let odd = |c: char| c.is_control() && c != '\n';
        if text.is_empty() || text.trim() != text || text.contains(odd) {
            return Err(Error::InvalidName(text.clone()));
        }
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        if text.chars().count() > MOST_LETTERS {
            return invalid("the text is too long");
        }
        if self.leaders().any(|l| l.len() > 2) {
            return invalid("a leader has one corner at most");
        }
        let is_gap = |l: &Vec<Point2>| l.is_empty();
        if self.more.iter().any(is_gap) || (self.leader.is_empty() && !self.more.is_empty()) {
            return invalid("a leader points to nothing");
        }
        if self.more.len() >= MOST_LEADERS {
            return invalid("a note has too many leaders");
        }
        if let Some(width) = self.width {
            check_size(width, "the width of the text")?;
        }
        self.check_looks()?;
        check_points(&self.points())
    }
}

/// The view that a note is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteOn {
    Plan(ElementId),
    Side(Side),
}

/// A note as it looks on paper.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteShape {
    pub note: Note,
    /// How tall its capitals are, in millimetres on paper.
    pub height: f64,
}

impl Document {
    /// A note on a plan or on an upright view.
    pub fn note(&self, id: ElementId) -> Result<&Note> {
        match &self.instance(id)?.shape {
            Shape::Note(note) => Ok(&note.note),
            Shape::Drafting(drafting) => match &drafting.kind {
                Draft::Text(note) => Ok(note),
                _ => Err(wrong_kind(id, "text note")),
            },
            _ => Err(wrong_kind(id, "text note")),
        }
    }

    /// Every note there is, with the view it is on.
    pub fn notes(&self) -> Vec<(ElementId, NoteOn, &Note)> {
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Note(n) => Some((id, NoteOn::Plan(n.view), &n.note)),
            Shape::Drafting(d) => match (&d.kind, d.side, d.view) {
                (Draft::Text(note), Some(side), _) => Some((id, NoteOn::Side(side), note)),
                (Draft::Text(note), None, Some(view)) => Some((id, NoteOn::Plan(view), note)),
                _ => None,
            },
            _ => None,
        });
        all.collect()
    }

    /// How tall the capitals of a type of note are, in millimetres on paper.
    pub fn note_height(&self, type_id: ElementId) -> f64 {
        let kind = self.type_record(type_id).ok();
        match kind.and_then(|k| k.values.get(&BuiltIn::TextHeight.into())) {
            Some(Value::Length(height)) => *height,
            _ => NOTE_HEIGHT,
        }
    }

    pub(crate) fn note_shape(&self, note: &Note, type_id: ElementId) -> NoteShape {
        NoteShape {
            note: note.clone(),
            height: self.note_height(type_id),
        }
    }

    /// Values of a note, or of a type of them.
    pub(crate) fn note_value(&self, target: ElementId, parameter: BuiltIn) -> Option<Value> {
        if self.type_record(target).is_ok() {
            let height = || Value::Length(self.note_height(target));
            return (parameter == BuiltIn::TextHeight).then(height);
        }
        let note = self.note(target).ok()?;
        Some(match parameter {
            BuiltIn::Contents => Value::Text(note.text.clone()),
            BuiltIn::TextAlign => Value::Choice(note.align.name().into()),
            BuiltIn::TextWidth => Value::Length(note.width.unwrap_or_default()),
            _ => return None,
        })
    }
}

impl Transaction<'_> {
    pub fn create_note(&mut self, view: ElementId, note: Note) -> Result<ElementId> {
        self.view_kind(view)?;
        note.check()?;
        let view = self.whole_view(view);
        let shape = Shape::Note(crate::model::ViewNote { view, note });
        self.add_to(Category::TextNotes, shape)
    }

    pub fn set_note(&mut self, id: ElementId, note: Note) -> Result<()> {
        self.note(id)?;
        note.check()?;
        let mut instance = self.instance(id)?.clone();
        match &mut instance.shape {
            Shape::Note(old) => old.note = note,
            Shape::Drafting(old) => old.kind = Draft::Text(note),
            _ => return Err(wrong_kind(id, "text note")),
        }
        self.write(id, Some(Record::Instance(instance)));
        Ok(())
    }

    /// Changes one of the values that only notes have. Returns whether it was
    /// one of them.
    pub(crate) fn set_note_value(
        &mut self,
        target: ElementId,
        parameter: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        if self.type_record(target).is_ok() {
            let (BuiltIn::TextHeight, Value::Length(height)) = (parameter, value) else {
                return Ok(false);
            };
            check_size(*height, "the height of the text")?;
            let mut kind = self.type_record(target)?.clone();
            let height = ParameterId::BuiltIn(parameter);
            kind.values.insert(height, value.clone());
            self.write(target, Some(Record::Type(kind)));
            return Ok(true);
        }
        let mut note = self.note(target)?.clone();
        match (parameter, value) {
            (BuiltIn::Contents, Value::Text(v)) => drop(note.retype(v)),
            (BuiltIn::TextWidth, Value::Length(v)) => note.width = Some(*v).filter(|v| *v != 0.0),
            (BuiltIn::TextAlign, Value::Choice(v)) => {
                let found = TextAlign::ALL.into_iter().find(|a| a.name() == v);
                let unknown = || Error::InvalidValue(format!("there is no {v:?}"));
                note.align = found.ok_or_else(unknown)?;
            }
            _ => return Ok(false),
        }
        self.set_note(target, note)?;
        Ok(true)
    }

    /// Writing on upright views was centred before it could be lined up.
    pub(crate) fn centre_old_notes(&mut self) {
        let old = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Drafting(d) if matches!(d.kind, Draft::Text(_)) => Some((id, i.clone())),
            _ => None,
        });
        for (id, mut instance) in old.collect::<Vec<_>>() {
            if let Shape::Drafting(drafting) = &mut instance.shape
                && let Draft::Text(note) = &mut drafting.kind
            {
                note.align = TextAlign::Center;
            }
            self.write(id, Some(Record::Instance(instance)));
        }
    }
}
