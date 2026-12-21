//! Edges of floors, ceilings and roofs that follow the walls they were picked
//! from.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::{Record, Shaft, Shape, Slab};
use crate::transaction::Transaction;
use crate::{Boundary, Document, ElementId, Line2, Point2, Result, WallGeometry};

/// Closer than this is in the same place.
const SAME: f64 = 0.01;
/// How far apart the ends of a picked line and of an edge may be.
const JOINED: f64 = 1.0;

/// Where an edge is beside a wall.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct EdgeWall {
    pub wall: ElementId,
    /// Whether it goes by the face to the left of the wall's line.
    pub left: bool,
    /// How far it is to the left of that face.
    pub out: f64,
}

/// Both faces of a wall, the one to the left of its line first, each running
/// the way that the line does.
fn faces(wall: &WallGeometry) -> [Line2; 2] {
    let line = wall.location_line;
    let along = |face: Line2| {
        let (dx, dy) = (line.end.x - line.start.x, line.end.y - line.start.y);
        let (x, y) = (face.end.x - face.start.x, face.end.y - face.start.y);
        match dx * x + dy * y < 0.0 {
            true => face.reversed(),
            false => face,
        }
    };
    let [a, b] = [wall.exterior_face, wall.interior_face].map(along);
    let how_left = |face: Line2| line.left_of(face.at(face.length() / 2.0));
    match how_left(a) > how_left(b) {
        true => [a, b],
        false => [b, a],
    }
}

