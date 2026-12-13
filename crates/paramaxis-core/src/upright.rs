//! What elevations, sections and the 3D view leave out.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::model::Record;
use crate::transaction::Transaction;
use crate::{BuildingModel, Category, Document, ElementId, Result, Side};

/// The categories that one view leaves out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Upright {
    /// `None` for the 3D view.
    pub on: Option<Side>,
    pub hidden: BTreeSet<Category>,
}

impl Upright {
    pub(crate) fn section(&self) -> Option<ElementId> {
        match self.on {
            Some(Side::Section(id)) => Some(id),
            _ => None,
        }
    }
}

impl Document {
    fn uprights(&self) -> impl Iterator<Item = (ElementId, &Upright)> {
        self.others().filter_map(|(id, r)| match r {
            Record::Upright(upright) => Some((id, upright)),
            _ => None,
        })
    }

    /// What an elevation or section leaves out, or the 3D view if `None`.
    pub fn hidden_on(&self, view: Option<Side>) -> BTreeSet<Category> {
        let found = self.uprights().find(|(_, u)| u.on == view);
        found.map(|(_, u)| u.hidden.clone()).unwrap_or_default()
    }

    pub(crate) fn check_upright(&self, upright: &Upright) -> Result<()> {
        match upright.section() {
            Some(section) => self.section_cut(section).map(|_| ()),
            None => Ok(()),
        }
    }
}

impl Transaction<'_> {
    pub fn set_hidden_on(&mut self, view: Option<Side>, hidden: BTreeSet<Category>) -> Result<()> {
        let upright = Upright { on: view, hidden };
        self.check_upright(&upright)?;
        let found = self.uprights().find(|(_, u)| u.on == view);
        match found.map(|(id, _)| id) {
            Some(id) => self.write(id, Some(Record::Upright(upright))),
            None => drop(self.add(Record::Upright(upright))),
        }
        Ok(())
    }
}

impl BuildingModel {
    /// A copy to show without some categories, and what differs in it. Doors and
    /// windows leave their holes behind. Parts are shown in place of what they
    /// are part of, unless they are hidden.
    pub fn hiding(
        &self,
        doc: &Document,
        hidden: &BTreeSet<Category>,
    ) -> (Self, BTreeSet<ElementId>) {
        let mut model = self.clone();
        let mut gone = BTreeSet::new();
        if !hidden.contains(&Category::Parts) {
            model.divide(doc, &mut gone);
        }
        let hides = |id: &ElementId| doc.category(*id).is_ok_and(|c| hidden.contains(&c));
        model.leave_out(&hides, &mut gone);
        (model, gone)
    }
}
