//! Dimensions that hold what they measure: at a distance, or equally spaced.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::{Dimension, Record, Shape};
use crate::{
    DimensionShape, Document, ElementId, Error, Line2, Point2, Reference, Result, Transaction,
};

/// Nearer than this is as good as there.
const CLOSE: f64 = 0.01;

/// A distance that stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lock {
    pub between: [Reference; 2],
    pub length: f64,
    /// The global parameter that says how long it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<ElementId>,
}

impl Lock {
    pub(crate) fn is_between(&self, [a, b]: [Reference; 2]) -> bool {
        self.between == [a, b] || self.between == [b, a]
    }
}

fn refuse<T>(why: &str) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}

fn dot(p: Point2, way: (f64, f64)) -> f64 {
    p.x * way.0 + p.y * way.1
}

/// The way to measure that is square to a line.
fn across(line: Line2) -> (f64, f64) {
    let (x, y) = line.direction_at(0.0);
    (-y, x)
}

impl Document {
    pub(crate) fn dimension(&self, id: ElementId) -> Result<&Dimension> {
        match &self.instance(id)?.shape {
            Shape::Dimension(dimension) => Ok(dimension),
            _ => Err(wrong_kind(id, "dimension")),
        }
    }

    /// A dimension as it is now, and which of its lengths are locked.
    pub(crate) fn held(&self, d: &Dimension, shape: DimensionShape) -> DimensionShape {
        let is_locked = |w: &[Reference]| d.locks.iter().any(|l| l.is_between([w[0], w[1]]));
        DimensionShape {
            locked: shape.references.windows(2).map(is_locked).collect(),
            is_equal: d.equal,
            says_equal: d.equal && d.says_equal,
            ..shape
        }
    }
}

