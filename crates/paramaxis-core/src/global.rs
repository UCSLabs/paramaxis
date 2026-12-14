//! Values that belong to the project as a whole, and the dimensions that they
//! drive.

use crate::document::wrong_kind;
use crate::formula::{Formula, is_referable};
use crate::lock::Lock;
use crate::model::Report;
use crate::model::{Record, Shape};
use crate::{
    DataType, Document, ElementId, Error, ParameterGroup, Reference, Result, Transaction, Value,
};

/// What a length of a dimension does to what it measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Follows it.
    Free,
    /// Keeps it as it is.
    Locked,
    /// Makes it as long as a global parameter says.
    By(ElementId),
    /// Follows it, and has a global parameter say how long it is.
    Tells(ElementId),
}

/// One length of a dimension.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldLength {
    pub between: [Reference; 2],
    pub length: f64,
    pub hold: Hold,
}

/// What a global parameter can hold.
pub const GLOBAL_KINDS: [DataType; 9] = [
    DataType::Length,
    DataType::Number,
    DataType::Integer,
    DataType::Angle,
    DataType::Area,
    DataType::Volume,
    DataType::Currency,
    DataType::YesNo,
    DataType::Text,
];

impl Value {
    /// What a new global parameter holds until it is given something.
    pub fn starting(kind: DataType) -> Value {
        match kind {
            DataType::Length => Value::Length(1000.0),
            DataType::Area => Value::Area(1e6),
            DataType::Volume => Value::Volume(1e9),
            DataType::Angle => Value::Angle(0.0),
            DataType::Number => Value::Number(1.0),
            DataType::Integer => Value::Integer(1),
            DataType::Currency => Value::Currency(0.0),
            DataType::YesNo => Value::YesNo(true),
            _ => Value::Text(String::new()),
        }
    }
}

impl crate::model::GlobalParameter {
    /// Has it only be as long as what it reported last was, as that does not
    /// go where it is going.
    pub(crate) fn report_ended(&mut self, doc: &Document, id: ElementId) {
        if self.reports.take().is_some()
            && let Ok(value) = doc.global_value(id)
        {
            self.value = value;
        }
    }
}

impl Document {
    pub fn global_kind(&self, id: ElementId) -> Result<DataType> {
        Ok(self.global_record(id)?.data_type)
    }

    /// How long a global parameter says that something is.
    pub(crate) fn global_length(&self, id: ElementId) -> Result<f64> {
        if self.rests_on_report(id)? {
            return Err(Error::InvalidValue(format!(
                "{:?} says how long something is, so it cannot drive a dimension",
                self.name(id)?
            )));
        }
        match self.global_value(id)? {
            Value::Length(length) if length >= 0.0 => Ok(length),
            Value::Length(_) => Err(Error::InvalidValue(format!(
                "{:?} drives a dimension, so it cannot be less than nothing",
                self.name(id)?
            ))),
            _ => Err(wrong_kind(id, "global length")),
        }
    }

