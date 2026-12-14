//! How wide lines are on paper, and which parts of them are drawn. A project
//! can change the widths, and add patterns of its own.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::Record;
use crate::transaction::{Transaction, check_name};
use crate::{CategoryKind, Document, ElementId, Error, Graphics, Result};

/// How wide each pen draws on paper, in millimetres, until that is changed.
pub const PENS: [f64; 16] = [
    0.09, 0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0,
];

/// More scales than this would be more than anyone could look after.
const MOST_SCALES: usize = 20;

/// How long a dot is, in millimetres on paper.
const DOT: f64 = 0.3;

/// How wide pens draw on paper, in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineWeights {
    /// For the model, by the smallest scale that each is for: 100 is for 1:100
    /// and whatever is larger, as far as the next. The last is for the rest too.
    pub model: BTreeMap<u32, [f64; 16]>,
    /// For what is written on drawings, at every scale.
    pub annotation: [f64; 16],
    /// For 3D views, which have no scale.
    #[serde(default = "usual")]
    pub perspective: [f64; 16],
}

fn usual() -> [f64; 16] {
    PENS
}

impl Default for LineWeights {
    fn default() -> Self {
        Self {
            model: [(100, PENS)].into(),
            annotation: PENS,
            perspective: PENS,
        }
    }
}

impl LineWeights {
    /// What draws the model at a scale.
    pub fn at(&self, scale: u32) -> &[f64; 16] {
        let found = self.model.range(scale..).next();
        let found = found.or_else(|| self.model.last_key_value());
        found.map_or(&PENS, |(_, pens)| pens)
    }

    /// The thinnest and thickest that a pen draws, at any scale.
    pub fn range(&self, pen: u8, kind: CategoryKind) -> Option<(f64, f64)> {
        let i = usize::from(pen).checked_sub(1)?;
        if kind == CategoryKind::Annotation {
            return self.annotation.get(i).map(|w| (*w, *w));
        }
        let widths = self.model.values().filter_map(|pens| pens.get(i).copied());
        widths.fold(None, |range: Option<(f64, f64)>, w| {
            let (low, high) = range.unwrap_or((w, w));
            Some((low.min(w), high.max(w)))
        })
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let others = [&self.annotation, &self.perspective];
        let mut widths = self.model.values().chain(others).flatten();
        if !widths.all(|w| (0.01..=50.0).contains(w)) {
            return Some("a line is between 0.01 and 50 mm thick");
        }
        if !(1..=MOST_SCALES).contains(&self.model.len()) {
            return Some("there can be thicknesses for 1 to 20 scales");
        }
        let scales_fit = self.model.keys().all(|s| (1..=100_000).contains(s));
        (!scales_fit).then_some("that scale is out of range")
    }
}

/// Which parts of a line are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LinePattern {
    #[default]
    Solid,
    Dashed,
    LongDashed,
    Dotted,
    /// Long dashes with a dot between them.
    Centre,
    /// One of the project's own.
    Own(ElementId),
}

impl LinePattern {
    /// Those that every project has.
    pub const ALL: [Self; 5] = [
        Self::Solid,
        Self::Dashed,
        Self::LongDashed,
        Self::Dotted,
        Self::Centre,
    ];

    /// What it is, unless it is one of a project's own.
    fn usual(self) -> Option<Dashes> {
        Some(match self {
            Self::Solid => Dashes::SOLID,
            Self::Dashed => Dashes::DASHED,
            Self::LongDashed => Dashes::LONG,
            Self::Dotted => Dashes::DOTTED,
            Self::Centre => Dashes::CENTRE,
            Self::Own(_) => return None,
        })
    }

    /// Numbers that stand for it, or for none, each small enough for an `f32`.
    pub fn code(pattern: Option<Self>) -> [f32; 2] {
        match pattern {
            None => [0.0, 1.0],
            Some(Self::Own(id)) => [
                (id.number() % CODES) as f32,
                (id.number() / CODES) as f32 + 2.0,
            ],
            Some(usual) => {
                let at = Self::ALL.iter().position(|p| *p == usual);
                [at.map_or(0.0, |i| i as f32 + 1.0), 1.0]
            }
        }
    }

    pub fn from_code([low, high]: [f32; 2]) -> Option<Self> {
        match (high as u64).checked_sub(2) {
            Some(high) => Some(Self::Own(ElementId(high * CODES + low as u64))),
            None => Self::ALL.get((low as usize).checked_sub(1)?).copied(),
        }
    }
}

