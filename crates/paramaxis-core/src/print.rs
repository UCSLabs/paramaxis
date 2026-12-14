//! What to print and how, kept in the project to do it again.

use serde::{Deserialize, Serialize};

use crate::{Document, ElementId, PaperSize, Placed, Point2};

/// Something that can be printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Printed {
    Sheet(ElementId),
    /// A view by itself, on no sheet.
    View(Placed),
}

/// Sheets and views that are printed together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrintSet {
    pub name: String,
    /// Some may have been deleted since. See [`Document::printable`].
    pub of: Vec<Printed>,
}

/// Which way up the paper is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Turned {
    /// Whichever is nearer the shape of the drawing.
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Inks {
    #[default]
    Colour,
    Greys,
    /// Lines and writing are black, and the rest as it is.
    BlackLines,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PrintSetup {
    /// `None` is as large as what is printed.
    pub paper: Option<PaperSize>,
    pub turned: Turned,
    /// How far the bottom left corner of the drawing is from that of the
    /// paper, in millimetres. `None` is in the middle.
    pub corner: Option<Point2>,
    /// How large, in hundredths. `None` is as large as fits on the paper.
    pub zoom: Option<u32>,
    pub inks: Inks,
}

impl Default for PrintSetup {
    fn default() -> Self {
        Self {
            paper: None,
            turned: Turned::Auto,
            corner: None,
            zoom: Some(100),
            inks: Inks::Colour,
        }
    }
}

impl PrintSetup {
    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        if self.zoom.is_some_and(|z| !(1..=1000).contains(&z)) {
            return Some("drawings are printed at 1 to 1000 percent");
        }
        let far = |v: f64| !(-5000.0..=5000.0).contains(&v);
        if self.corner.is_some_and(|c| far(c.x) || far(c.y)) {
            return Some("drawings are printed within 5000 mm of the corner");
        }
        None
    }
}

/// A setup by its name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedSetup {
    pub name: String,
    pub setup: PrintSetup,
}

pub(crate) fn problem_of(sets: &[PrintSet], setups: &[NamedSetup]) -> Option<&'static str> {
    let wrong = |mut names: Vec<&str>| {
        names.sort_unstable();
        names.iter().any(|n| n.trim().is_empty()) || names.windows(2).any(|w| w[0] == w[1])
    };
    if wrong(sets.iter().map(|s| &*s.name).collect()) {
        return Some("sets to print need a name each");
    }
    if wrong(setups.iter().map(|s| &*s.name).collect()) {
        return Some("print setups need a name each");
    }
    setups.iter().find_map(|s| s.setup.problem())
}

impl Document {
    /// Every sheet, then every view, in the order that they are listed.
    pub fn printable(&self) -> Vec<Printed> {
        let sheets = self.sheets().into_iter().map(Printed::Sheet);
        let plans = self.views().into_iter().map(|(id, _)| Placed::Plan(id));
        let views = plans
            .chain(crate::Facing::ALL.map(Placed::Elevation))
            .chain(self.sections().into_iter().map(Placed::Section))
            .chain([Placed::Model])
            .chain(self.named_views().into_iter().map(Placed::Saved))
            .chain(self.schedules().into_iter().map(Placed::Schedule));
        sheets.chain(views.map(Printed::View)).collect()
    }
}
