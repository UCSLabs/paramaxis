//! Finding what nothing in the project uses, so that it can be taken out.

use std::collections::BTreeSet;

use crate::model::Record;
use crate::{Document, ElementId, FamilyKind, Result, Transaction};

/// The kinds of thing that can be unused, in the order they are listed.
pub const KINDS: [&str; 10] = [
    "Families",
    "Types",
    "Materials",
    "Fill patterns",
    "Line patterns",
    "View templates",
    "View filters",
    "Phase filters",
    "Colour schemes",
    "Group types",
];

impl Document {
    /// What could be purged, each with the kind it is listed under: only what
    /// nothing uses, and whose going would change nothing else.
    pub fn unused(&self) -> Vec<(ElementId, &'static str)> {
        let mut found: Vec<_> = self
            .iter()
            .filter_map(|(id, record)| Some((id, self.unused_kind(id, record)?)))
            .collect();
        let order = |kind: &str| KINDS.iter().position(|k| *k == kind);
        found.sort_by_key(|(id, kind)| {
            (
                order(kind),
                self.name(*id).unwrap_or_default().to_lowercase(),
            )
        });
        found
    }

    fn unused_kind(&self, id: ElementId, record: &Record) -> Option<&'static str> {
        let kind = match record {
            Record::Family(f) if f.kind == FamilyKind::Loadable => {
                // So that there is always something of each kind to place.
                let others = self.iter().filter(|(other, r)| {
                    *other != id && matches!(r, Record::Family(g) if g.category == f.category)
                });
                if others.count() == 0 {
                    return None;
                }
                "Families"
            }
            Record::Type(_) => "Types",
            Record::Material(_) => "Materials",
            Record::Pattern(_) => "Fill patterns",
            Record::LinePattern(_) => "Line patterns",
            Record::Template(_) => "View templates",
            Record::Filter(_) => "View filters",
            Record::PhaseFilter(_) => "Phase filters",
            Record::ColorScheme(_) => "Colour schemes",
            Record::GroupKind(_) => "Group types",
            _ => return None,
        };
        let (deleted, changed) = self.plan_deletion(id).ok()?;
        if !changed.is_empty() {
            return None;
        }
        // A family takes its own types with it, so long as those are unused too.
        let alone = deleted.iter().all(|gone| {
            *gone == id
                || matches!((record, self.record(*gone)), (Record::Family(_), Ok(Record::Type(t))) if t.family == id)
        });
        alone.then_some(kind)
    }
}

impl Transaction<'_> {
    /// Takes out what is given that is still unused, and says how many went.
    /// Taking some out can leave more unused, so it is worth looking again.
    pub fn purge(&mut self, ids: &BTreeSet<ElementId>) -> Result<usize> {
        let mut count = 0;
        // Types before their families, which would take them anyway.
        let mut ids: Vec<_> = ids.iter().copied().collect();
        ids.sort_by_key(|id| matches!(self.record(*id), Ok(Record::Family(_))));
        for id in ids {
            let Ok(record) = self.record(id) else {
                continue;
            };
            if self.unused_kind(id, record).is_some() {
                count += self.delete(id)?.deleted.len();
            }
        }
        Ok(count)
    }
}