fn usual_patterns() -> impl Iterator<Item = (LinePattern, Dashes)> {
    let all = LinePattern::ALL.into_iter();
    all.filter_map(|p| Some((p, p.usual()?)))
}

const CODES: u64 = 1 << 20;

/// A line pattern worked out, ready to be drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dashes {
    pub name: &'static str,
    /// Dashes and the gaps after them, in millimetres on paper.
    pub paper: &'static [f32],
    /// The same in pixels, where lines are as wide however near they are.
    pub screen: &'static [f32],
}

impl Dashes {
    pub const SOLID: Self = Self {
        name: "Solid",
        paper: &[],
        screen: &[],
    };
    pub const DASHED: Self = Self {
        name: "Dashed",
        paper: &[2.1, 1.05],
        screen: &[5.0, 4.0],
    };
    pub const LONG: Self = Self {
        name: "Long dashes",
        paper: &[6.0, 1.5],
        screen: &[14.0, 5.0],
    };
    pub const DOTTED: Self = Self {
        name: "Dotted",
        paper: &[0.3, 0.9],
        screen: &[1.5, 3.5],
    };
    pub const CENTRE: Self = Self {
        name: "Dash and dot",
        paper: &[6.0, 1.2, 0.3, 1.2],
        screen: &[14.0, 4.0, 2.0, 4.0],
    };

    pub fn is_solid(&self) -> bool {
        self.paper.is_empty()
    }
}

/// Part of a line pattern, with its length in millimetres on paper.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LineMark {
    Dash(f64),
    Dot,
    Space(f64),
}

/// A pattern of a project's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnLinePattern {
    pub name: String,
    /// Drawn one after another, and then again from the start.
    pub marks: Vec<LineMark>,
}

impl OwnLinePattern {
    pub(crate) fn check(&self) -> Result<()> {
        let wrong = |why: &str| Err(Error::InvalidValue(why.into()));
        check_name(&self.name)?;
        if !(2..=32).contains(&self.marks.len()) || !self.marks.len().is_multiple_of(2) {
            return wrong("a line pattern is dashes or dots with a space after each, up to 16");
        }
        for (i, mark) in self.marks.iter().enumerate() {
            if matches!(mark, LineMark::Space(_)) != (i % 2 == 1) {
                return wrong("dashes and dots take turns with spaces, and a space comes last");
            }
            if let LineMark::Dash(v) | LineMark::Space(v) = mark
                && !(0.1..=500.0).contains(v)
            {
                return wrong("a dash or a space is between 0.1 and 500 mm long");
            }
        }
        Ok(())
    }

    /// These stay in memory once worked out, so that lines can be copied freely.
    /// A project has few, and they change seldom.
    pub fn dashes(&self) -> Dashes {
        static KNOWN: Mutex<Vec<Dashes>> = Mutex::new(vec![]);
        let length = |mark: &LineMark| match mark {
            LineMark::Dash(v) | LineMark::Space(v) => *v as f32,
            LineMark::Dot => DOT as f32,
        };
        let paper: Vec<f32> = self.marks.iter().map(length).collect();
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let same = |d: &&Dashes| d.name == self.name && d.paper == paper;
        if let Some(found) = known.iter().find(same) {
            return *found;
        }
        let screen: Vec<f32> = paper.iter().map(|v| (v * 2.4).max(1.5)).collect();
        let made = Dashes {
            name: self.name.clone().leak(),
            paper: paper.leak(),
            screen: screen.leak(),
        };
        known.push(made);
        made
    }
}

/// How wide lines are at one scale, and what their patterns are.
#[derive(Debug, Clone, PartialEq)]
pub struct Pens {
    scale: u32,
    model: [f64; 16],
    annotation: [f64; 16],
    own: BTreeMap<ElementId, Dashes>,
}

impl Default for Pens {
    fn default() -> Self {
        Self {
            scale: 100,
            model: PENS,
            annotation: PENS,
            own: BTreeMap::new(),
        }
    }
}

impl Pens {
    /// The scale that they are for, as one to so many.
    pub fn scale(&self) -> u32 {
        self.scale
    }

