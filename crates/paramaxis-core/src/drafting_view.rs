//! Drafting views: blank ones for details that are drawn and not built. Each is
//! kept as a section that cuts nothing, so that all that can be drawn on those
//! can be drawn on it.

use crate::model::{Section, Shape};
use crate::{Category, Document, ElementId, Line2, Point2, Result, Side, Transaction};

/// Its line and how far it sees only say that places on it are across and up.
const LINE: f64 = 1000.0;

impl Document {
    /// Whether something is a view that shows nothing but what is drawn on it,
    /// as legends are too.
    pub fn is_drafting_view(&self, id: ElementId) -> bool {
        self.section(id).is_ok_and(|s| s.blank)
    }

    /// Every drafting view that is not a legend, in order of creation.
    pub fn drafting_views(&self) -> Vec<ElementId> {
        let mut all = self.sections();
        all.retain(|id| self.is_drafting_view(*id) && !self.is_legend(*id));
        all
    }
}

impl Transaction<'_> {
    /// Adds a blank view, to draw on at a scale. Without a name it is numbered.
    pub fn create_drafting_view(&mut self, name: Option<&str>, scale: u32) -> Result<ElementId> {
        self.create_blank(name, scale, false)
    }

    pub(crate) fn create_blank(
        &mut self,
        name: Option<&str>,
        scale: u32,
        legend: bool,
    ) -> Result<ElementId> {
        let section = Section {
            name: name.unwrap_or_default().trim().into(),
            line: Line2::new(Point2::new(0.0, 0.0), Point2::new(LINE, 0.0)),
            depth: LINE,
            jogs: vec![],
            of: None,
            mark: None,
            level: None,
            blank: true,
            legend,
            is_copy: false,
        };
        let mut shape = Shape::Section(section);
        if name.is_none() {
            let called = if legend { "Legend" } else { "Drafting" };
            let taken = self.sections();
            let taken = |n: &String| taken.iter().any(|id| self.name(*id) == Ok(n));
            let mut names = (1..).map(|n| format!("{called} {n}"));
            let name = names.find(|n| !taken(n));
            shape.set_name(&name.expect("there is always another number"));
        }
        let id = self.add_named(Category::Sections, shape)?;
        self.set_side_scale(Side::Section(id), scale)?;
        Ok(id)
    }
}
