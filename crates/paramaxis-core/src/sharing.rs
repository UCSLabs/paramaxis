//! Several people working on one project: a central file, copies of it that
//! each works in, and bringing the two together.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::{Record, Shape, View};
use crate::transaction::{Transaction, check_name};
use crate::{Document, ElementId, Error, Result, Upright};

/// A part of a project that one person at a time can keep to themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workset {
    pub name: String,
    /// Who alone can change what is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// One occasion when somebody's work went into the central file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Synced {
    pub when: String,
    pub user: String,
    pub comment: String,
    /// How many things were added, changed or deleted.
    pub changes: usize,
}

/// What a file of a shared project knows about the sharing of it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Sharing {
    /// Whose copy it is, and where the central file is. Neither for the
    /// central file itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<Local>,
    /// The latest last.
    #[serde(default)]
    pub log: Vec<Synced>,
    /// Single elements that somebody has to themselves until they next
    /// synchronise.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub borrowed: BTreeMap<ElementId, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Local {
    pub user: String,
    pub central: String,
    /// Where the numbers for new elements run out. Everyone has their own, so
    /// that no two people give out the same one.
    pub(crate) last_id: u64,
    /// A fingerprint of everything as it was when last synchronised.
    pub(crate) base: BTreeMap<ElementId, u64>,
}

/// How many new elements one person can make before getting more numbers.
const BLOCK: u64 = 1_000_000;

/// What became of everyone's changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merge {
    /// Changes that went to the central file, and that came from it.
    pub sent: usize,
    pub received: usize,
    /// Both changed these, and the central version was kept.
    pub conflicts: Vec<ElementId>,
    /// Changes to these were not allowed, as someone else owns their workset.
    pub refused: Vec<ElementId>,
    /// These went because what they depended on did.
    pub lost: Vec<ElementId>,
    /// These were given other names, as theirs were taken meanwhile.
    pub renamed: Vec<ElementId>,
}

