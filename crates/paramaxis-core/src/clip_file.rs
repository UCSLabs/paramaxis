//! Copied elements as text, for another window to put down.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::adopt::carried;
use crate::model::Record;
use crate::{Clip, Document, ElementId, Error, FamilyKind, PasteOn, Point2, Result};

const FORMAT: &str = "paramaxis-copy";

#[derive(Serialize, Deserialize)]
struct Written {
    format: String,
    /// The project that they are from, as a file of it would be, with only
    /// what they need.
    project: String,
    built: BTreeSet<ElementId>,
    drawn: BTreeSet<ElementId>,
    with: BTreeSet<ElementId>,
    level: Option<ElementId>,
    on: Option<PasteOn>,
    middle: Point2,
}

impl Document {
    /// Only some elements, with all that they refer to and whatever there has
    /// to be in any project.
    fn with_only(&self, ids: impl IntoIterator<Item = ElementId>) -> Result<Self> {
        let mut doc = Self {
            undo: vec![],
            redo: vec![],
            sharing: None,
            records: BTreeMap::new(),
            others: BTreeSet::new(),
            in_families: BTreeSet::new(),
            ..self.clone()
        };
        let is_built_in = |family: ElementId| {
            let family = self.record(family);
            matches!(family, Ok(Record::Family(f)) if f.kind == FamilyKind::System)
        };
        let always = self.iter().filter(|(id, record)| match record {
            Record::Family(_) => is_built_in(*id),
            Record::Type(t) => is_built_in(t.family),
            Record::Style(_) | Record::Phase(_) => true,
            _ => false,
        });
        let mut wanted: Vec<ElementId> = always.map(|(id, _)| id).collect();
        wanted.extend(self.levels());
        wanted.extend(ids);
        while let Some(id) = wanted.pop() {
            // Some numbers stand for sizes and planes that every family has.
            let Ok(record) = self.record(id) else {
                continue;
            };
            if doc.records.contains_key(&id) {
                continue;
            }
            let mut record = record.clone();
            match &mut record {
                Record::Instance(i) => (i.workset, i.option) = (None, None),
                Record::Family(_) => wanted.extend(self.family_parameters(id)),
                _ => {}
            }
            if let Record::Global(g) = &mut record {
                g.report_ended(self, id);
            }
            let formula = match &record {
                Record::Parameter(p) => p.formula.as_ref(),
                Record::Global(g) => g.formula.as_ref(),
                _ => None,
            };
            wanted.extend(formula.into_iter().flat_map(|f| f.references()));
            wanted.extend(carried(&record, &BTreeMap::new())?.1);
            doc.put(id, Arc::new(record));
        }
        Ok(doc)
    }
}

impl Clip {
    /// As text that [`Self::from_text`] can read, in this window or another.
    pub fn to_text(&self) -> Result<String> {
        let ids = self.with.iter().chain(&self.drawn).chain(&self.built);
        let written = Written {
            format: FORMAT.into(),
            project: self.source.with_only(ids.copied())?.to_file(),
            built: self.built.clone(),
            drawn: self.drawn.clone(),
            with: self.with.clone(),
            level: self.level,
            on: self.on,
            middle: self.middle,
        };
        serde_json::to_string(&written).map_err(|e| Error::InvalidValue(e.to_string()))
    }

    /// What another window has copied, with its project taken to be another.
    pub fn from_text(text: &str) -> Result<Self> {
        let bad = |why: &str| Error::BadFile(why.into());
        let written: Written = serde_json::from_str(text).map_err(|e| bad(&e.to_string()))?;
        if written.format != FORMAT {
            return Err(bad("it is another kind of file"));
        }
        let source = Document::from_file(&written.project)?;
        let mut ids = written.built.iter().chain(&written.drawn);
        let are_there = ids.all(|id| source.instance(*id).is_ok())
            && written.with.iter().all(|id| source.record(*id).is_ok())
            && written.level.is_none_or(|l| source.level(l).is_ok())
            && written.middle.x.is_finite()
            && written.middle.y.is_finite();
        if !are_there {
            return Err(bad("some of what was copied is missing"));
        }
        Ok(Self {
            source: Box::new(source),
            built: written.built,
            drawn: written.drawn,
            with: written.with,
            level: written.level,
            on: written.on,
            middle: written.middle,
            is_foreign: true,
        })
    }

    /// The view they were all on, if that is one.
    pub fn was_on(&self) -> Option<PasteOn> {
        self.on
    }
}