pub(crate) fn gap(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Whether one goes the same way as another between its ends.
pub(crate) fn same_way(a: Line2, b: Line2) -> bool {
    let chord = |l: Line2| (l.end.x - l.start.x, l.end.y - l.start.y);
    let ((ax, ay), (bx, by)) = (chord(a), chord(b));
    ax * bx + ay * by > 0.0
}

/// Whether all of a line is on another, continued past its ends.
pub(crate) fn lies_on(line: Line2, on: Line2) -> bool {
    let places = [line.start, line.at(line.length() / 2.0), line.end];
    places.iter().all(|p| on.left_of(*p).abs() <= SAME)
}

impl EdgeWall {
    /// For a line that runs beside a wall, if it does.
    pub(crate) fn beside(id: ElementId, wall: &WallGeometry, line: Line2) -> Option<Self> {
        let all = faces(wall).into_iter().zip([true, false]);
        let all = all.map(|(face, left)| Self {
            wall: id,
            left,
            out: face.left_of(line.start),
        });
        let nearest = all.min_by(|a, b| a.out.abs().total_cmp(&b.out.abs()))?;
        lies_on(line, nearest.line(wall)).then_some(nearest)
    }

    /// For a place in or on a wall.
    pub(crate) fn at(id: ElementId, wall: &WallGeometry, at: Point2) -> Self {
        Self {
            wall: id,
            left: true,
            out: faces(wall)[0].left_of(at),
        }
    }

    /// The line that it keeps to, though not where that ends.
    pub(crate) fn line(self, wall: &WallGeometry) -> Line2 {
        faces(wall)[usize::from(!self.left)].offset_left(self.out)
    }
}

/// One loop of a boundary, with all that is known of each of its edges.
#[derive(Default, Clone)]
struct Refit {
    points: Vec<Point2>,
    slopes: Vec<Option<f64>>,
    bulges: Vec<f64>,
    walls: Vec<Option<EdgeWall>>,
}

impl Refit {
    fn edges(&self) -> Vec<Line2> {
        let next = self.points.iter().cycle().skip(1);
        let edges = self.points.iter().zip(next).zip(&self.bulges);
        edges
            .map(|((a, b), bulge)| Line2::arc(*a, *b, *bulge))
            .collect()
    }

    /// Puts edges on other lines, with the rest growing or shrinking to meet
    /// them. `None` if that leaves nothing sensible.
    fn onto(self, lines: &[Option<Line2>]) -> Option<Self> {
        let old = self.edges();
        let count = old.len();
        let new = old.iter().zip(lines).map(|(old, new)| match new {
            Some(new) if !same_way(*old, *new) => new.reversed(),
            Some(new) => *new,
            None => *old,
        });
        let new: Vec<_> = new.collect();
        let corner = |i: usize| {
            let (at, before) = (self.points[i], (i + count - 1) % count);
            if lines[i].is_none() && lines[before].is_none() {
                return Some([at, at]);
            }
            let (a, b) = (new[before], new[i]);
            if let Some(meet) = a.crossing(b, at) {
                return Some([meet, meet]);
            }
            if a.is_arc() || b.is_arc() {
                return None;
            }
            // In line with each other before, and now perhaps side by side.
            Some([a, b].map(|l| l.at(l.distance_along(at))))
        };
        let corners = (0..count).map(corner).collect::<Option<Vec<_>>>()?;
        let mut refit = Self::default();
        let mut add = |at, slope, bulge, wall| {
            refit.points.push(at);
            refit.slopes.push(slope);
            refit.bulges.push(bulge);
            refit.walls.push(wall);
        };
        for i in 0..count {
            let [from, start] = corners[i];
            let end = corners[(i + 1) % count][0];
            let line = new[i].with_end(0, start).with_end(1, end);
            if gap(start, end) < JOINED || !same_way(old[i], line) {
                return None;
            }
            if gap(from, start) > SAME {
                add(from, None, 0.0, None);
            }
            add(start, self.slopes[i], line.bulge, self.walls[i]);
        }
        Some(refit)
    }
}

/// Loops of edges, any of which may follow a wall.
fn refits_of(
    loops: &[crate::Loop],
    slopes: &[Vec<Option<f64>>],
    bulges: &[Vec<f64>],
    walls: &[Vec<Option<EdgeWall>>],
) -> Vec<Refit> {
    let loops = loops.iter().enumerate().map(|(i, points)| Refit {
        slopes: (slopes.get(i).cloned()).unwrap_or(vec![None; points.len()]),
        bulges: (bulges.get(i).cloned()).unwrap_or(vec![0.0; points.len()]),
        walls: (walls.get(i).cloned()).unwrap_or(vec![None; points.len()]),
        points: points.clone(),
    });
    loops.collect()
}

/// Changes or forgets which walls edges follow.
fn refollow(walls: &mut Vec<Vec<Option<EdgeWall>>>, to: impl Fn(EdgeWall) -> Option<EdgeWall>) {
    for wall in walls.iter_mut().flatten() {
        *wall = wall.and_then(&to);
    }
    if walls.iter().flatten().all(Option::is_none) {
        walls.clear();
    }
}

impl Shaft {
    fn refits(&self) -> Vec<Refit> {
        refits_of(&self.loops, &[], &self.bulges, &self.walls)
    }
}

impl Slab {
    fn refits(&self) -> Vec<Refit> {
        let loops = self.loops.iter().enumerate().map(|(i, points)| Refit {
            slopes: (self.slopes.get(i).cloned()).unwrap_or(vec![None; points.len()]),
            bulges: (self.bulges.get(i).cloned()).unwrap_or(vec![0.0; points.len()]),
            walls: (self.walls.get(i).cloned()).unwrap_or(vec![None; points.len()]),
            points: points.clone(),
        });
        loops.collect()
    }

    /// Changes or forgets which walls its edges follow.
    pub fn refollow(&mut self, to: impl Fn(EdgeWall) -> Option<EdgeWall>) {
        for wall in self.walls.iter_mut().flatten() {
            *wall = wall.and_then(&to);
        }
        if self.walls.iter().flatten().all(Option::is_none) {
            self.walls.clear();
        }
    }
}

impl Document {
    /// The lines of the walls that edges follow, for those that are no longer on them.
    fn moved_lines(&self, refit: &Refit) -> Vec<Option<Line2>> {
        let moved = |(edge, wall): (Line2, &Option<EdgeWall>)| {
            let wall = (*wall)?;
            let line = wall.line(&self.wall_geometry(wall.wall).ok()?);
            (!lies_on(edge, line)).then_some(line)
        };
        refit
            .edges()
            .into_iter()
            .zip(&refit.walls)
            .map(moved)
            .collect()
    }

    /// What follows walls but has been left where it was because they left it
    /// no room: floors, ceilings, roofs, soffits and shafts that follow any of
    /// the walls given.
    pub fn left_behind(&self, walls: &BTreeSet<ElementId>) -> Vec<ElementId> {
        let stuck = |refits: Vec<Refit>| {
            refits.iter().any(|refit| {
                let lines = self.moved_lines(refit);
                lines.iter().any(Option::is_some) && refit.clone().onto(&lines).is_none()
            })
        };
        let follows = |edges: &[Vec<Option<EdgeWall>>]| {
            let mut all = edges.iter().flatten().flatten();
            all.any(|w| walls.contains(&w.wall))
        };
        let left = self.instances().filter(|(_, i)| match &i.shape {
            Shape::Slab(slab) => follows(&slab.walls) && stuck(slab.refits()),
            Shape::Shaft(shaft) => follows(&shaft.walls) && stuck(shaft.refits()),
            _ => false,
        });
        left.map(|(id, _)| id).collect()
    }

    /// The wall that each edge of each loop of a floor, ceiling or roof
    /// follows. Empty if none do.
    pub fn slab_walls(&self, slab: ElementId) -> Result<Vec<Vec<Option<ElementId>>>> {
        let walls = self.slab(slab)?.walls.iter();
        Ok(walls
            .map(|l| l.iter().map(|w| w.map(|w| w.wall)).collect())
            .collect())
    }
}

impl Transaction<'_> {
    /// Has edges follow the walls that they run beside, at the distance that
    /// they are now: each is given as it was picked, with its wall. Those that
    /// are not beside their wall, or are no longer edges, are left as they are.
    /// For floors, ceilings, roofs, soffits and shafts.
    pub fn follow_walls(&mut self, slab: ElementId, picked: &[(Line2, ElementId)]) -> Result<()> {
        let mut follows = vec![];
        let refits = match self.shaft(slab) {
            Ok(shaft) => shaft.refits(),
            Err(_) => self.slab(slab)?.refits(),
        };
        for refit in refits {
            let follow = |edge: Line2| {
                let is_it = |line: Line2| {
                    gap(line.start, edge.start) <= JOINED && gap(line.end, edge.end) <= JOINED
                };
                let mut picked = picked.iter();
                let found = picked.find(|(l, _)| is_it(*l) || is_it(l.reversed()));
                let wall = found?.1;
                EdgeWall::beside(wall, &self.wall_geometry(wall).ok()?, edge)
            };
            follows.push(refit.edges().into_iter().map(follow).collect());
        }
        if self.shaft(slab).is_ok() {
            return self.update_shaft(slab, |s| {
                refollow(&mut follows, Some);
                s.walls = follows;
            });
        }
        self.update_slab(slab, |s| {
            s.walls = follows;
            s.refollow(Some);
        })
    }

    /// Has each edge that runs the same way as one of some walls follow the
    /// nearest such, as if it had been picked along that wall. Gives how many do.
    pub fn follow_walls_beside(&mut self, slab: ElementId, walls: &[ElementId]) -> Result<usize> {
        let refits = match self.shaft(slab) {
            Ok(shaft) => shaft.refits(),
            Err(_) => self.slab(slab)?.refits(),
        };
        let mut picked = vec![];
        for edge in refits.iter().flat_map(|r| r.edges()) {
            let beside = walls.iter().filter_map(|w| {
                let found = EdgeWall::beside(*w, &self.wall_geometry(*w).ok()?, edge)?;
                Some((found.out.abs(), *w))
            });
            let nearest = beside.min_by(|a, b| a.0.total_cmp(&b.0));
            picked.extend(nearest.map(|(_, w)| (edge, w)));
        }
        self.follow_walls(slab, &picked)?;
        Ok(picked.len())
    }

    /// Whether any walls, or what they are made of, are not as they were.
    pub(crate) fn walls_changed(&self) -> bool {
        self.touched().any(|(id, before)| {
            let is_one = |record: &Record| match record {
                Record::Instance(i) => matches!(i.shape, Shape::Wall(_)),
                Record::Type(_) => true,
                _ => false,
            };
            before.is_some_and(is_one) || self.record(id).is_ok_and(is_one)
        })
    }

    /// Takes floors and the like along with the walls that their edges follow,
    /// if any of those have changed.
    pub(crate) fn settle_slabs(&mut self) -> Result<()> {
        if !self.walls_changed() {
            return Ok(());
        }
        let slabs = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Slab(slab) if !slab.walls.is_empty() && !i.pinned => Some((id, slab.clone())),
            _ => None,
        });
        for (id, slab) in slabs.collect::<Vec<_>>() {
            self.settle(id, slab)?;
        }
        let shafts = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Shaft(shaft) if !shaft.walls.is_empty() && !i.pinned => {
                Some((id, shaft.clone()))
            }
            _ => None,
        });
        for (id, shaft) in shafts.collect::<Vec<_>>() {
            self.settle_shaft(id, shaft)?;
        }
        Ok(())
    }

    /// Where the edges of a shaft go, if any of the walls they follow moved.
    fn settle_shaft(&mut self, id: ElementId, shaft: Shaft) -> Result<()> {
        let mut shaft = shaft;
        let gone = |w: &EdgeWall| self.wall(w.wall).is_err();
        if shaft.walls.iter().flatten().flatten().any(gone) {
            refollow(&mut shaft.walls, |w| Some(w).filter(|w| !gone(w)));
            let walls = shaft.walls.clone();
            self.update_shaft(id, |s| s.walls = walls)?;
        }
        let mut refits = vec![];
        let mut has_changed = false;
        for refit in shaft.refits() {
            let lines = self.moved_lines(&refit);
            if lines.iter().all(Option::is_none) {
                refits.push(refit);
                continue;
            }
            has_changed = true;
            let Some(refit) = refit.onto(&lines) else {
                return Ok(());
            };
            refits.push(refit);
        }
        if !has_changed {
            return Ok(());
        }
        let boundary = Boundary {
            loops: refits.iter().map(|r| r.points.clone()).collect(),
            slopes: vec![],
            bulges: match shaft.bulges.is_empty() {
                true => vec![],
                false => refits.iter().map(|r| r.bulges.clone()).collect(),
            },
            profile: None,
        };
        if boundary.check_edges().is_err() {
            return Ok(());
        }
        self.set_shaft_boundary(id, boundary)?;
        self.update_shaft(id, |s| {
            s.walls = refits.into_iter().map(|r| r.walls).collect()
        })
    }

    fn settle(&mut self, id: ElementId, slab: Slab) -> Result<()> {
        let mut slab = slab;
        let gone = |w: &EdgeWall| self.wall(w.wall).is_err();
        if slab.walls.iter().flatten().flatten().any(gone) {
            slab.refollow(|w| Some(w).filter(|w| !gone(w)));
            let walls = slab.walls.clone();
            self.update_slab(id, |s| s.walls = walls)?;
        }
        let mut refits = vec![];
        let mut has_changed = false;
        for refit in slab.refits() {
            let moved = |(edge, wall): (Line2, &Option<EdgeWall>)| {
                let wall = (*wall)?;
                let line = wall.line(&self.wall_geometry(wall.wall).ok()?);
                (!lies_on(edge, line)).then_some(line)
            };
            let lines: Vec<_> = refit
                .edges()
                .into_iter()
                .zip(&refit.walls)
                .map(moved)
                .collect();
            if lines.iter().all(Option::is_none) {
                refits.push(refit);
                continue;
            }
            has_changed = true;
            // It stays as it was if the walls have left it no room.
            let Some(refit) = refit.onto(&lines) else {
                return Ok(());
            };
            refits.push(refit);
        }
        if !has_changed {
            return Ok(());
        }
        let boundary = Boundary {
            loops: refits.iter().map(|r| r.points.clone()).collect(),
            slopes: match slab.slopes.is_empty() {
                true => vec![],
                false => refits.iter().map(|r| r.slopes.clone()).collect(),
            },
            bulges: match slab.bulges.is_empty() {
                true => vec![],
                false => refits.iter().map(|r| r.bulges.clone()).collect(),
            },
            profile: slab.profile,
        };
        if boundary.check(self.category(id)?).is_err() {
            return Ok(());
        }
        let count = |loops: &[crate::Loop]| loops.iter().map(Vec::len).sum::<usize>();
        if count(&boundary.loops) != count(&slab.loops) {
            // What runs along its edges knows them by number.
            self.set_slab_boundary(id, boundary.clone())?;
        }
        self.update_slab(id, |s| {
            s.loops = boundary.loops;
            s.slopes = boundary.slopes;
            s.bulges = boundary.bulges;
            s.walls = refits.into_iter().map(|r| r.walls).collect();
        })
    }

    /// Has slabs that moved without a wall no longer follow it.
    pub(crate) fn leave_walls(&mut self, moved: &BTreeSet<ElementId>) -> Result<()> {
        for id in moved {
            let is_left = |w: &EdgeWall| !moved.contains(&w.wall);
            let shaft = self.shaft(*id).ok();
            if shaft.is_some_and(|s| s.walls.iter().flatten().flatten().any(is_left)) {
                self.update_shaft(*id, |s| {
                    refollow(&mut s.walls, |w| Some(w).filter(|w| !is_left(w)));
                })?;
            }
            let slab = self.slab(*id).ok();
            if slab.is_some_and(|s| s.walls.iter().flatten().flatten().any(is_left)) {
                self.update_slab(*id, |s| s.refollow(|w| Some(w).filter(|w| !is_left(w))))?;
            }
        }
        Ok(())
    }

    /// Has copies of slabs follow copies of the walls, or else nothing.
    pub(crate) fn follow_copies(&mut self, copies: &BTreeMap<ElementId, ElementId>) -> Result<()> {
        let to_copies = |w: EdgeWall| {
            copies
                .get(&w.wall)
                .map(|wall| EdgeWall { wall: *wall, ..w })
        };
        for copy in copies.values() {
            if self.shaft(*copy).is_ok_and(|s| !s.walls.is_empty()) {
                self.update_shaft(*copy, |s| refollow(&mut s.walls, to_copies))?;
            }
            if self.slab(*copy).is_ok_and(|s| !s.walls.is_empty()) {
                self.update_slab(*copy, |s| {
                    s.refollow(|w| {
                        copies
                            .get(&w.wall)
                            .map(|wall| EdgeWall { wall: *wall, ..w })
                    });
                })?;
            }
        }
        Ok(())
    }
}