fn fingerprint(record: &Record) -> u64 {
    let text = serde_json::to_string(record).expect("records are always valid JSON");
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl Document {
    pub fn sharing(&self) -> Option<&Sharing> {
        self.sharing.as_ref()
    }

    /// Who is working in this copy, if it is one of a shared project.
    pub fn user(&self) -> Option<&str> {
        Some(&self.sharing.as_ref()?.local.as_ref()?.user)
    }

    fn fingerprints(&self) -> BTreeMap<ElementId, u64> {
        self.iter().map(|(id, r)| (id, fingerprint(r))).collect()
    }

    /// Makes this the central file of a shared project, with two worksets.
    pub fn share(&mut self) -> Result<()> {
        if self.sharing.is_some() {
            return Err(Error::InvalidValue("this project is already shared".into()));
        }
        self.transact("Share Project", |t| {
            let datums = t.create_workset("Shared Levels and Grids")?;
            let rest = t.create_workset("Workset1")?;
            let shared = t.instances().filter(|(_, i)| is_shared(&i.shape));
            let is_datum = |s: &Shape| matches!(s, Shape::Level(_) | Shape::Grid(_));
            let all: Vec<_> = shared.map(|(id, i)| (id, is_datum(&i.shape))).collect();
            for (id, is_datum) in all {
                let workset = if is_datum { datums } else { rest };
                t.update_instance(id, |i| i.workset = Some(workset))?;
            }
            Ok(())
        })?;
        self.sharing = Some(Sharing::default());
        self.clear_history();
        Ok(())
    }

    /// Makes a copy of the central file for someone to work in, with numbers
    /// of their own for new elements. The central file has to be saved after.
    pub fn make_local(&mut self, user: &str, central: &str) -> Result<Self> {
        check_name(user)?;
        let Some(Sharing {
            local: None,
            log,
            borrowed,
        }) = &self.sharing
        else {
            return Err(Error::InvalidValue("this is not a central file".into()));
        };
        let (log, borrowed) = (log.clone(), borrowed.clone());
        let first = self.next_id;
        self.next_id += BLOCK;
        let mut copy = self.clone();
        copy.next_id = first;
        copy.sharing = Some(Sharing {
            local: Some(Local {
                user: user.into(),
                central: central.into(),
                last_id: self.next_id,
                base: self.fingerprints(),
            }),
            log,
            borrowed,
        });
        copy.clear_history();
        Ok(copy)
    }

    /// Whether the numbers for new elements are all free to use.
    pub(crate) fn has_free_numbers(&self) -> bool {
        let last = match self.sharing.as_ref().and_then(|s| s.local.as_ref()) {
            Some(local) => local.last_id,
            None => u64::MAX,
        };
        let mut taken = self.records.range(ElementId(self.next_id)..ElementId(last));
        self.next_id < last && taken.next().is_none()
    }

    pub fn worksets(&self) -> Vec<ElementId> {
        let worksets = self
            .others()
            .filter(|(_, r)| matches!(r, Record::Workset(_)));
        worksets.map(|(id, _)| id).collect()
    }

    pub fn workset(&self, id: ElementId) -> Result<&Workset> {
        match self.record(id)? {
            Record::Workset(workset) => Ok(workset),
            _ => Err(wrong_kind(id, "workset")),
        }
    }

    /// The workset that an element is in.
    pub fn workset_of(&self, id: ElementId) -> Option<ElementId> {
        self.instance(id).ok()?.workset
    }

    /// The workset that new elements go in.
    pub fn working_workset(&self) -> Option<ElementId> {
        let set = self.working.workset.filter(|w| self.workset(*w).is_ok());
        set.or_else(|| self.worksets().last().copied())
    }

    /// Chooses the workset for new elements. Not part of the project.
    pub fn set_working_workset(&mut self, workset: Option<ElementId>) {
        self.working.workset = workset;
    }

    /// Who has borrowed an element, as of the last time this was synchronised.
    pub fn borrower(&self, id: ElementId) -> Option<&str> {
        let sharing = self.sharing.as_ref()?;
        sharing.borrowed.get(&id).map(String::as_str)
    }

    /// Keeps elements for the user of this copy until they next synchronise.
    /// The central file has to be saved after.
    pub fn borrow_elements(&mut self, central: &mut Self, ids: &BTreeSet<ElementId>) -> Result<()> {
        let user = self.user().ok_or_else(not_a_copy)?.to_string();
        for id in ids {
            let record = central.record(*id).map_err(|_| {
                Error::InvalidValue("synchronise first, as some of those are new".into())
            })?;
            if let Some(owner) = central.held_by_other(*id, record, &user) {
                return Err(Error::Locked(format!("{owner} has element {id}, so it")));
            }
            let mine = self.sharing.as_ref().and_then(|s| s.local.as_ref());
            let base = mine.and_then(|l| l.base.get(id));
            if base != Some(&fingerprint(record)) {
                return Err(Error::InvalidValue(format!(
                    "element {id} has changed since; reload first"
                )));
            }
        }
        for doc in [self, central] {
            if let Some(sharing) = &mut doc.sharing {
                let mine = ids.iter().map(|id| (*id, user.clone()));
                sharing.borrowed.extend(mine);
            }
        }
        Ok(())
    }

    /// Who else has an element, by itself or with its workset.
    fn held_by_other(&self, id: ElementId, record: &Record, user: &str) -> Option<String> {
        let borrower = self.borrower(id).filter(|b| *b != user);
        let borrower = borrower.map(String::from);
        borrower.or_else(|| self.owned_by_other(record, user))
    }

    /// Worksets that are left out of everything here. Not part of the project.
    pub fn is_closed(&self, workset: ElementId) -> bool {
        self.closed.contains(&workset)
    }

    /// Leaves a workset out of plans, 3D and everything else, or brings it back.
    pub fn close_workset(&mut self, workset: ElementId, closed: bool) {
        match closed {
            true => self.closed.insert(workset),
            false => self.closed.remove(&workset),
        };
    }

    /// The same project on its own, with nothing to do with any other file.
    pub fn unshared(mut self) -> Result<Self> {
        self.sharing = None;
        for (id, record) in self.records.clone() {
            let mut record = (*record).clone();
            match &mut record {
                Record::Instance(i) if i.workset.is_some() => i.workset = None,
                Record::Workset(_) => {
                    self.restore(id, None);
                    continue;
                }
                _ => continue,
            }
            self.put(id, Arc::new(record));
        }
        // Past every number that anyone was given.
        let last = self.records.keys().last().map_or(0, |id| id.0);
        self.next_id = self.next_id.max(last + 1);
        self.clear_history();
        Ok(self)
    }

    /// Who else has a record to themselves.
    fn owned_by_other(&self, record: &Record, user: &str) -> Option<String> {
        let workset = match record {
            Record::Instance(i) => self.workset(i.workset?).ok()?,
            Record::Workset(workset) => workset,
            _ => return None,
        };
        workset.owner.clone().filter(|owner| owner != user)
    }

    /// Refuses changes to what other people own.
    pub(crate) fn check_ownership(&self, changes: &[crate::document::Change]) -> Result<()> {
        let Some(user) = self.user() else {
            return Ok(());
        };
        let all = changes.iter();
        for (id, record) in all.flat_map(|c| [(c.id, &c.before), (c.id, &c.after)]) {
            let Some(record) = record else { continue };
            if self.borrower(id).is_some_and(|b| b != user) {
                let owner = self.borrower(id).unwrap_or_default();
                return Err(Error::Locked(format!("{owner} has borrowed that, so it")));
            }
            if let Some(owner) = self.owned_by_other(record, user) {
                return Err(Error::Locked(format!(
                    "{owner} has that workset to themselves, so it"
                )));
            }
        }
        Ok(())
    }

    /// Keeps a workset for the user of this copy, or gives it up. The central
    /// file has to be saved after. Neither change can be undone.
    pub fn claim(&mut self, central: &mut Self, workset: ElementId, keep: bool) -> Result<()> {
        let local = self.sharing.as_ref().and_then(|s| s.local.as_ref());
        let local = local.ok_or_else(not_a_copy)?;
        let mut there = central
            .workset(workset)
            .map_err(|_| Error::InvalidValue("synchronise first, as that workset is new".into()))?
            .clone();
        if let Some(owner) = there.owner.as_ref().filter(|o| **o != local.user) {
            return Err(Error::Locked(format!(
                "{owner} has that workset to themselves, so it"
            )));
        }
        there.owner = keep.then(|| local.user.clone());
        let mut here = self.workset(workset)?.clone();
        here.owner.clone_from(&there.owner);
        let before = self.records.get(&workset).map(|r| fingerprint(r));
        let untouched = before.as_ref() == local.base.get(&workset);
        if untouched {
            here = there.clone();
        }
        let there = Record::Workset(there);
        let print = fingerprint(&there);
        central.put(workset, Arc::new(there));
        self.put(workset, Arc::new(Record::Workset(here)));
        if let Some(local) = self.sharing.as_mut().and_then(|s| s.local.as_mut()) {
            local.base.insert(workset, print);
        }
        Ok(())
    }

    /// Brings a copy and the central file together. Gives what both should
    /// now be: the new central file, and the new copy.
    ///
    /// Where both changed the same thing, the central version stays. Nothing
    /// that the central file gained is lost through what the copy deleted.
    pub fn synchronise(
        &self,
        central: &Self,
        when: &str,
        comment: &str,
    ) -> Result<(Self, Self, Merge)> {
        let (mut joined, merge) = self.merge(central)?;
        let sharing = self.sharing.as_ref().ok_or_else(not_a_copy)?;
        let own = sharing.local.as_ref().ok_or_else(not_a_copy)?;
        let mut log = central.sharing.clone().unwrap_or_default().log;
        log.push(Synced {
            when: when.into(),
            user: own.user.clone(),
            comment: comment.into(),
            changes: merge.sent,
        });
        joined.next_id = joined.next_id.max(own.last_id);
        let (mut next, mut last) = (self.next_id, own.last_id);
        if last.saturating_sub(next) < BLOCK / 2 {
            next = joined.next_id;
            joined.next_id += BLOCK;
            last = joined.next_id;
        }
        // What was borrowed goes back with the changes to it.
        let mut borrowed = central.sharing.clone().unwrap_or_default().borrowed;
        borrowed.retain(|id, by| *by != own.user && joined.records.contains_key(id));
        joined.sharing = Some(Sharing {
            local: None,
            log: log.clone(),
            borrowed: borrowed.clone(),
        });
        joined.base_state = joined.next_step;
        joined.next_step += 1;
        let local = Local {
            last_id: last,
            base: joined.fingerprints(),
            ..own.clone()
        };
        let copy = self.refreshed(
            &joined,
            next,
            Sharing {
                local: Some(local),
                log,
                borrowed,
            },
        );
        Ok((joined, copy, merge))
    }

    /// This copy with everything that is new in the central file, which stays
    /// as it was.
    pub fn reload(&self, central: &Self) -> Result<(Self, Merge)> {
        let (joined, mut merge) = self.merge(central)?;
        let sharing = self.sharing.as_ref().ok_or_else(not_a_copy)?;
        let own = sharing.local.as_ref().ok_or_else(not_a_copy)?;
        let local = Local {
            base: central.fingerprints(),
            ..own.clone()
        };
        let Sharing { log, borrowed, .. } = central.sharing.clone().unwrap_or_default();
        let sharing = Sharing {
            local: Some(local),
            log,
            borrowed,
        };
        merge.sent = 0;
        Ok((self.refreshed(&joined, self.next_id, sharing), merge))
    }

    /// A copy with other contents. There is no way back past that.
    fn refreshed(&self, joined: &Self, next_id: u64, sharing: Sharing) -> Self {
        let mut copy = joined.clone();
        copy.next_id = next_id;
        copy.sharing = Some(sharing);
        copy.working = self.working;
        copy.closed = self.closed.clone();
        copy.base_state = self.next_step;
        copy.next_step = self.next_step + 1;
        copy
    }

    fn merge(&self, central: &Self) -> Result<(Self, Merge)> {
        let own = self.sharing.as_ref().and_then(|s| s.local.as_ref());
        let own = own.ok_or_else(not_a_copy)?;
        if !matches!(&central.sharing, Some(Sharing { local: None, .. })) {
            return Err(Error::InvalidValue(
                "the file it was copied from is not a central file any more".into(),
            ));
        }
        let prints = [self.fingerprints(), central.fingerprints()];
        let mut refused_by_building = BTreeSet::new();
        loop {
            let (joined, ours, merge) =
                self.joined_with(central, own, &prints, &refused_by_building)?;
            let Err(error) = joined.validate_everything() else {
                return Ok((joined, merge));
            };
            // Such as a door in a wall that someone else has made shorter. The
            // copy's part in it is put back to how the central file has it.
            let Error::Unsatisfiable { elements, .. } = &error else {
                return Err(error);
            };
            let around = elements
                .iter()
                .flat_map(|id| [Some(*id), joined.support_of(*id)]);
            let blame: Vec<_> = around.flatten().filter(|id| ours.contains(id)).collect();
            if blame.is_empty() {
                return Err(error);
            }
            refused_by_building.extend(blame);
        }
    }

    /// Both sets of changes together, with which were the copy's. `without`
    /// are changes of the copy's to leave out.
    fn joined_with(
        &self,
        central: &Self,
        own: &Local,
        [mine, theirs]: &[BTreeMap<ElementId, u64>; 2],
        without: &BTreeSet<ElementId>,
    ) -> Result<(Self, BTreeSet<ElementId>, Merge)> {
        let ids = mine.keys().chain(theirs.keys()).chain(own.base.keys());
        let ids: BTreeSet<_> = ids.copied().collect();
        let mut merge = Merge::default();
        let mut kept: BTreeMap<ElementId, Arc<Record>> = BTreeMap::new();
        let mut ours = BTreeSet::new();
        for id in &ids {
            let (a, b, base) = (mine.get(id), theirs.get(id), own.base.get(id));
            let records = [self.records.get(id), central.records.get(id)];
            let owned = |r: &Arc<Record>| central.held_by_other(*id, r, &own.user).is_some();
            if a == base || a == b {
                merge.received += usize::from(b != base);
            } else if records.into_iter().flatten().any(owned) {
                merge.refused.push(*id);
            } else if without.contains(id) && b.is_none() {
                merge.lost.push(*id);
            } else if without.contains(id) || b != base {
                merge.conflicts.push(*id);
            } else {
                ours.insert(*id);
            }
            let from = if ours.contains(id) { self } else { central };
            if let Some(record) = from.records.get(id) {
                kept.insert(*id, record.clone());
            }
        }
        // What the copy deleted comes back if anything in the central file
        // still needs it.
        loop {
            let deleted = ours.iter().filter(|id| !kept.contains_key(id));
            let needed: Vec<_> = deleted
                .filter(|id| {
                    let only = BTreeSet::from([**id]);
                    let mut theirs = kept.iter().filter(|(k, _)| !ours.contains(k));
                    // A dimension asks whether enough is left to measure.
                    theirs.any(|(_, r)| r.depends_on(&only) && !r.depends_on(&BTreeSet::new()))
                })
                .copied()
                .collect();
            if needed.is_empty() {
                break;
            }
            for id in needed {
                kept.insert(id, central.records[&id].clone());
                ours.remove(&id);
                merge.conflicts.push(id);
            }
        }
        // And whatever stands on something that has gone goes too.
        let gone = ids.iter().filter(|id| !kept.contains_key(id));
        let mut missing: BTreeSet<_> = gone.copied().collect();
        loop {
            let orphans = kept.iter().filter(|(_, r)| r.depends_on(&missing));
            let orphans: Vec<_> = orphans.map(|(id, _)| *id).collect();
            if orphans.is_empty() {
                break;
            }
            for id in orphans {
                kept.remove(&id);
                missing.insert(id);
                merge.lost.push(id);
            }
        }
        let mut empty = vec![];
        for (id, record) in &mut kept {
            let [whole, other] = match ours.contains(id) {
                true => [self, central],
                false => [central, self],
            };
            // The height of a wall to a level that has gone is worked out where
            // there still is one.
            let clean = whole.without_references(record, &missing);
            let clean = clean.or_else(|_| other.without_references(record, &missing))?;
            let members = match &clean {
                Record::Group(group) => Some(group.members()),
                Record::Assembly(assembly) => Some(assembly.members()),
                Record::Circuit(circuit) => Some(circuit.members()),
                _ => None,
            };
            if members.is_some_and(|m| m.is_empty()) {
                empty.push(*id);
            }
            if clean != **record {
                *record = Arc::new(clean);
            }
        }
        for id in empty {
            kept.remove(&id);
        }

        let mut joined = central.clone();
        joined.records = BTreeMap::new();
        joined.others = BTreeSet::new();
        joined.in_families = BTreeSet::new();
        for (id, record) in kept {
            joined.put(id, record);
        }
        joined.undo.clear();
        joined.redo.clear();
        joined.changed.clear();
        if joined.record(joined.wall_type).is_err() {
            let types = joined.types_of(joined.wall_family);
            let last = Error::InUse("the last wall type".into());
            joined.wall_type = *types.first().ok_or(last)?;
        }
        merge.sent = ours.len();
        while let Err(error) = joined.check_records() {
            let Error::DuplicateName(name) = &error else {
                return Err(error);
            };
            // Two people chose the same name, and the first to say so has it.
            let Some((id, renamed)) = joined.without_clash(name, &ours) else {
                return Err(error);
            };
            joined.put(id, Arc::new(renamed));
            merge.renamed.push(id);
        }
        Ok((joined, ours, merge))
    }

    /// One of `ours` with the same name as another of its kind, renamed.
    fn without_clash(&self, name: &str, ours: &BTreeSet<ElementId>) -> Option<(ElementId, Record)> {
        let named = |r: &Record| name_in(r) == Some(name);
        let alike = |a: &Record, b: &Record| match (a, b) {
            (Record::Instance(a), Record::Instance(b)) => {
                std::mem::discriminant(&a.shape) == std::mem::discriminant(&b.shape)
            }
            (Record::Type(a), Record::Type(b)) => a.family == b.family,
            (Record::Style(a), Record::Style(b)) => a.category == b.category,
            _ => std::mem::discriminant(a) == std::mem::discriminant(b),
        };
        let mut own = self.iter().filter(|(id, r)| ours.contains(id) && named(r));
        let (id, record) = own.find(|(id, record)| {
            let mut others = self.iter().filter(|(other, r)| other != id && named(r));
            others.any(|(_, r)| alike(record, r))
        })?;
        let taken: BTreeSet<_> = self.iter().filter_map(|(_, r)| name_in(r)).collect();
        let mut names = (2..).map(|n| format!("{name} ({n})"));
        let free = names.find(|n| !taken.contains(n.as_str()))?;
        let mut renamed = record.clone();
        set_name_in(&mut renamed, &free).then_some((id, renamed))
    }
}

fn not_a_copy() -> Error {
    Error::InvalidValue("this is not a copy of a shared project".into())
}

/// The name that a record goes by, where names have to be different.
fn name_in(record: &Record) -> Option<&str> {
    match record {
        Record::Instance(i) => i.shape.name(),
        Record::Type(t) => Some(&t.name),
        Record::Family(f) => Some(&f.name),
        Record::AreaScheme(name) | Record::GroupKind(name) => Some(name),
        Record::ColorScheme(s) => Some(&s.name),
        Record::Material(m) => Some(&m.name),
        Record::Pattern(p) => Some(&p.name),
        Record::LinePattern(p) => Some(&p.name),
        Record::PhaseFilter(p) => Some(&p.name),
        Record::Schedule(s) => Some(&s.name),
        Record::Template(t) => Some(&t.name),
        Record::Filter(f) => Some(&f.name),
        Record::Sheet(s) => Some(&s.number),
        Record::View(v) => v.name.as_deref(),
        Record::Upright(u) => u.name.as_deref(),
        Record::Phase(p) => Some(&p.name),
        Record::OptionSet(s) => Some(&s.name),
        Record::DesignOption(o) => Some(&o.name),
        Record::Assembly(a) => Some(&a.name),
        Record::System(s) => Some(&s.name),
        Record::LoadCase(c) => Some(&c.name),
        Record::Combination(c) => Some(&c.name),
        Record::Workset(w) => Some(&w.name),
        Record::Style(s) => s.subcategory.as_deref(),
        _ => None,
    }
}

fn set_name_in(record: &mut Record, to: &str) -> bool {
    let name = match record {
        Record::Instance(i) if i.shape.name().is_some() => {
            i.shape.set_name(to);
            return true;
        }
        Record::Type(t) => &mut t.name,
        Record::Family(f) => &mut f.name,
        Record::AreaScheme(name) | Record::GroupKind(name) => name,
        Record::ColorScheme(s) => &mut s.name,
        Record::Material(m) => &mut m.name,
        Record::Pattern(p) => &mut p.name,
        Record::LinePattern(p) => &mut p.name,
        Record::PhaseFilter(p) => &mut p.name,
        Record::Schedule(s) => &mut s.name,
        Record::Template(t) => &mut t.name,
        Record::Filter(f) => &mut f.name,
        Record::Sheet(s) => &mut s.number,
        Record::View(View {
            name: Some(name), ..
        })
        | Record::Upright(Upright {
            name: Some(name), ..
        }) => name,
        Record::Phase(p) => &mut p.name,
        Record::OptionSet(s) => &mut s.name,
        Record::DesignOption(o) => &mut o.name,
        Record::Assembly(a) => &mut a.name,
        Record::System(s) => &mut s.name,
        Record::LoadCase(c) => &mut c.name,
        Record::Combination(c) => &mut c.name,
        Record::Workset(w) => &mut w.name,
        Record::Style(crate::model::Style {
            subcategory: Some(name),
            built_in: false,
            ..
        }) => name,
        _ => return false,
    };
    *name = to.into();
    true
}

/// Whether worksets hold a kind of element. The rest is written in views.
pub(crate) fn is_shared(shape: &Shape) -> bool {
    !matches!(
        shape,
        Shape::Dimension(_) | Shape::Tag(_) | Shape::Note(_) | Shape::Drafting(_)
    )
}

impl Transaction<'_> {
    pub fn create_workset(&mut self, name: &str) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Workset(_)))?;
        Ok(self.add(Record::Workset(Workset {
            name: name.into(),
            owner: None,
        })))
    }

    pub fn assign_workset(&mut self, ids: &BTreeSet<ElementId>, workset: ElementId) -> Result<()> {
        self.workset(workset)?;
        for id in ids {
            self.update_instance(*id, |i| i.workset = Some(workset))?;
        }
        Ok(())
    }
}

impl Workset {
    pub(crate) fn check(&self) -> Result<()> {
        check_name(&self.name)
    }
}
