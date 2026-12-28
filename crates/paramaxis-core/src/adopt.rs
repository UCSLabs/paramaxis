//! Bringing copied elements in from another project, with the types, materials
//! and the rest that they need.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Deserializer};

use crate::model::{Record, Shape};
use crate::parameter::Binding;
use crate::paste::Clip;
use crate::phase::is_phased;
use crate::transform::unmarked;
use crate::{Document, Draft, ElementId, Error, FamilyKind, PasteOn, Result, Side, Transaction};

/// What each element of one project is in another.
type Renamed = BTreeMap<ElementId, ElementId>;

/// What has been found so far of what copied elements need.
#[derive(Clone, Default)]
pub(crate) struct Found {
    renamed: Renamed,
    /// What has no place in this project.
    left: BTreeSet<ElementId>,
    /// Formulas refer to others by name, so they wait until those are there.
    formulas: Vec<(ElementId, String)>,
    /// Whether settings come along too, and not only what elements need.
    settings: bool,
}

impl Found {
    pub(crate) fn for_standards() -> Self {
        Self {
            settings: true,
            ..Self::default()
        }
    }

    /// What does for something of the other project in this one.
    pub(crate) fn here(&self, id: ElementId) -> Option<ElementId> {
        self.renamed.get(&id).copied()
    }
}

thread_local! {
    /// How to read references, and those that were read, while a record is
    /// being carried from one project to another.
    static CARRYING: RefCell<Option<(Renamed, BTreeSet<ElementId>)>> = const { RefCell::new(None) };
}

// Records are read back with other references in them. Every kind of record
// then comes across without listing here what it refers to.
impl<'de> Deserialize<'de> for ElementId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let id = Self(u64::deserialize(deserializer)?);
        Ok(CARRYING.with_borrow_mut(|carrying| match carrying {
            Some((renamed, seen)) => {
                seen.insert(id);
                *renamed.get(&id).unwrap_or(&id)
            }
            None => id,
        }))
    }
}

/// A record with its references changed, and what they were before.
pub(crate) fn carried(record: &Record, renamed: &Renamed) -> Result<(Record, BTreeSet<ElementId>)> {
    let bad = |e: serde_json::Error| Error::InvalidValue(e.to_string());
    let text = serde_json::to_string(record).map_err(bad)?;
    CARRYING.set(Some((renamed.clone(), BTreeSet::new())));
    let read = serde_json::from_str(&text);
    let (_, seen) = CARRYING.take().unwrap_or_default();
    Ok((read.map_err(bad)?, seen))
}

/// Whether a record comes along with what uses it, rather than being left.
fn comes_along(record: &Record) -> bool {
    matches!(
        record,
        Record::Family(_)
            | Record::Type(_)
            | Record::Parameter(_)
            | Record::Material(_)
            | Record::Pattern(_)
            | Record::LinePattern(_)
            | Record::PhaseFilter(_)
            | Record::Style(_)
            | Record::AreaScheme(_)
            | Record::ColorScheme(_)
            | Record::System(_)
            | Record::Received(_)
    )
}

/// Whether it is a setting that only comes along if that was asked for.
fn is_setting(record: &Record) -> bool {
    matches!(
        record,
        Record::Global(_) | Record::Filter(_) | Record::Template(_)
    )
}

fn needs_more<T>() -> Result<T> {
    Err(Error::InvalidValue(
        "copy what it is in, on or about along with it".into(),
    ))
}

impl Clip {
    /// Says that the project it was copied from is no longer the one open.
    pub fn from_elsewhere(mut self) -> Self {
        self.is_foreign = true;
        self
    }

    /// Without what is only on one view.
    pub(crate) fn only_built(&self) -> Self {
        let mut clip = self.clone();
        let is_built = |id: &ElementId| {
            let shape = self.source.instance(*id).map(|i| &i.shape);
            !matches!(shape, Ok(Shape::Dimension(_) | Shape::Tag(_)))
        };
        clip.built.retain(is_built);
        clip.with.retain(is_built);
        clip.drawn.clear();
        clip.on = None;
        clip
    }
}

