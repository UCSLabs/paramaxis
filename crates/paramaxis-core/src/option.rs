//! Alternatives for parts of a building, of which one at a time stands.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::{Record, Shape};
use crate::phase::is_phased;
use crate::transaction::{Transaction, check_name};
use crate::{Document, ElementId, Error, Result, Transform};

/// Options for the same part of a building.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionSet {
    pub name: String,
    /// The one that stands unless another is being worked on.
    pub primary: ElementId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignOption {
    pub name: String,
    pub set: ElementId,
}

impl Document {
    pub fn option_sets(&self) -> Vec<ElementId> {
        let sets = self
            .iter()
            .filter(|(_, r)| matches!(r, Record::OptionSet(_)));
        sets.map(|(id, _)| id).collect()
    }

    pub fn option_set(&self, id: ElementId) -> Result<&OptionSet> {
        match self.record(id)? {
            Record::OptionSet(set) => Ok(set),
            _ => Err(wrong_kind(id, "option set")),
        }
    }

    pub fn design_option(&self, id: ElementId) -> Result<&DesignOption> {
        match self.record(id)? {
            Record::DesignOption(option) => Ok(option),
            _ => Err(wrong_kind(id, "design option")),
        }
    }

    pub fn options_in(&self, set: ElementId) -> Vec<ElementId> {
        let options = self
            .iter()
            .filter(|(_, r)| matches!(r, Record::DesignOption(o) if o.set == set));
        options.map(|(id, _)| id).collect()
    }

    /// The option that an element is part of, if not of the main model. Doors
    /// and windows go with their walls.
    pub fn option_of(&self, id: ElementId) -> Option<ElementId> {
        let instance = self.instance(id).ok()?;
        match &instance.shape {
            Shape::Opening(opening) => self.instance(opening.host).ok()?.option,
            _ => instance.option,
        }
    }

    /// The option being worked on, which stands in place of the primary one.
    pub fn active_option(&self) -> Option<ElementId> {
        let active = self.working.option;
        active.filter(|o| self.design_option(*o).is_ok())
    }

    /// Chooses the option that new elements go in, or the main model. This is
    /// not part of the project, so it is neither saved nor undone. Models
    /// need updating after it.
    pub fn set_active_option(&mut self, option: Option<ElementId>) {
        self.working.option = option;
    }

    /// The option of each set that stands now.
    pub(crate) fn standing_options(&self) -> BTreeSet<ElementId> {
        let active = self.active_option();
        let set = active
            .and_then(|o| self.design_option(o).ok())
            .map(|o| o.set);
        let standing = self.iter().filter_map(|(id, r)| match r {
            Record::OptionSet(_) if Some(id) == set => active,
            Record::OptionSet(s) => Some(s.primary),
            _ => None,
        });
        standing.collect()
    }

    /// Everything that is part of an option.
    pub fn elements_in(&self, option: ElementId) -> BTreeSet<ElementId> {
        let all = self.instances().map(|(id, _)| id);
        all.filter(|id| self.option_of(*id) == Some(option))
            .collect()
    }
}

impl Transaction<'_> {
    /// Adds a set with one option in it.
    pub fn create_option_set(&mut self, name: &str) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::OptionSet(_)))?;
        let set = self.add(Record::OptionSet(OptionSet {
            name: name.into(),
            primary: ElementId(0),
        }));
        let primary = self.create_option(set)?;
        let name = name.into();
        self.write(set, Some(Record::OptionSet(OptionSet { name, primary })));
        Ok(set)
    }

    /// Adds an empty option to a set, named after the next number.
    pub fn create_option(&mut self, set: ElementId) -> Result<ElementId> {
        self.option_set(set)?;
        let options = self.options_in(set);
        let taken: Vec<_> = options.iter().filter_map(|o| self.name(*o).ok()).collect();
        let mut names = (options.len() + 1..).map(|n| format!("Option {n}"));
        let name = names.find(|n| !taken.contains(&n.as_str()));
        let name = name.expect("numbers do not run out");
        Ok(self.add(Record::DesignOption(DesignOption { name, set })))
    }

    /// Adds an option with a copy of everything in another.
    pub fn duplicate_option(&mut self, option: ElementId) -> Result<ElementId> {
        let copy = self.create_option(self.design_option(option)?.set)?;
        let elements = self.elements_in(option);
        let phases: Vec<_> = {
            // Doors and windows come along with their walls.
            let alone = elements.iter().filter(|id| self.host_of(**id).is_err());
            alone.copied().collect()
        };
        let made = self.copy(
            &phases.into_iter().collect(),
            &Transform::translation(0.0, 0.0),
        )?;
        for id in made {
            self.update_instance(id, |i| i.option = Some(copy))?;
        }
        Ok(copy)
    }

    pub fn make_primary(&mut self, option: ElementId) -> Result<()> {
        let id = self.design_option(option)?.set;
        let set = OptionSet {
            primary: option,
            ..self.option_set(id)?.clone()
        };
        self.write(id, Some(Record::OptionSet(set)));
        Ok(())
    }

    /// Moves elements into an option, or back to the main model.
    pub fn assign_option(
        &mut self,
        ids: &BTreeSet<ElementId>,
        option: Option<ElementId>,
    ) -> Result<()> {
        option.map_or(Ok(()), |o| self.design_option(o).map(|_| ()))?;
        for id in ids {
            // What is in a wall goes where the wall does.
            let instance = self.instance(*id)?;
            if matches!(instance.shape, Shape::Opening(_)) {
                continue;
            }
            if !is_phased(&instance.shape) {
                return Err(Error::InvalidValue(format!(
                    "element {id} cannot be part of an option"
                )));
            }
            self.update_instance(*id, |i| i.option = option)?;
        }
        Ok(())
    }

    /// Settles on the primary option: it joins the main model, and the others
    /// are deleted with all that is in them.
    pub fn accept_primary(&mut self, set: ElementId) -> Result<()> {
        let primary = self.option_set(set)?.primary;
        let elements = self.elements_in(primary);
        self.assign_option(&elements, None)?;
        self.delete(set).map(|_| ())
    }
}

impl OptionSet {
    pub(crate) fn check(&self, id: ElementId, doc: &Document) -> Result<()> {
        check_name(&self.name)?;
        match doc.design_option(self.primary)?.set == id {
            true => Ok(()),
            false => Err(wrong_kind(self.primary, "option of its set")),
        }
    }
}

impl DesignOption {
    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        check_name(&self.name)?;
        doc.option_set(self.set).map(|_| ())
    }
}
