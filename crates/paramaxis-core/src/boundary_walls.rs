//! Room lines and the boundaries of areas that follow the walls they run along
//! or stop at.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::follow::{EdgeWall, gap, lies_on, same_way};
use crate::geometry::MIN_SIZE;
use crate::model::{Record, Separator, Shape};
use crate::transaction::Transaction;
use crate::{Document, ElementId, Point2, Result, WallGeometry};

/// How near ends are that are in the same place.
const JOINED: f64 = 1.0;
/// How far above its level walls have to be for a line to follow them.
const ABOVE: f64 = 100.0;

/// The walls that a line keeps to.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct LineWalls {
    /// The one that it runs along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<EdgeWall>,
    /// Those that its ends are in or on.
    #[serde(default, skip_serializing_if = "is_neither")]
    pub ends: [Option<EdgeWall>; 2],
}

fn is_neither(ends: &[Option<EdgeWall>; 2]) -> bool {
    ends.iter().all(Option::is_none)
}

impl LineWalls {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    pub fn all(&self) -> impl Iterator<Item = EdgeWall> {
        [self.along, self.ends[0], self.ends[1]]
            .into_iter()
            .flatten()
    }

    fn retain(&mut self, keep: impl Fn(&EdgeWall) -> bool) {
        for wall in [&mut self.along].into_iter().chain(&mut self.ends) {
            *wall = wall.filter(&keep);
        }
    }
}

/// Whether a place is not past the ends of a wall.
fn is_beside(wall: &WallGeometry, at: Point2) -> bool {
    let line = wall.centerline;
    let (along, spare) = (line.distance_along(at), wall.width + JOINED);
    along >= -spare && along <= line.length() + spare
}

impl Document {
    /// The walls that a room line or the boundary of an area follows: the one
    /// that it runs along, and those that it ends at.
    pub fn separator_walls(&self, id: ElementId) -> Vec<ElementId> {
        let walls = self.separator(id).map(|s| s.walls).unwrap_or_default();
        let walls: BTreeSet<_> = walls.all().map(|w| w.wall).collect();
        walls.into_iter().collect()
    }

    fn separator(&self, id: ElementId) -> Option<&Separator> {
        match self.record(id).ok()? {
            Record::Instance(i) => match &i.shape {
                Shape::Separator(s) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// The walls beside a line or at its ends, as it is now.
    fn walls_by(&self, separator: &Separator, walls: &[(ElementId, WallGeometry)]) -> LineWalls {
        let line = separator.line;
        let Ok(level) = self.elevation(separator.level) else {
            return LineWalls::default();
        };
        let here =
            |w: &WallGeometry| w.base_elevation <= level + ABOVE && w.top_elevation > level + ABOVE;
        let walls = || walls.iter().filter(|(_, w)| here(w));
        let off = |w: &WallGeometry, at| w.centerline.left_of(at).abs();
        let middle = line.at(line.length() / 2.0);
        let along = walls().filter(|(_, w)| {
            let its = w.centerline.at(w.centerline.length() / 2.0);
            let past = line.distance_along(its);
            let overlaps = is_beside(w, middle) || past >= 0.0 && past <= line.length();
            off(w, middle) <= w.width / 2.0 + JOINED && overlaps
        });
        let along =
            along.filter_map(|(id, w)| Some((off(w, middle), EdgeWall::beside(*id, w, line)?)));
        let along = along.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, w)| w);
        let ends = [line.start, line.end].map(|at| {
            let met = walls().filter(|(_, w)| {
                off(w, at) <= w.width / 2.0 + JOINED
                    && is_beside(w, at)
                    && line.crossing(w.centerline, at).is_some()
            });
            let met = met.min_by(|(_, a), (_, b)| off(a, at).total_cmp(&off(b, at)));
            met.map(|(id, w)| EdgeWall::at(*id, w, at))
        });
        LineWalls { along, ends }
    }
}

impl Transaction<'_> {
    /// Takes lines along with the walls that they follow, and has those that
    /// were drawn or changed follow whatever walls they are at now.
    pub(crate) fn settle_lines(&mut self) -> Result<()> {
        let mut drawn = vec![];
        for (id, before) in self.touched() {
            let Some(now) = self.separator(id) else {
                continue;
            };
            let same = before.is_some_and(|r| match r {
                Record::Instance(i) => {
                    matches!(&i.shape, Shape::Separator(s) if s.line == now.line && s.level == now.level)
                }
                _ => false,
            });
            if !same {
                drawn.push(id);
            }
        }
        if self.walls_changed() {
            self.move_lines(&drawn.iter().copied().collect())?;
        }
        if drawn.is_empty() {
            return Ok(());
        }
        let walls: Vec<_> = self
            .walls()
            .filter_map(|id| Some((id, self.wall_geometry(id).ok()?)))
            .collect();
        for id in drawn {
            let separator = self.separator(id).cloned();
            let Some(separator) = separator else {
                continue;
            };
            let found = self.walls_by(&separator, &walls);
            if found != separator.walls {
                self.update_separator(id, |s| s.walls = found)?;
            }
        }
        Ok(())
    }