/// Where something is in plan, so that two places of it can be compared. `find`
/// gives the records of either time.
fn place<'a>(id: ElementId, find: &impl Fn(ElementId) -> Option<&'a Record>) -> Option<Point2> {
    let Some(Record::Instance(i)) = find(id) else {
        return None;
    };
    match &i.shape {
        Shape::Wall(wall) => Some(wall.line.start),
        Shape::Grid(grid) => Some(grid.line.start),
        Shape::Plane(plane) => Some(plane.line.start),
        Shape::Opening(opening) => match find(opening.host) {
            Some(Record::Instance(host)) => match &host.shape {
                Shape::Wall(wall) => {
                    let (from, (x, y)) = (wall.line.start, wall.line.direction_at(0.0));
                    let along = opening.along;
                    Some(Point2::new(from.x + x * along, from.y + y * along))
                }
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

impl Transaction<'_> {
    /// Keeps one length of a dimension as it is now, or lets it go.
    pub fn lock_dimension(
        &mut self,
        id: ElementId,
        between: [Reference; 2],
        on: bool,
    ) -> Result<()> {
        let mut d = self.dimension(id)?.clone();
        d.locks.retain(|l| !l.is_between(between));
        if on {
            if d.equal {
                return refuse("these are kept equally spaced, so one length cannot be locked");
            }
            let [a, b] = between;
            if !between.iter().all(|r| d.references.contains(r)) {
                return Err(Error::NotFound(id));
            }
            if a.element == b.element {
                return refuse("both ends of that length belong to the same thing");
            }
            let Some([from, to]) = self.places(between)? else {
                return refuse("there is nothing to measure between");
            };
            let length = (to - from).abs();
            d.locks.push(Lock {
                between,
                length,
                by: None,
            });
        }
        self.put_dimension(id, d)
    }

    /// Spaces everything that a dimension measures equally between the first
    /// and the last, and keeps it that way, or stops doing so.
    pub fn space_equally(&mut self, id: ElementId, on: bool) -> Result<()> {
        let mut d = self.dimension(id)?.clone();
        d.equal = on;
        if on {
            let shape = self.measure(&d.references, d.at, None);
            let shape = shape.filter(|s| s.references.len() > 2);
            let Some(shape) = shape else {
                return refuse("equal spacing needs a dimension with two lengths or more");
            };
            // From here on they stay in this order.
            d.references = shape.references;
            d.locks.clear();
        }
        self.put_dimension(id, d)
    }

    pub(crate) fn put_dimension(&mut self, id: ElementId, dimension: Dimension) -> Result<()> {
        self.update_instance(id, |i| i.shape = Shape::Dimension(dimension))
    }

    /// How far along the way square to the first of them two references are.
    /// `None` if one of them is not there to measure to.
    fn places(&self, between: [Reference; 2]) -> Result<Option<[f64; 2]>> {
        let [Some(a), Some(b)] = between.map(|r| self.reference_line(r, None)) else {
            return Ok(None);
        };
        let way = across(a);
        let (x, y) = b.direction_at(0.0);
        if (x * way.0 + y * way.1).abs() > 1e-4 {
            return refuse(
                "a locked or equally spaced dimension would no longer have parallel things to measure",
            );
        }
        Ok(Some([dot(a.start, way), dot(b.start, way)]))
    }

    /// Moves what dimensions hold so that they are true again.
    pub(crate) fn settle_dimensions(&mut self) -> Result<()> {
        self.drive_dimensions()?;
        let holding = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Dimension(d) if d.equal || !d.locks.is_empty() => Some(d.clone()),
            _ => None,
        });
        let holding: Vec<_> = holding.collect();
        if holding.is_empty() {
            return Ok(());
        }
        // Where everything was before this edit.
        let touched: BTreeMap<_, _> = self.touched().collect();
        let find = |id: ElementId| match touched.get(&id) {
            Some(before) => *before,
            None => self.record(id).ok(),
        };
        let held = holding.iter().flat_map(|d| &d.references);
        let before: BTreeMap<_, _> = held
            .filter_map(|r| Some((r.element, place(r.element, &find)?)))
            .collect();
        let was_there: BTreeSet<_> = before.keys().copied().collect();
        // What was moved on purpose, which way across being settled when asked.
        let now = |id: ElementId| self.record(id).ok();
        let shifts: BTreeMap<_, _> = was_there
            .iter()
            .filter_map(|id| {
                let (was, is) = (before[id], place(*id, &now)?);
                Some((*id, Point2::new(is.x - was.x, is.y - was.y)))
            })
            .collect();
        let stays = |t: &Self, id: ElementId, way: (f64, f64)| {
            // What is new has no place of its own yet.
            let is_moved = shifts.get(&id).is_some_and(|s| dot(*s, way).abs() > CLOSE);
            is_moved || t.is_pinned(id)
        };

        let mut moved = BTreeSet::new();
        let count: usize = holding
            .iter()
            .map(|d| d.locks.len() + d.references.len())
            .sum();
        for _ in 0..count + 4 {
            let mut is_true = true;
            for d in &holding {
                for lock in &d.locks {
                    let [a, b] = lock.between;
                    let Some([from, to]) = self.places(lock.between)? else {
                        continue;
                    };
                    if ((to - from).abs() - lock.length).abs() <= CLOSE {
                        continue;
                    }
                    is_true = false;
                    let Some(line) = self.reference_line(a, None) else {
                        continue;
                    };
                    let way = across(line);
                    // On the side that it was, even if it has been passed.
                    let was = [a, b].map(|r| before.get(&r.element).map(|p| dot(*p, way)));
                    let gap = match was {
                        [Some(a), Some(b)] if (b - a).abs() > 1.0 => b - a,
                        _ => to - from,
                    };
                    let wanted = lock.length.copysign(gap);
                    let free = [b, a].map(|r| r.element);
                    let mut free = free.into_iter().filter(|id| !stays(self, *id, way));
                    let first = free.next();
                    // Rather one that has not been moved for another already.
                    let mover = match free.next() {
                        Some(other) if first.is_some_and(|id| moved.contains(&id)) => Some(other),
                        _ => first,
                    };
                    let Some(mover) = mover else {
                        return refuse(
                            "a locked dimension holds that where it is. Unlock it first, \
                             or unpin what is at its other end",
                        );
                    };
                    let by = wanted - (to - from);
                    let by = if mover == b.element { by } else { -by };
                    self.shove(mover, way, by)?;
                    moved.insert(mover);
                }
                if d.equal && self.spread(d, &stays)? {
                    is_true = false;
                }
            }
            if is_true {
                return Ok(());
            }
        }
        refuse("locked and equally spaced dimensions cannot all be kept at once")
    }

    /// Spaces equally what is between the first and last of a dimension, and
    /// gives whether anything had to move.
    fn spread(
        &mut self,
        d: &Dimension,
        stays: &impl Fn(&Self, ElementId, (f64, f64)) -> bool,
    ) -> Result<bool> {
        let there = d.references.iter();
        let there: Vec<_> = there
            .filter(|r| self.reference_line(**r, None).is_some())
            .copied()
            .collect();
        let (Some(first), Some(last)) = (there.first(), there.last()) else {
            return Ok(false);
        };
        let mut has_moved = false;
        let gaps = there.len() - 1;
        for (i, reference) in there.iter().enumerate().take(gaps).skip(1) {
            let Some([from, to]) = self.places([*first, *last])? else {
                return Ok(has_moved);
            };
            let Some([_, is]) = self.places([*first, *reference])? else {
                continue;
            };
            let by = from + (to - from) * i as f64 / gaps as f64 - is;
            let line = self.reference_line(*first, None);
            let Some(way) = line.map(across).filter(|_| by.abs() > CLOSE) else {
                continue;
            };
            let id = reference.element;
            if stays(self, id, way) {
                return refuse(
                    "a dimension keeps that equally spaced. Move what is at either end of it, \
                     or turn off its equal spacing first",
                );
            }
            self.shove(id, way, by)?;
            has_moved = true;
        }
        Ok(has_moved)
    }

    /// Moves something for a dimension, with the group that it is in.
    fn shove(&mut self, id: ElementId, way: (f64, f64), by: f64) -> Result<()> {
        let mut ids = BTreeSet::from([id]);
        if let Some(group) = self.group_of(id) {
            ids.extend(self.group(group)?.members());
            ids.insert(group);
        }
        self.move_joined(&ids, way.0 * by, way.1 * by)
    }
}