    /// Whether it says how long something is, or is worked out from one that does.
    fn rests_on_report(&self, id: ElementId) -> Result<bool> {
        if self.global_record(id)?.reports.is_some() {
            return Ok(true);
        }
        let Some(formula) = self.formula_of(id)? else {
            return Ok(false);
        };
        for used in formula.references() {
            if self.rests_on_report(used)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn global_group(&self, id: ElementId) -> Result<ParameterGroup> {
        Ok(self.global_record(id)?.group)
    }

    /// The dimension whose length a global parameter says, if it does.
    pub fn reported_by(&self, id: ElementId) -> Option<ElementId> {
        Some(self.global_record(id).ok()?.reports?.dimension)
    }

    /// How long what it reports is now. Not there while it cannot be measured.
    pub(crate) fn reported_length(&self, report: &Report) -> Option<f64> {
        let d = self.dimension(report.dimension).ok()?;
        let shape = self.measure(&d.references, d.at, None)?;
        let mut pairs = shape.references.windows(2).zip(&shape.lengths);
        let [a, b] = report.between;
        let found = pairs.find(|(pair, _)| **pair == [a, b] || **pair == [b, a]);
        found.map(|(_, length)| *length)
    }

    /// The lengths of a dimension in order, and what each does. Empty if it is
    /// not one.
    pub fn held_lengths(&self, id: ElementId) -> Vec<HeldLength> {
        let Ok(d) = self.dimension(id) else {
            return vec![];
        };
        let Some(shape) = self.measure(&d.references, d.at, None) else {
            return vec![];
        };
        let reports = self.others().filter_map(|(global, r)| match r {
            Record::Global(g) => Some((global, g.reports.filter(|r| r.dimension == id)?)),
            _ => None,
        });
        let reports: Vec<_> = reports.collect();
        let pairs = shape.references.windows(2).zip(&shape.lengths);
        pairs
            .map(|(pair, length)| {
                let between = [pair[0], pair[1]];
                let lock = d.locks.iter().find(|l| l.is_between(between));
                let [a, b] = between;
                let mut told = reports.iter();
                let told = told.find(|(_, r)| r.between == [a, b] || r.between == [b, a]);
                HeldLength {
                    between,
                    length: *length,
                    hold: match (told, lock) {
                        (Some((global, _)), _) => Hold::Tells(*global),
                        (_, None) => Hold::Free,
                        (_, Some(Lock { by: None, .. })) => Hold::Locked,
                        (_, Some(Lock { by: Some(id), .. })) => Hold::By(*id),
                    },
                }
            })
            .collect()
    }

    /// The dimensions that a global parameter drives.
    pub fn driven_by(&self, global: ElementId) -> Vec<ElementId> {
        let driven = self.instances().filter(|(_, i)| match &i.shape {
            Shape::Dimension(d) => d.locks.iter().any(|l| l.by == Some(global)),
            _ => false,
        });
        driven.map(|(id, _)| id).collect()
    }
}

impl Transaction<'_> {
    /// Sets what a length of a dimension does.
    pub fn hold_length(&mut self, id: ElementId, between: [Reference; 2], to: Hold) -> Result<()> {
        let is_held = matches!(to, Hold::Locked | Hold::By(_));
        self.lock_dimension(id, between, is_held)?;
        let [a, b] = between;
        for global in self.global_parameters() {
            let mut record = self.global_record(global)?.clone();
            let Some(report) = record.reports else {
                continue;
            };
            let is_this = report.between == [a, b] || report.between == [b, a];
            if report.dimension == id && is_this {
                // It goes on as long as it last was.
                record.value = self.global_value(global)?;
                record.reports = None;
                self.write(global, Some(Record::Global(record)));
            }
        }
        if let Hold::Tells(global) = to {
            let mut record = self.global_record(global)?.clone();
            if record.data_type != DataType::Length {
                return Err(wrong_kind(global, "global length"));
            }
            if record.formula.is_some() {
                return Err(Error::ReadOnly {
                    parameter: record.name,
                });
            }
            let report = Report {
                dimension: id,
                between,
            };
            let length = self.reported_length(&report);
            let length = length
                .ok_or_else(|| Error::InvalidValue("there is nothing to measure between".into()))?;
            record.value = Value::Length(length);
            record.reports = Some(report);
            self.write(global, Some(Record::Global(record)));
        }
        if let Hold::By(global) = to {
            let length = self.global_length(global)?;
            let mut d = self.dimension(id)?.clone();
            for lock in d.locks.iter_mut().filter(|l| l.is_between(between)) {
                lock.by = Some(global);
                lock.length = length;
            }
            self.put_dimension(id, d)?;
        }
        Ok(())
    }

    /// Has dimensions that are driven be as long as they should be by now.
    pub(crate) fn drive_dimensions(&mut self) -> Result<()> {
        let mut changed = vec![];
        for (id, i) in self.instances() {
            let Shape::Dimension(d) = &i.shape else {
                continue;
            };
            if d.locks.iter().all(|l| l.by.is_none()) {
                continue;
            }
            let mut new = d.clone();
            for lock in &mut new.locks {
                if let Some(by) = lock.by {
                    lock.length = self.global_length(by)?;
                }
            }
            if new != *d {
                changed.push((id, new));
            }
        }
        for (id, dimension) in changed {
            self.put_dimension(id, dimension)?;
        }
        Ok(())
    }

    /// Lists a global parameter under another heading, last there.
    pub fn set_global_group(&mut self, id: ElementId, group: ParameterGroup) -> Result<()> {
        let mut record = self.global_record(id)?.clone();
        if record.group != group {
            record.group = group;
            record.order = self.next_place(group);
            self.write(id, Some(Record::Global(record)));
        }
        Ok(())
    }

    /// The place after all the others that are listed under a heading.
    pub(crate) fn next_place(&self, group: ParameterGroup) -> u32 {
        let places = self.others().filter_map(|(_, r)| match r {
            Record::Global(g) if g.group == group => Some(g.order.saturating_add(1)),
            _ => None,
        });
        places.max().unwrap_or(0)
    }

    /// Moves a global parameter one place up or down under its heading. One
    /// that is first or last there stays.
    pub fn move_global(&mut self, id: ElementId, up: bool) -> Result<()> {
        let group = self.global_record(id)?.group;
        let mut all = self.global_parameters();
        all.retain(|g| self.global_group(*g) == Ok(group));
        let at = all.iter().position(|g| *g == id);
        let at = at.ok_or(Error::NotFound(id))?;
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(to) = to.filter(|to| *to < all.len()) {
            all.swap(at, to);
            self.put_in_order(&all)?;
        }
        Ok(())
    }

    /// Puts all global parameters in the order of their names, each under its
    /// own heading.
    pub fn sort_globals(&mut self, descending: bool) -> Result<()> {
        let mut all = self.global_parameters();
        all.sort_by_key(|id| self.name(*id).unwrap_or_default().to_lowercase());
        if descending {
            all.reverse();
        }
        self.put_in_order(&all)
    }

    fn put_in_order(&mut self, all: &[ElementId]) -> Result<()> {
        for (order, id) in (0..).zip(all) {
            let mut record = self.global_record(*id)?.clone();
            if record.order != order {
                record.order = order;
                self.write(*id, Some(Record::Global(record)));
            }
        }
        Ok(())
    }

    /// Calls a global parameter something else, also in the formulas that use it.
    pub(crate) fn rename_global(&mut self, id: ElementId, name: &str) -> Result<()> {
        let mut record = self.global_record(id)?.clone();
        self.check_unique(name, Some(id), |r| matches!(r, Record::Global(_)))?;
        if !is_referable(name) {
            return Err(Error::InvalidName(name.into()));
        }
        let mut respelled = vec![];
        for other in self.global_parameters() {
            let Some(formula) = self.formula_of(other)? else {
                continue;
            };
            if formula.references().contains(&id) {
                let symbols = self.formula_symbols(other)?;
                respelled.push((
                    other,
                    Formula::respelled(&formula.text, &symbols, id, name)?,
                ));
            }
        }
        record.name = name.into();
        self.write(id, Some(Record::Global(record)));
        for (other, text) in respelled {
            self.set_formula(other, Some(&text))?;
        }
        Ok(())
    }
}