impl Transaction<'_> {
    /// What in this project does for a record of another, going by its name.
    fn twin(&self, source: &Document, id: ElementId, renamed: &Renamed) -> Option<ElementId> {
        let wanted = source.record(id).ok()?;
        let name = source.name(id).ok();
        let mut others = self.others();
        let is_twin = |(here, record): &(ElementId, &Record)| match (record, wanted) {
            (Record::Family(a), Record::Family(b)) => {
                let alike = a.category == b.category && a.kind == b.kind;
                alike && a.kind != FamilyKind::InPlace && a.name == b.name
            }
            (Record::Type(a), Record::Type(b)) => {
                renamed.get(&b.family) == Some(&a.family) && a.name == b.name
            }
            (Record::Parameter(a), Record::Parameter(b)) => {
                let on_same = match (&a.binding, &b.binding) {
                    (Binding::Categories(a), Binding::Categories(b)) => b.is_subset(a),
                    (Binding::Family(a), Binding::Family(b)) => renamed.get(b) == Some(a),
                    _ => false,
                };
                let alike = a.def.data_type == b.def.data_type && a.def.scope == b.def.scope;
                on_same && alike && a.def.name == b.def.name
            }
            (Record::Style(a), Record::Style(b)) => {
                a.category == b.category && a.subcategory == b.subcategory
            }
            (Record::Global(a), Record::Global(b)) => {
                a.name == b.name && a.data_type == b.data_type
            }
            _ => {
                let alike = std::mem::discriminant(*record) == std::mem::discriminant(wanted);
                alike && self.name(*here).ok() == name
            }
        };
        others.find(is_twin).map(|(id, _)| id)
    }

    /// Finds or adds what does for a record of another project. Whatever has no
    /// place here is found.left.
    pub(crate) fn bring(
        &mut self,
        source: &Document,
        id: ElementId,
        found: &mut Found,
    ) -> Result<()> {
        // Some numbers stand for sizes and planes that every family has.
        let Ok(record) = source.record(id) else {
            return Ok(());
        };
        if found.renamed.contains_key(&id) || found.left.contains(&id) {
            return Ok(());
        }
        if !comes_along(record) && !(found.settings && is_setting(record)) {
            found.left.insert(id);
            return Ok(());
        }
        if let Record::Received(kept) = record {
            return self.bring_received(source, id, kept, found);
        }
        let family = match record {
            Record::Type(t) => Some(t.family),
            Record::Parameter(p) => match p.binding {
                Binding::Family(family) => Some(family),
                Binding::Categories(_) => None,
            },
            _ => None,
        };
        if let Some(family) = family {
            self.bring(source, family, found)?;
            if found.renamed.contains_key(&id) {
                return Ok(());
            }
        }
        if let Some(twin) = self.twin(source, id, &found.renamed) {
            found.renamed.insert(id, twin);
            return Ok(());
        }
        match record {
            Record::Family(f) if f.kind == FamilyKind::InPlace => {
                return Err(Error::Locked("an in-place family's single instance".into()));
            }
            Record::Global(g) => {
                let mut others = self.others();
                if others.any(|(_, r)| matches!(r, Record::Global(o) if o.name == g.name)) {
                    found.left.insert(id);
                    return Ok(());
                }
            }
            Record::Parameter(p) => {
                // One of that name which is something else stays as it is.
                let clashes = |r: &Record| {
                    matches!(r, Record::Parameter(other)
                        if other.def.name == p.def.name
                            && matches!(other.binding, Binding::Categories(_)) == family.is_none())
                };
                let here = family.and_then(|f| found.renamed.get(&f)).copied();
                let taken = self.others().any(|(_, r)| {
                    let on = match r {
                        Record::Parameter(other) => match other.binding {
                            Binding::Family(family) => Some(family),
                            Binding::Categories(_) => None,
                        },
                        _ => return false,
                    };
                    clashes(r) && on == here
                });
                if taken {
                    found.left.insert(id);
                    return Ok(());
                }
            }
            _ => {}
        }
        // Known by its new number first, as a family and its parameters refer
        // to each other.
        let new = self.new_number();
        found.renamed.insert(id, new);
        let mut record = record.clone();
        if let Record::Global(g) = &mut record {
            g.report_ended(source, id);
        }
        let slot = match &mut record {
            Record::Parameter(p) => Some(&mut p.formula),
            Record::Global(g) => Some(&mut g.formula),
            _ => None,
        };
        if let Some(slot) = slot
            && let Some(formula) = slot.take()
        {
            for needed in formula.references() {
                self.bring(source, needed, found)?;
            }
            if formula.references().is_disjoint(&found.left) {
                found.formulas.push((new, formula.text.clone()));
            }
        }
        let record = self.brought_over(source, &record, found)?;
        self.write(new, Some(record));
        if matches!(source.record(id), Ok(Record::Family(_))) {
            for parameter in source.family_parameters(id) {
                self.bring(source, parameter, found)?;
            }
        }
        Ok(())
    }

    /// The same for what came with elements from another program. It has no
    /// name, and is only the same as something here if all of it is.
    fn bring_received(
        &mut self,
        source: &Document,
        id: ElementId,
        kept: &crate::Kept,
        found: &mut Found,
    ) -> Result<()> {
        let mut kept = kept.clone();
        if let crate::Kept::Data(item) = &mut kept {
            let units = |doc: &Document| doc.project().received.map_or(vec![], |r| r.units);
            let theirs = units(source);
            if theirs != units(self) {
                item.say_units(&theirs);
            }
        }
        let record = self.brought_over(source, &Record::Received(Box::new(kept)), found)?;
        let mut all = self.iter();
        let twin = all.find(|(_, r)| **r == record).map(|(id, _)| id);
        drop(all);
        let here = twin.unwrap_or_else(|| {
            let new = self.new_number();
            self.write(new, Some(record));
            new
        });
        found.renamed.insert(id, here);
        Ok(())
    }

    /// A record of another project as it is in this one.
    pub(crate) fn brought_over(
        &mut self,
        source: &Document,
        record: &Record,
        found: &mut Found,
    ) -> Result<Record> {
        for needed in carried(record, &Renamed::new())?.1 {
            self.bring(source, needed, found)?;
        }
        if record.depends_on(&found.left) {
            return needs_more();
        }
        let record = source.without_references(record, &found.left)?;
        let (record, seen) = carried(&record, &found.renamed)?;
        match seen.is_disjoint(&found.left) {
            true => Ok(record),
            false => needs_more(),
        }
    }

    /// Gives parameters that came across their formulas, now that all are here.
    pub(crate) fn add_formulas(&mut self, found: &Found) -> Result<()> {
        let mut formulas = found.formulas.iter();
        formulas.try_for_each(|(id, formula)| self.set_formula(*id, Some(formula)))
    }

    /// What was copied in another project, as if it had been copied from this
    /// one and then deleted. `level` is where its own level goes, and the
    /// others follow in order.
    pub(crate) fn adopt(
        &mut self,
        clip: &Clip,
        on: Option<PasteOn>,
        level: Option<ElementId>,
    ) -> Result<Clip> {
        let from = &*clip.source;
        let mut found = Found::default();
        let elements: Vec<_> = clip.with.iter().chain(&clip.drawn).copied().collect();
        for id in &elements {
            found.renamed.insert(*id, self.new_number());
        }
        let (theirs, ours) = (from.levels(), self.levels());
        let place = |all: &[ElementId], id: Option<ElementId>| {
            id.and_then(|id| all.iter().position(|l| *l == id))
        };
        if let (Some(was), Some(now)) = (place(&theirs, clip.level), place(&ours, level)) {
            for (i, id) in theirs.iter().enumerate() {
                let there = (i + now).checked_sub(was).and_then(|at| ours.get(at));
                if let Some(there) = there {
                    found.renamed.insert(*id, *there);
                }
            }
        }
        if let (Some(PasteOn::Plan(was)), Some(PasteOn::Plan(now))) = (clip.on, on) {
            found.renamed.insert(was, self.whole_view(now));
        }

        let groups = from.groups().filter(|(id, _)| clip.with.contains(id));
        let groups: Vec<_> = groups.map(|(id, _)| id).collect();
        let revision = self.revisions().open();
        let working = (
            self.working_phase(),
            self.active_option(),
            self.working_workset(),
        );
        let mut records = vec![];
        for id in elements {
            let mut record = unmarked(from.record(id)?.clone());
            let mut was_on = None;
            match &mut record {
                Record::Instance(i) => {
                    (i.created, i.demolished, i.option) = (None, None, None);
                    (i.workset, i.pinned) = (None, false);
                    if let Some(received) = &mut i.received {
                        received.for_copy();
                    }
                    if let Shape::Drafting(d) = &mut i.shape {
                        // It is put on a view of this project further on.
                        was_on = Some(d.side.filter(|s| matches!(s, Side::Sheet(_))));
                        (d.view, d.side) = (None, None);
                        match &mut d.kind {
                            Draft::Reference { to, .. } => *to = None,
                            Draft::Cloud { revision: of, .. } => *of = revision,
                            _ => {}
                        }
                    }
                    if let Shape::Slab(slab) = &mut i.shape {
                        // Its edges stay where they are without their walls.
                        for edge in slab.walls.iter_mut().flatten() {
                            *edge = edge.take().filter(|e| clip.with.contains(&e.wall));
                        }
                    }
                    if let Shape::Note(note) = &i.shape {
                        found.renamed.entry(note.view).or_insert(note.view);
                    }
                }
                Record::Group(group) => {
                    let comes = |id: &ElementId| clip.with.contains(id) || clip.drawn.contains(id);
                    group.written.retain(comes);
                    group.numbers.retain(|id, _| comes(id));
                    let array = from.array_of(id);
                    if !array.iter().all(|g| groups.contains(g)) {
                        group.array = None;
                    }
                    if let (Some(place), Some(first)) = (&mut group.array, array.first()) {
                        place.set = found.renamed[first].number();
                    }
                }
                _ => {}
            }
            let mut record = self.brought_over(from, &record, &mut found)?;
            match &mut record {
                Record::Instance(i) => {
                    if is_phased(&i.shape) {
                        (i.created, i.option) = (working.0, working.1);
                    }
                    if crate::sharing::is_shared(&i.shape) {
                        i.workset = working.2;
                    }
                    if let (Shape::Drafting(d), Some(side)) = (&mut i.shape, was_on) {
                        d.side = Some(side.unwrap_or(Side::Facing(crate::Facing::North)));
                    }
                }
                Record::GroupKind(name) => {
                    let names: BTreeSet<_> = self.group_kinds().into_iter().collect();
                    let is_taken =
                        |name: &str| names.iter().any(|k| self.name(*k).is_ok_and(|n| n == name));
                    let mut free =
                        std::iter::once(name.clone()).chain((2..).map(|n| format!("{name} ({n})")));
                    let name_now = free.find(|n| !is_taken(n));
                    *name = name_now.expect("numbers do not run out");
                }
                _ => {}
            }
            records.push((found.renamed[&id], record));
        }
        self.add_formulas(&found)?;
        let mut source = Document {
            undo: vec![],
            redo: vec![],
            ..(**self).clone()
        };
        for (id, record) in records {
            source.put(id, Arc::new(record));
        }
        let new = |ids: &BTreeSet<ElementId>| ids.iter().map(|id| found.renamed[id]).collect();
        Ok(Clip {
            built: new(&clip.built),
            drawn: new(&clip.drawn),
            with: new(&clip.with),
            level: level.filter(|_| clip.level.is_some()),
            on: match (clip.on, on) {
                // Text can go from a sheet to a view, but not a drawing.
                (Some(was), Some(now)) if was_sheet(was) == was_sheet(now) => Some(now),
                (was, _) => was,
            },
            middle: clip.middle,
            source: Box::new(source),
            is_foreign: false,
        })
    }
}

fn was_sheet(on: PasteOn) -> bool {
    matches!(on, PasteOn::Side(Side::Sheet(_)))
}