    /// How wide something is drawn on paper, if that is not as usual.
    pub fn width(&self, graphics: &Graphics, kind: CategoryKind, is_cut: bool) -> Option<f64> {
        let pen = match is_cut {
            true => graphics.cut_weight,
            false => graphics.weight,
        };
        let pens = match kind {
            CategoryKind::Annotation => &self.annotation,
            _ => &self.model,
        };
        pens.get(usize::from(pen?).checked_sub(1)?).copied()
    }

    /// Every pattern there is.
    pub fn patterns(&self) -> Vec<(LinePattern, Dashes)> {
        let own = self.own.iter().map(|(id, d)| (LinePattern::Own(*id), *d));
        usual_patterns().chain(own).collect()
    }

    pub fn dashes(&self, pattern: LinePattern) -> Dashes {
        let own = || match pattern {
            LinePattern::Own(id) => self.own.get(&id).copied(),
            _ => None,
        };
        pattern.usual().or_else(own).unwrap_or(Dashes::SOLID)
    }
}

impl Document {
    pub fn line_weights(&self) -> LineWeights {
        self.project().weights.unwrap_or_default()
    }

    fn own_line_patterns(&self) -> impl Iterator<Item = (ElementId, &OwnLinePattern)> {
        self.others().filter_map(|(id, r)| match r {
            Record::LinePattern(pattern) => Some((id, pattern)),
            _ => None,
        })
    }

    /// What lines are drawn with at a scale.
    pub fn pens(&self, scale: u32) -> Pens {
        let weights = self.line_weights();
        Pens {
            scale,
            model: *weights.at(scale),
            annotation: weights.annotation,
            own: self
                .own_line_patterns()
                .map(|(id, p)| (id, p.dashes()))
                .collect(),
        }
    }

    /// The same for a 3D view on the screen, which shows no scale.
    pub fn perspective_pens(&self) -> Pens {
        Pens {
            model: self.line_weights().perspective,
            ..self.pens(100)
        }
    }

    pub fn line_pattern(&self, id: ElementId) -> Result<&OwnLinePattern> {
        match self.record(id)? {
            Record::LinePattern(pattern) => Ok(pattern),
            _ => Err(wrong_kind(id, "line pattern")),
        }
    }

    /// Every pattern there is, those of every project first.
    pub fn line_patterns(&self) -> Vec<(LinePattern, Dashes)> {
        let mut own: Vec<_> = self
            .own_line_patterns()
            .map(|(id, p)| (LinePattern::Own(id), p.dashes()))
            .collect();
        own.sort_by_key(|(_, d)| d.name.to_lowercase());
        usual_patterns().chain(own).collect()
    }

    pub(crate) fn check_graphics(&self, graphics: &Graphics) -> Result<()> {
        let mut pens = [graphics.weight, graphics.cut_weight].into_iter().flatten();
        if !pens.all(|p| (1..=PENS.len()).contains(&p.into())) {
            return Err(Error::InvalidValue("there are 16 pens, from 1".into()));
        }
        match graphics.pattern {
            Some(LinePattern::Own(id)) => self.line_pattern(id).map(|_| ()),
            _ => Ok(()),
        }
    }
}

impl Graphics {
    /// Stops using a pattern that has gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        if matches!(self.pattern, Some(LinePattern::Own(id)) if gone(id)) {
            self.pattern = None;
        }
    }
}

impl Transaction<'_> {
    pub fn set_line_weights(&mut self, weights: LineWeights) -> Result<()> {
        let mut project = self.project();
        project.weights = Some(weights).filter(|w| *w != LineWeights::default());
        self.set_project(project)
    }

    pub fn add_line_pattern(&mut self, pattern: OwnLinePattern) -> Result<ElementId> {
        self.check_line_pattern(&pattern, None)?;
        Ok(self.add(Record::LinePattern(pattern)))
    }

    pub fn set_line_pattern(&mut self, id: ElementId, pattern: OwnLinePattern) -> Result<()> {
        self.line_pattern(id)?;
        self.check_line_pattern(&pattern, Some(id))?;
        self.write(id, Some(Record::LinePattern(pattern)));
        Ok(())
    }

    fn check_line_pattern(&self, new: &OwnLinePattern, except: Option<ElementId>) -> Result<()> {
        new.check()?;
        let mut usual = LinePattern::ALL.iter().filter_map(|p| p.usual());
        if usual.any(|d| d.name.eq_ignore_ascii_case(&new.name)) {
            return Err(Error::DuplicateName(new.name.clone()));
        }
        self.check_unique(&new.name, except, |r| matches!(r, Record::LinePattern(_)))
    }
}