impl Transaction<'_> {
    /// Splits each edge that follows a wall where the wall is split, at `cut`
    /// along its old line, so that the part beyond follows the wall made
    /// there, `rest`.
    pub(crate) fn split_edges(
        &mut self,
        wall: ElementId,
        rest: ElementId,
        line: Line2,
        cut: f64,
    ) -> Result<()> {
        let follows =
            |w: &[Vec<Option<EdgeWall>>]| w.iter().flatten().flatten().any(|w| w.wall == wall);
        let slabs = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Slab(slab) if follows(&slab.walls) => Some((id, slab.walls.clone())),
            Shape::Shaft(shaft) if follows(&shaft.walls) => Some((id, shaft.walls.clone())),
            _ => None,
        });
        let at = line.at(cut);
        for (id, mut walls) in slabs.collect::<Vec<_>>() {
            let shaft = self.shaft(id).ok();
            let mut boundary = match shaft {
                Some(shaft) => Boundary {
                    loops: shaft.loops.clone(),
                    bulges: shaft.bulges.clone(),
                    ..Boundary::default()
                },
                None => self.slab_boundary(id)?,
            };
            let mut changed = false;
            for (l, points) in boundary.loops.iter_mut().enumerate() {
                let Some(own) = walls.get_mut(l).filter(|w| w.len() == points.len()) else {
                    continue;
                };
                // From the last, so that what is added does not move the rest.
                for i in (0..points.len()).rev() {
                    let Some(follow) = own[i].filter(|w| w.wall == wall) else {
                        continue;
                    };
                    let curved = boundary.bulges.get(l).and_then(|b| b.get(i));
                    if curved.is_some_and(|b| *b != 0.0) {
                        continue;
                    }
                    let (a, b) = (points[i], points[(i + 1) % points.len()]);
                    let edge = Line2::new(a, b);
                    let along = edge.distance_along(at);
                    if along <= JOINED || along >= edge.length() - JOINED {
                        continue;
                    }
                    points.insert(i + 1, edge.at(along));
                    if let Some(slopes) = boundary.slopes.get_mut(l) {
                        let slope = slopes.get(i).copied().flatten();
                        slopes.insert(i + 1, slope);
                    }
                    if let Some(bulges) = boundary.bulges.get_mut(l) {
                        bulges.insert(i + 1, 0.0);
                    }
                    let other = EdgeWall {
                        wall: rest,
                        ..follow
                    };
                    let (first, second) = match line.distance_along(a) > cut {
                        true => (other, follow),
                        false => (follow, other),
                    };
                    own[i] = Some(first);
                    own.insert(i + 1, Some(second));
                    changed = true;
                }
            }
            if changed && self.shaft(id).is_ok() {
                self.set_shaft_boundary(id, boundary)?;
                self.update_shaft(id, |s| s.walls = walls)?;
            } else if changed {
                self.set_slab_boundary(id, boundary)?;
                self.update_slab(id, |s| s.walls = walls)?;
            }
        }
        Ok(())
    }
}