    fn update_separator(
        &mut self,
        id: ElementId,
        change: impl FnOnce(&mut Separator),
    ) -> Result<()> {
        self.update_instance(id, |i| {
            if let Shape::Separator(s) = &mut i.shape {
                change(s);
            }
        })
    }

    fn move_lines(&mut self, drawn: &BTreeSet<ElementId>) -> Result<()> {
        // Those that were changed by hand count as they are now, and stay.
        let mut all = BTreeMap::new();
        for (id, i) in self.instances() {
            if let Shape::Separator(s) = &i.shape {
                all.insert(id, (s.clone(), i.pinned || drawn.contains(&id)));
            }
        }
        if all.is_empty() {
            return Ok(());
        }
        for (id, (separator, _)) in &mut all {
            let before = separator.walls;
            separator.walls.retain(|w| self.wall(w.wall).is_ok());
            if separator.walls != before {
                let walls = separator.walls;
                self.update_separator(*id, |s| s.walls = walls)?;
            }
        }
        let geometry = |w: EdgeWall| self.wall_geometry(w.wall).ok();
        // Lines that are beside a wall go where that has gone.
        let mut moved = BTreeMap::new();
        for (id, (separator, stays)) in &all {
            let Some(along) = separator.walls.along.filter(|_| !stays) else {
                continue;
            };
            let Some(to) = geometry(along).map(|w| along.line(&w)) else {
                continue;
            };
            if to.is_arc() || lies_on(separator.line, to) {
                continue;
            }
            let to = if same_way(separator.line, to) {
                to
            } else {
                to.reversed()
            };
            moved.insert(*id, to);
        }
        let mut changed = vec![];
        for (id, (separator, stays)) in &all {
            if *stays {
                continue;
            }
            let old = separator.line;
            let own = moved.get(id);
            let line = own.copied().unwrap_or(old);
            let mut new = old;
            for (end, at) in [old.start, old.end].into_iter().enumerate() {
                // Where it met another boundary, it still does.
                let others: Vec<_> = match own {
                    Some(_) => all.keys().collect(),
                    None => moved.keys().collect(),
                };
                let mate = others.into_iter().filter(|o| *o != id).find_map(|o| {
                    let other = &all[o].0;
                    let ends = [other.line.start, other.line.end];
                    let meets = other.level == separator.level
                        && other.scheme == separator.scheme
                        && ends.iter().any(|e| gap(*e, at) <= JOINED);
                    let other = moved.get(o).copied().unwrap_or(other.line);
                    meets.then(|| line.crossing(other, at)).flatten()
                });
                let wall = || {
                    let held = separator.walls.ends[end]?;
                    let wall = geometry(held)?;
                    let to = held.line(&wall);
                    if own.is_none() && to.left_of(at).abs() <= 0.01 {
                        return None;
                    }
                    line.crossing(to, at).filter(|p| is_beside(&wall, *p))
                };
                let kept = || own.map(|l| l.at(l.distance_along(at)));
                if let Some(to) = mate.or_else(wall).or_else(kept) {
                    match end {
                        0 => new.start = to,
                        _ => new.end = to,
                    }
                }
            }
            if new != old {
                // It stays as it was if the walls have left it no room.
                if new.length() < MIN_SIZE || !same_way(old, new) {
                    return Ok(());
                }
                changed.push((*id, new));
            }
        }
        for (id, line) in changed {
            self.update_separator(id, |s| s.line = line)?;
        }
        Ok(())
    }
}
