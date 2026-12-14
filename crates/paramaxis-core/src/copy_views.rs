//! Copying drafting views, legends and schedules whole, within a project or
//! from another.

use std::collections::BTreeSet;

use crate::adopt::Found;
use crate::model::{Record, Section, Shape};
use crate::side_callout::endless;
use crate::{Category, Document, ElementId, Error, PasteOn, Placed, Result, Side, Transaction};

/// How much of a sheet a copy of it has, besides its title block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetCopy {
    Empty,
    /// What is drawn on it, and what can be on several sheets: schedules,
    /// legends and the like.
    Notes,
    /// That and copies of its views, with what is written on those if so.
    Views {
        writing: bool,
    },
}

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

    /// Copies an elevation, a section or a callout, which then shows the same in
    /// the same way until either is changed. What is drawn on it is copied if
    /// `detailing`.
    pub fn duplicate_side(&mut self, of: Side, detailing: bool) -> Result<ElementId> {
        let section = match of {
            Side::Section(id) if self.is_drafting_view(id) => return self.duplicate_whole(id),
            Side::Section(id) => Section {
                name: self.copy_name(self.name(id)?, &self.sections()),
                ..self.section(id)?.clone()
            },
            Side::Facing(facing) => {
                let (line, depth) = endless(facing);
                Section {
                    name: self.copy_name(facing.name(), &self.sections()),
                    line,
                    depth,
                    jogs: vec![],
                    of: Some(of),
                    mark: None,
                    level: None,
                    blank: false,
                    legend: false,
                    is_copy: true,
                }
            }
            _ => {
                return Err(Error::InvalidValue(
                    "that is not an elevation or a section".into(),
                ));
            }
        };
        let copy = self.add_named(Category::Sections, Shape::Section(section))?;
        let side = Side::Section(copy);
        let mut upright = self.own_upright(Some(of));
        // On its sheet it may be drawn at another scale than its own.
        (upright.on, upright.scale) = (Some(side), Some(self.side_scale(of)));
        self.write_upright(upright);
        if detailing {
            self.copy_drawn(of, side);
        }
        Ok(copy)
    }

    /// Adds a sheet like another, with the next free number.
    pub fn duplicate_sheet(&mut self, of: ElementId, with: SheetCopy) -> Result<ElementId> {
        let mut sheet = self.sheet(of)?.clone();
        let taken: BTreeSet<_> = self
            .sheets()
            .into_iter()
            .filter_map(|id| Some(self.sheet(id).ok()?.number.clone()))
            .collect();
        while taken.contains(&sheet.number) {
            sheet.number = crate::transaction::increment(&sheet.number, false);
        }
        // It has not been issued.
        sheet.revisions.clear();
        sheet.revised.clear();
        let viewports = std::mem::take(&mut sheet.viewports);
        let numbers = std::mem::take(&mut sheet.numbers);
        for mut viewport in viewports {
            let was = viewport.view;
            let writing = match with {
                SheetCopy::Empty => continue,
                SheetCopy::Notes => None,
                SheetCopy::Views { writing } => Some(writing),
            };
            viewport.view = match (self.repeats(was), writing) {
                (true, _) => was,
                (false, None) => continue,
                (false, Some(writing)) => self.duplicate_placed(was, writing)?,
            };
            let number = numbers.iter().find(|(view, _)| *view == was);
            if let Some((_, number)) = number
                && !sheet.numbers.iter().any(|(v, _)| *v == viewport.view)
            {
                sheet.numbers.push((viewport.view, number.clone()));
            }
            sheet.viewports.push(viewport);
        }
        let copy = self.create_sheet(sheet)?;
        if with != SheetCopy::Empty {
            self.copy_drawn(Side::Sheet(of), Side::Sheet(copy));
        }
        Ok(copy)
    }

    /// Copies a view that can only be on one sheet.
    fn duplicate_placed(&mut self, view: Placed, writing: bool) -> Result<Placed> {
        Ok(match view {
            Placed::Plan(id) => {
                let views = self.views().into_iter().map(|(id, _)| id);
                let name = self.copy_name(self.name(id)?, &views.collect::<Vec<_>>());
                Placed::Plan(self.duplicate_view(id, &name, writing)?)
            }
            Placed::Elevation(facing) => {
                Placed::Section(self.duplicate_side(Side::Facing(facing), writing)?)
            }
            Placed::Section(id) => {
                Placed::Section(self.duplicate_side(Side::Section(id), writing)?)
            }
            Placed::Saved(id) => {
                let name = self.copy_name(self.name(id)?, &self.named_views());
                let like = self.own_upright(Some(Side::Model(id)));
                Placed::Saved(self.create_named_view(&name, like)?)
            }
            Placed::Schedule(_) | Placed::Model | Placed::Keynotes => view,
        })
    }

    /// Copies all that is drawn on one view or sheet to another.
    fn copy_drawn(&mut self, from: Side, to: Side) {
        let revisions = self.revisions();
        let drawn = self.instances().filter_map(|(_, i)| {
            let mut copy = i.clone();
            let Shape::Drafting(d) = &mut copy.shape else {
                return None;
            };
            if d.side != Some(from) {
                return None;
            }
            d.side = Some(to);
            d.kind.reopen(&revisions);
            Some(copy)
        });
        let drawn: Vec<_> = drawn.collect();
        for copy in drawn {
            self.add(Record::Instance(copy));
        }
    }

    /// What a copy of a view is called, among others of its kind.
    fn copy_name(&self, name: &str, taken: &[ElementId]) -> String {
        let name = match name.rsplit_once(" (copy") {
            Some((name, rest)) if rest.ends_with(')') => name,
            _ => name,
        };
        let is_free = |name: &String| !taken.iter().any(|id| self.name(*id) == Ok(name));
        let numbered = (2..).map(|n| format!("{name} (copy {n})"));
        let mut names = std::iter::once(format!("{name} (copy)")).chain(numbered);
        names.find(is_free).expect("there is always another number")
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
        if foreign {
            let values = source.own_upright(Some(was)).values;
            let own = Record::Upright(crate::Upright {
                values,
                ..Default::default()
            });
            let mut found = Found::default();
            if let Record::Upright(own) = self.brought_over(source, &own, &mut found)? {
                self.update_upright(Some(side), |u| u.values = own.values)?;
            }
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
