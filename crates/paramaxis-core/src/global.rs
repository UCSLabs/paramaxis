//! Values that belong to the project as a whole, and the dimensions that they
//! drive.

use crate::document::wrong_kind;
use crate::formula::{Formula, is_referable};
use crate::lock::Lock;
use crate::model::{Record, Shape};
use crate::{DataType, Document, ElementId, Error, Reference, Result, Transaction, Value};

/// What a length of a dimension does to what it measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Follows it.
    Free,
    /// Keeps it as it is.
    Locked,
    /// Makes it as long as a global parameter says.
    By(ElementId),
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

impl Document {
    pub fn global_kind(&self, id: ElementId) -> Result<DataType> {
        Ok(self.global_record(id)?.data_type)
    }

    /// How long a global parameter says that something is.
    pub(crate) fn global_length(&self, id: ElementId) -> Result<f64> {
        match self.global_value(id)? {
            Value::Length(length) if length >= 0.0 => Ok(length),
            Value::Length(_) => Err(Error::InvalidValue(format!(
                "{:?} drives a dimension, so it cannot be less than nothing",
                self.name(id)?
            ))),
            _ => Err(wrong_kind(id, "global length")),
        }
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
        let pairs = shape.references.windows(2).zip(&shape.lengths);
        pairs
            .map(|(pair, length)| {
                let between = [pair[0], pair[1]];
                let lock = d.locks.iter().find(|l| l.is_between(between));
                HeldLength {
                    between,
                    length: *length,
                    hold: match lock {
                        None => Hold::Free,
                        Some(Lock { by: None, .. }) => Hold::Locked,
                        Some(Lock { by: Some(id), .. }) => Hold::By(*id),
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
        self.lock_dimension(id, between, to != Hold::Free)?;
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
