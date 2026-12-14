//! Grids to line views up with, in the same place on every sheet that has one.

use serde::{Deserialize, Serialize};

use crate::transaction::{Transaction, check_name, check_points};
use crate::{Document, Error, Point2, Result, Sheet};

/// Squares on a sheet, seen while working on it and never printed. In
/// millimetres from its bottom left corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuideGrid {
    pub name: String,
    pub spacing: f64,
    pub low: Point2,
    pub high: Point2,
}

impl GuideGrid {
    /// Where its upright lines are, from left to right.
    pub fn across(&self) -> impl Iterator<Item = f64> + use<> {
        self.steps(self.low.x, self.high.x)
    }

    /// Where its level lines are, from the bottom up.
    pub fn up(&self) -> impl Iterator<Item = f64> + use<> {
        self.steps(self.low.y, self.high.y)
    }

    fn steps(&self, from: f64, to: f64) -> impl Iterator<Item = f64> + use<> {
        let spacing = self.spacing;
        let count = ((to - from) / spacing + 1e-6).floor() as u32;
        (0..=count).map(move |i| from + spacing * f64::from(i))
    }

    fn check(&self) -> Result<()> {
        check_name(&self.name)?;
        check_points(&[self.low, self.high])?;
        let (wide, high) = (self.high.x - self.low.x, self.high.y - self.low.y);
        if !(self.spacing >= 2.0 && self.spacing <= 1000.0) {
            return Err(Error::InvalidValue(
                "the lines of a guide grid are from 2 to 1000 mm apart".into(),
            ));
        }
        let longest = wide.max(high);
        if !(wide.min(high) >= self.spacing && longest <= 10_000.0) {
            return Err(Error::InvalidValue(
                "a guide grid needs room for at least one square".into(),
            ));
        }
        Ok(())
    }
}

pub(crate) fn check_guides(all: &[GuideGrid]) -> Result<()> {
    for (i, guide) in all.iter().enumerate() {
        guide.check()?;
        if all[..i].iter().any(|g| g.name == guide.name) {
            return Err(Error::DuplicateName(guide.name.clone()));
        }
    }
    Ok(())
}

impl Document {
    /// The guide grid that a sheet has, if any.
    pub fn guide_of(&self, sheet: &Sheet) -> Option<GuideGrid> {
        let name = sheet.guide.as_ref()?;
        let mut all = self.project().guides.into_iter();
        all.find(|g| g.name == *name)
    }
}

impl Transaction<'_> {
    /// Adds a guide grid for sheets to have.
    pub fn create_guide(&mut self, guide: GuideGrid) -> Result<()> {
        let mut project = self.project();
        project.guides.push(guide);
        self.set_project(project)
    }

    /// Changes the one with a name on every sheet that has it. `None` takes it
    /// off them and away.
    pub fn set_guide(&mut self, name: &str, guide: Option<GuideGrid>) -> Result<()> {
        let mut project = self.project();
        let Some(i) = project.guides.iter().position(|g| g.name == name) else {
            return Err(Error::InvalidValue(format!(
                "there is no guide grid called {name}"
            )));
        };
        let new = guide.as_ref().map(|g| g.name.clone());
        project.guides.splice(i..=i, guide);
        self.set_project(project)?;
        for id in self.sheets() {
            let sheet = self.sheet(id)?;
            if sheet.guide.as_deref() == Some(name) && sheet.guide != new {
                let sheet = Sheet {
                    guide: new.clone(),
                    ..sheet.clone()
                };
                self.set_sheet(id, sheet)?;
            }
        }
        Ok(())
    }
}
