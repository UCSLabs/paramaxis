//! Reference planes of a family. Parts use their names in formulas, and so
//! follow them when they move.

use std::cell::RefCell;

use serde::{Deserialize, Serialize};

use crate::family::{HEIGHT, WIDTH};
use crate::formula::{Formula, Symbol, is_referable};
use crate::model::Record;
use crate::transaction::{Transaction, check_name};
use crate::{
    BuiltIn, DataType, Document, ElementId, Error, FamilyKind, ParameterScope, Result, Solid, Value,
};

/// Which way a plane is moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FamilyAxis {
    X,
    Y,
    /// Level planes, at a height.
    Z,
}

/// A plane with a name, square to one axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyPlane {
    pub name: String,
    pub axis: FamilyAxis,
    /// How far along its axis, as a formula. It can use the parameters of the
    /// family and the planes listed before it.
    pub at: String,
}

/// Stand-ins for planes in formulas count down from here.
const FIRST: u64 = u64::MAX - 16;

pub(crate) fn stand_in(index: usize) -> ElementId {
    ElementId(FIRST - index as u64)
}

/// Which plane a formula means by an id, out of `count` of them.
pub(crate) fn plane_of(id: ElementId, count: usize) -> Option<usize> {
    let index = usize::try_from(FIRST.checked_sub(id.0)?).ok()?;
    (index < count).then_some(index)
}

pub(crate) fn symbols(planes: &[FamilyPlane]) -> impl Iterator<Item = Symbol> + '_ {
    planes.iter().enumerate().map(|(i, plane)| Symbol {
        id: stand_in(i),
        name: plane.name.clone(),
        data_type: DataType::Length,
    })
}

impl Document {
    /// The reference planes of a family, in the order they were added.
    pub fn family_planes(&self, family: ElementId) -> Result<&[FamilyPlane]> {
        Ok(&self.family_record(family)?.planes)
    }
}

