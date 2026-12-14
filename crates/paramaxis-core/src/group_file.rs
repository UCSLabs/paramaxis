//! Groups by themselves, as projects that hold nothing else, and whole projects
//! put down as groups.

use std::collections::BTreeSet;

use crate::document::wrong_kind;
use crate::phase::is_phased;
use crate::{Clip, Document, ElementId, Error, PasteOn, Result, ViewKind};

impl Document {
    fn floor_plan(&self, level: ElementId) -> Option<ElementId> {
        let mut views = self.views().into_iter();
        let is_it =
            |kind: ViewKind| matches!(kind, ViewKind::FloorPlan { level: on } if on == level);
        views.find(|(_, kind)| is_it(*kind)).map(|(id, _)| id)
    }

    /// A project with nothing in it but a group, what that needs, and levels as
    /// they are here.
    pub fn group_file(&self, group: ElementId) -> Result<Self> {
        let group = self.group(group)?;
        let on = group
            .written()
            .iter()
            .find_map(|id| self.plan_written_on(*id));
        let view = on.or_else(|| self.floor_plan(group.level));
        let clip = self.clip(&group.whole(), view)?.from_elsewhere();
        let from = clip.level.unwrap_or(group.level);
        let mut doc = Self::new();
        doc.transact("Group", |t| {
            let mut to = None;
            for level in self.levels() {
                let name = self.name(level)?.to_string();
                let made = t.create_level(Some(&name), self.elevation(level)?)?;
                if level == from {
                    to = Some(made);
                }
            }
            let to = to.ok_or_else(|| wrong_kind(from, "level"))?;
            let plan = t
                .floor_plan(to)
                .ok_or_else(|| wrong_kind(to, "level with a plan"))?;
            t.paste(&clip, (0.0, 0.0), PasteOn::Plan(plan))
        })?;
        doc.undo.clear();
        Ok(doc)
    }

    /// All that is built in a project, as a group to put down in another one. If
    /// it is in a group already, it stays in that one.
    pub fn into_group(mut self, name: &str) -> Result<Clip> {
        let era = crate::phase::Era::new(&self, None);
        let built = |doc: &Self| -> BTreeSet<ElementId> {
            let all = doc.instances().filter(|(id, i)| {
                is_phased(&i.shape)
                    && doc.support_of(*id).is_none()
                    && i.demolished.is_none()
                    && era.includes(doc, *id)
            });
            all.map(|(id, _)| id).collect()
        };
        let ids = built(&self);
        if ids.is_empty() {
            return Err(Error::InvalidValue("nothing is built in it".into()));
        }
        let has_all = |(_, g): &(ElementId, &crate::Group)| ids.is_subset(g.members());
        let whole = self.groups().find(has_all).map(|(id, _)| id);
        let group = match whole {
            Some(group) => group,
            None => self.transact("Group", |t| {
                // One thing cannot be in two.
                let inner: Vec<_> = t.groups().map(|(id, _)| id).collect();
                inner.into_iter().try_for_each(|g| t.ungroup(g))?;
                let group = t.create_group(name, &ids)?;
                let writing = match t.floor_plan(t.group(group)?.level) {
                    Some(plan) => t.writing_about(group, 0, Some(plan)),
                    None => BTreeSet::new(),
                };
                t.set_group_writing(group, &writing)?;
                Ok(group)
            })?,
        };
        let group = self.group(group)?;
        let on = group
            .written()
            .iter()
            .find_map(|id| self.plan_written_on(*id));
        let view = on.or_else(|| self.floor_plan(group.level));
        Ok(self.clip(&group.whole(), view)?.from_elsewhere())
    }
}
