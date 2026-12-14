//! Copies of a group in a row or round a centre, which can be made more or
//! fewer afterwards.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::model::Record;
use crate::transaction::check_points;
use crate::{Document, ElementId, Error, Group, Point2, Result, Transaction, Transform};

/// The most there can be in an array.
pub const MOST_IN_ARRAY: u32 = 500;

/// How far it is from each in an array to the next.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ArrayStep {
    /// So far across and up.
    Row(Point2),
    /// So many degrees round a centre, anticlockwise.
    Ring(Point2, f64),
}

impl ArrayStep {
    /// From the first to the one so many after it.
    fn times(self, count: u32) -> Transform {
        let count = f64::from(count);
        match self {
            Self::Row(by) => Transform::translation(by.x * count, by.y * count),
            Self::Ring(centre, degrees) => {
                Transform::rotation(centre, (degrees * count).to_radians())
            }
        }
    }

    fn scaled(self, by: f64) -> Self {
        match self {
            Self::Row(p) => Self::Row(Point2::new(p.x * by, p.y * by)),
            Self::Ring(centre, degrees) => Self::Ring(centre, degrees * by),
        }
    }

    fn check(self) -> Result<()> {
        let (point, moves) = match self {
            Self::Row(by) => (by, by.x != 0.0 || by.y != 0.0),
            Self::Ring(centre, degrees) => (centre, degrees.is_finite() && degrees != 0.0),
        };
        check_points(&[point])?;
        match moves {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "an array needs some distance between its copies".into(),
            )),
        }
    }
}

/// What stays as it is when the number in an array changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrayKeeps {
    /// How far it is from each to the next.
    #[default]
    Step,
    /// Where the last one is.
    Whole,
    /// Going all the way round.
    Circle,
}

/// A group's place in an array.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InArray {
    /// Shared by all in the same array, and no others.
    pub(crate) set: u64,
    pub nth: u32,
    pub step: ArrayStep,
    pub keeps: ArrayKeeps,
}

impl InArray {
    pub(crate) fn check(&self) -> Result<()> {
        self.step.check()
    }

    /// Moves what it says of where the others are.
    pub(crate) fn carry(&mut self, by: &Transform) {
        match &mut self.step {
            ArrayStep::Row(step) => {
                let (from, to) = (by.apply(Point2::new(0.0, 0.0)), by.apply(*step));
                *step = Point2::new(to.x - from.x, to.y - from.y);
            }
            ArrayStep::Ring(centre, degrees) => {
                *centre = by.apply(*centre);
                if by.is_mirrored() {
                    *degrees = -*degrees;
                }
            }
        }
    }
}

impl Document {
    /// All the groups in the same array as a group, in order. Empty if it is in
    /// none.
    pub fn array_of(&self, group: ElementId) -> Vec<ElementId> {
        let Some(set) = self.group(group).ok().and_then(|g| g.array).map(|a| a.set) else {
            return vec![];
        };
        let all = self.groups().filter_map(|(id, g)| Some((g.array?, id)));
        let mut all: Vec<_> = all
            .filter(|(a, _)| a.set == set)
            .map(|(a, id)| (a.nth, id))
            .collect();
        all.sort_unstable();
        all.into_iter().map(|(_, id)| id).collect()
    }

    /// Whether elements could go into an array that stays one.
    pub fn can_group(&self, ids: &BTreeSet<ElementId>) -> bool {
        let Ok(members) = self.collect_members(ids) else {
            return false;
        };
        let taken = || members.iter().filter_map(|id| self.group_of(*id));
        let on_level = members.iter().any(|id| self.base_level(*id).is_some());
        on_level && (taken().next().is_none() || self.whole_group(&members).is_some())
    }

    /// The group that elements are all of, if it is in no array yet.
    fn whole_group(&self, members: &BTreeSet<ElementId>) -> Option<ElementId> {
        let id = self.group_of(*members.first()?)?;
        let group = self.group(id).ok()?;
        (group.members() == members && group.array.is_none()).then_some(id)
    }
}