impl Transaction<'_> {
    pub fn add_family_plane(&mut self, family: ElementId, plane: FamilyPlane) -> Result<()> {
        let mut planes = self.family_planes(family)?.to_vec();
        planes.push(plane);
        let solids = self.solids(family)?.to_vec();
        self.set_parts(family, planes, solids)
    }

    /// Says where a plane is. Everything tied to it follows.
    pub fn set_family_plane(&mut self, family: ElementId, index: usize, at: &str) -> Result<()> {
        let mut planes = self.family_planes(family)?.to_vec();
        planes.get_mut(index).ok_or_else(no_plane)?.at = at.into();
        let solids = self.solids(family)?.to_vec();
        self.set_parts(family, planes, solids)
    }

    /// Renames a plane, in the formulas that use it too.
    pub fn rename_family_plane(
        &mut self,
        family: ElementId,
        index: usize,
        name: &str,
    ) -> Result<()> {
        let (mut planes, solids) = self.without_plane(family, index, name)?;
        planes[index].name = name.into();
        self.set_parts(family, planes, solids)
    }

    /// Takes a plane away. What was tied to it stays where the plane was, and
    /// still follows any parameters that the plane did.
    pub fn remove_family_plane(&mut self, family: ElementId, index: usize) -> Result<()> {
        let planes = self.family_planes(family)?;
        let at = planes.get(index).ok_or_else(no_plane)?.at.trim();
        let simple = at.chars().all(|c| c.is_alphanumeric() || "_. ".contains(c));
        let at = if simple { at.into() } else { format!("({at})") };
        let (mut planes, solids) = self.without_plane(family, index, &at)?;
        planes.remove(index);
        self.set_parts(family, planes, solids)
    }

    /// Moves a plane by hand. One that follows a length changes that length, in
    /// the type given, and takes everything else that uses it along.
    pub fn move_family_plane(
        &mut self,
        family: ElementId,
        type_id: ElementId,
        index: usize,
        to: f64,
    ) -> Result<()> {
        let planes = self.family_planes(family)?;
        let plane = planes.get(index).ok_or_else(no_plane)?;
        let refuse = |why: String| Err(Error::InvalidValue(why));
        let before = self.part_symbols(family, &planes[..index])?;
        let formula = Formula::parse_in_family(&plane.at, &before, DataType::Length)?;
        let mut uses = formula.references().into_iter();
        let Some(length) = uses.next() else {
            return self.set_family_plane(family, index, &format!("{to}"));
        };
        let known = before.iter().find(|s| s.id == length);
        let known = known.filter(|s| s.data_type == DataType::Length);
        let own = plane_of(length, index).is_none();
        let Some(known) = known.filter(|_| own && uses.next().is_none()) else {
            return refuse(format!(
                "{:?} is at {}, which has no one length to change: change the formula instead",
                plane.name, plane.at
            ));
        };
        let cache = RefCell::default();
        let read = |value| match value {
            Value::Length(v) => Ok(v),
            _ => Err(Error::Formula("the result is not a length".into())),
        };
        let at = |v: f64| {
            let value = formula.evaluate(DataType::Length, &|_| Ok(Value::Length(v)))?;
            read(value)
        };
        let now = read(self.part_value(type_id, None, 200.0, length, &cache)?)?;
        let slope = at(now + 1.0)? - at(now)?;
        // To a thousandth of a millimetre, past which is only rounding.
        let wanted = ((now + (to - at(now)?) / slope) * 1000.0).round() / 1000.0;
        if !wanted.is_finite() || (at(wanted)? - to).abs() > 0.01 {
            return refuse(format!(
                "no {} would put {:?} there",
                known.name, plane.name
            ));
        }
        if now > 0.0 && wanted <= 0.0 {
            return refuse(format!("{} has to be more than nothing", known.name));
        }
        let value = Value::Length(wanted);
        match length {
            WIDTH => self.set_parameter(type_id, BuiltIn::Width, value)?,
            HEIGHT => self.set_parameter(type_id, BuiltIn::Height, value)?,
            id if self.user_parameter(id).is_err() => {
                return refuse(format!(
                    "{:?} follows the wall that this is placed in",
                    plane.name
                ));
            }
            id if self.formula(id)?.is_some() => {
                return refuse(format!(
                    "{:?} follows {}, which has a formula",
                    plane.name, known.name
                ));
            }
            id if self.parameter_scope(id)? == ParameterScope::Instance => {
                self.set_parameter_default(id, value)?;
            }
            id => self.set_parameter(type_id, id, value)?,
        }
        self.check_family(family)
    }

    /// The planes and parts of a family, with something else written wherever
    /// their formulas use one of the planes.
    fn without_plane(
        &self,
        family: ElementId,
        index: usize,
        instead: &str,
    ) -> Result<(Vec<FamilyPlane>, Vec<Solid>)> {
        let old = self.family_planes(family)?;
        if index >= old.len() {
            return Err(no_plane());
        }
        let symbols = self.part_symbols(family, old)?;
        let swap = |text: &mut String, kind| -> Result<()> {
            *text = Formula::swapped(text, &symbols, kind, stand_in(index), instead)?;
            Ok(())
        };
        let (mut planes, mut solids) = (old.to_vec(), self.solids(family)?.to_vec());
        for plane in &mut planes[index + 1..] {
            swap(&mut plane.at, DataType::Length)?;
        }
        for solid in &mut solids {
            for text in solid.shape.formulas_mut() {
                swap(text, DataType::Length)?;
            }
            if !solid.visible.trim().is_empty() {
                swap(&mut solid.visible, DataType::YesNo)?;
            }
        }
        Ok((planes, solids))
    }

    /// Replaces the planes and parts of a family together.
    pub(crate) fn set_parts(
        &mut self,
        family: ElementId,
        planes: Vec<FamilyPlane>,
        solids: Vec<Solid>,
    ) -> Result<()> {
        let mut record = self.family_record(family)?.clone();
        if record.kind == FamilyKind::System {
            return Err(Error::Locked(format!("system family {:?}", record.name)));
        }
        for (i, plane) in planes.iter().enumerate() {
            check_name(&plane.name)?;
            if !is_referable(&plane.name) {
                return Err(Error::InvalidName(plane.name.clone()));
            }
            let before = self.part_symbols(family, &planes[..i])?;
            if before.iter().any(|s| s.name == plane.name) {
                return Err(Error::DuplicateName(plane.name.clone()));
            }
            Formula::parse_in_family(&plane.at, &before, DataType::Length)
                .map_err(|e| e.within(&plane.name))?;
        }
        let symbols = self.part_symbols(family, &planes)?;
        for solid in &solids {
            check_name(&solid.name)?;
            if !solid.part.is_empty() && self.part_style(record.category, &solid.part).is_none() {
                return Err(Error::InvalidValue(format!(
                    "{} has no subcategory called {:?}",
                    record.category.name(),
                    solid.part
                )));
            }
            let is_one = |s: &Symbol| s.data_type == DataType::Material && s.name == solid.material;
            if !solid.material.is_empty() && !symbols.iter().any(is_one) {
                return Err(Error::InvalidValue(format!(
                    "the family has no material called {:?}",
                    solid.material
                )));
            }
            for text in solid.shape.formulas() {
                Formula::parse_in_family(text, &symbols, DataType::Length)
                    .map_err(|e| e.within(&solid.name))?;
            }
            if !solid.visible.trim().is_empty() {
                Formula::parse_in_family(&solid.visible, &symbols, DataType::YesNo)
                    .map_err(|e| e.within(&solid.name))?;
            }
        }
        self.check_words(family, &solids)?;
        (record.planes, record.solids) = (planes, solids);
        self.write(family, Some(Record::Family(record)));
        self.check_family(family)
    }
}

fn no_plane() -> Error {
    Error::InvalidValue("the family has no such plane".into())
}
