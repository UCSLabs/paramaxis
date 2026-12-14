//! Copying drafting views, legends and schedules whole, within a project or
//! from another.

use std::collections::BTreeSet;

use crate::adopt::Found;
use crate::model::{Record, Shape};
use crate::{Document, ElementId, Error, PasteOn, Result, Side, Transaction};

impl Document {
    /// Whether something can be copied whole, with all that is on it.
    pub fn is_copied_whole(&self, view: ElementId) -> bool {
        self.is_drafting_view(view) || self.schedule(view).is_ok()
    }

    /// The drafting views, legends and schedules, in that order.
    pub fn copied_whole(&self) -> Vec<ElementId> {
        let mut all = self.drafting_views();
        all.extend(self.legends());
        all.extend(self.schedules());
        all
    }

    /// All that is drawn on one view.
    fn all_drawn_on(&self, side: Side) -> BTreeSet<ElementId> {
        let all = self
            .instances()
            .filter(|(_, i)| matches!(&i.shape, Shape::Drafting(d) if d.side == Some(side)));
        all.map(|(id, _)| id).collect()
    }
}

impl Transaction<'_> {
    /// Copies a drafting view or a legend with all that is drawn on it, or a
    /// schedule, under the next free name.
    pub fn duplicate_whole(&mut self, view: ElementId) -> Result<ElementId> {
        let source = (**self).clone();
        self.copy_whole(&source, view, false)
    }

    /// Brings drafting views, legends and schedules in from another project,
    /// with the types and the rest that they need. Where this one has a type of
    /// the same name, that does instead.
    pub fn bring_views(
        &mut self,
        source: &Document,
        views: &[ElementId],
    ) -> Result<Vec<ElementId>> {
        let copies = views.iter().map(|v| self.copy_whole(source, *v, true));
        copies.collect()
    }

    fn copy_whole(
        &mut self,
        source: &Document,
        view: ElementId,
        foreign: bool,
    ) -> Result<ElementId> {
        if let Ok(schedule) = source.schedule(view) {
            let mut record = Record::Schedule(schedule.clone());
            if foreign {
                if let Record::Schedule(s) = &mut record {
                    s.phase = None;
                }
                let mut found = Found::default();
                record = self.brought_over(source, &record, &mut found)?;
                self.add_formulas(&found)?;
            }
            let Record::Schedule(mut schedule) = record else {
                unreachable!("it was one before");
            };
            schedule.name = self.free_name(&schedule.name, &self.schedules());
            return self.create_schedule(schedule);
        }
        if !source.is_drafting_view(view) {
            return Err(Error::InvalidValue(
                "only drafting views, legends and schedules are copied whole".into(),
            ));
        }
        let was = Side::Section(view);
        let name = self.free_name(source.name(view)?, &self.sections());
        let copy =
            self.create_blank(Some(&name), source.side_scale(was), source.is_legend(view))?;
        let side = Side::Section(copy);
        if !foreign {
            let scale = source.side_scale(was);
            let mut upright = source.own_upright(Some(was));
            (upright.on, upright.scale) = (Some(side), Some(scale));
            self.write_upright(upright);
        }
        let drawn = source.all_drawn_on(was);
        if !drawn.is_empty() {
            let mut clip = source.clip(&drawn, None)?;
            if foreign {
                clip = clip.from_elsewhere();
            }
            self.paste(&clip, (0.0, 0.0), PasteOn::Side(side))?;
        }
        Ok(copy)
    }

    /// A name with a number after it, if something has it already.
    fn free_name(&self, name: &str, among: &[ElementId]) -> String {
        let is_taken = |name: &str| among.iter().any(|id| self.name(*id) == Ok(name));
        let numbered = (2..).map(|n| format!("{name} {n}"));
        let mut names = std::iter::once(name.to_string()).chain(numbered);
        let free = names.find(|n| !is_taken(n));
        free.expect("there is always another number")
    }
}