impl Transaction<'_> {
    /// Makes elements a group, unless they are one, with copies of it at equal
    /// steps. Returns the elements that were added.
    pub fn create_array(
        &mut self,
        ids: &BTreeSet<ElementId>,
        step: ArrayStep,
        count: u32,
        keeps: ArrayKeeps,
    ) -> Result<Vec<ElementId>> {
        step.check()?;
        check_count(count)?;
        let members = self.collect_members(ids)?;
        let first = match self.whole_group(&members) {
            Some(group) => group,
            None => {
                let kinds = self.group_kinds();
                let names: Vec<_> = kinds.iter().filter_map(|k| self.name(*k).ok()).collect();
                let mut free = (1..).map(|n| format!("Array {n}"));
                let name = free.find(|n| !names.contains(&n.as_str()));
                self.create_group(&name.expect("numbers do not run out"), ids)?
            }
        };
        let mut group = self.group(first)?.clone();
        group.array = Some(InArray {
            set: first.number(),
            nth: 0,
            step,
            keeps,
        });
        self.write(first, Some(Record::Group(group)));
        self.lay_out(first, step, count)
    }

    /// Makes an array have more copies in it, or fewer. `group` is any of them.
    /// Those that were moved by themselves go back into line.
    pub fn set_array_count(&mut self, group: ElementId, count: u32) -> Result<Vec<ElementId>> {
        check_count(count)?;
        let all = self.array_of(group);
        let (Some(first), Some(last)) = (all.first(), all.last()) else {
            return Err(Error::InvalidValue("that is not in an array".into()));
        };
        let place = |id: &ElementId| self.group(*id).ok()?.array;
        let (Some(from), Some(to)) = (place(first), place(last)) else {
            return Err(Error::InvalidValue("that is not in an array".into()));
        };
        let steps = f64::from((to.nth - from.nth).max(1));
        let step = match (from.keeps, from.step) {
            (ArrayKeeps::Whole, step) => step.scaled(steps / f64::from(count - 1)),
            (ArrayKeeps::Circle, ArrayStep::Ring(centre, degrees)) => {
                ArrayStep::Ring(centre, 360.0 / f64::from(count) * degrees.signum())
            }
            (_, step) => step,
        };
        self.lay_out(*first, step, count)
    }

    /// Puts every copy of an array where it goes, after its first.
    fn lay_out(&mut self, first: ElementId, step: ArrayStep, count: u32) -> Result<Vec<ElementId>> {
        let all = self.array_of(first);
        let source = self.group(first)?.clone();
        let place = source
            .array
            .ok_or(Error::InvalidValue("that is not in an array".into()))?;
        for extra in all.iter().skip(count as usize) {
            for member in self.group(*extra)?.whole() {
                if self.instance(member).is_ok() {
                    self.delete(member)?;
                }
            }
        }
        let mut made = vec![];
        for nth in 0..count {
            let mut goes = Group {
                array: Some(InArray { nth, step, ..place }),
                ..source.clone()
            };
            let by = step.times(nth);
            by.carry(&mut goes.position, &mut goes.rotation, &mut goes.mirrored);
            match all.get(nth as usize) {
                Some(id) => {
                    let now = self.group(*id)?.clone();
                    let off =
                        (now.position.x - goes.position.x).hypot(now.position.y - goes.position.y);
                    let turned = (now.rotation - goes.rotation).sin().abs()
                        + (now.rotation - goes.rotation).cos()
                        - 1.0;
                    let same = off < 1e-6 && turned.abs() < 1e-9 && now.mirrored == goes.mirrored;
                    if !same {
                        self.transform(&now.whole(), &now.transform_to(&goes))?;
                    }
                    (goes.members, goes.written) = (now.members, now.written);
                    goes.numbers = now.numbers;
                    goes.level = now.level;
                    self.write(*id, Some(Record::Group(goes)));
                }
                None => {
                    self.copy_members(first, &mut goes)?;
                    made.extend(goes.members.iter().copied());
                    self.add(Record::Group(goes));
                }
            }
        }
        Ok(made)
    }
}

fn check_count(count: u32) -> Result<()> {
    match (2..=MOST_IN_ARRAY).contains(&count) {
        true => Ok(()),
        false => Err(Error::InvalidValue(format!(
            "an array has from 2 to {MOST_IN_ARRAY} in it"
        ))),
    }
}
