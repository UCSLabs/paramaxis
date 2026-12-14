//! The ends of grids and reference planes, which are how far they are drawn.

use crate::document::wrong_kind;
use crate::model::Shape;
use crate::transaction::check_jointed;
use crate::{Document, ElementId, Error, Line2, Point2, Result, Transaction};

/// Ends this near to being level with each other move together.
const LEVEL: f64 = 1.0;
/// Nothing is made shorter than this.
const SHORTEST: f64 = 100.0;

fn dot(a: Point2, from: Point2, way: (f64, f64)) -> f64 {
    (a.x - from.x) * way.0 + (a.y - from.y) * way.1
}

/// No name is further aside than this, in millimetres on paper.
const FURTHEST: f64 = 200.0;

fn checked(aside: f64) -> Result<f64> {
    if !(-FURTHEST..=FURTHEST).contains(&aside) {
        let why = "a name can be up to 200 mm to the side of its line";
        return Err(Error::InvalidValue(why.into()));
    }
    // Less than this would hardly be seen.
    Ok(if aside.abs() < 0.5 { 0.0 } else { aside })
}

/// Where the name at an end of a grid is, in millimetres on paper: how far out
/// from the end, and how far to the left of the grid.
#[derive(Debug, Clone, PartialEq)]
pub struct GridName {
    pub centre: [f64; 2],
    /// The line from the end of the grid to the circle, if it is not straight
    /// in front.
    pub elbow: Option<[[f64; 2]; 4]>,
}

impl GridName {
    pub const RADIUS: f64 = 4.0;

    pub fn new(aside: f64) -> Self {
        if aside == 0.0 {
            return Self {
                centre: [Self::RADIUS, 0.0],
                elbow: None,
            };
        }
        Self {
            centre: [12.0 + Self::RADIUS, aside],
            elbow: Some([[0.0; 2], [3.0, 0.0], [9.0, aside], [12.0, aside]]),
        }
    }
}

impl Document {
    /// How far to the left of a grid its name is at each end, in millimetres
    /// on paper.
    pub fn grid_elbows(&self, id: ElementId) -> Result<[f64; 2]> {
        match &self.instance(id)?.shape {
            Shape::Grid(grid) => Ok(grid.elbows),
            _ => Err(wrong_kind(id, "grid")),
        }
    }

    /// Whether the name of a level is at the left, and at the right, of any
    /// elevation or section.
    pub fn level_bubbles(&self, id: ElementId) -> Result<[bool; 2]> {
        Ok(self.level(id)?.bubbles)
    }

    /// How far above a level its name is at the left and at the right, in
    /// millimetres on paper.
    pub fn level_elbows(&self, id: ElementId) -> Result<[f64; 2]> {
        Ok(self.level(id)?.elbows)
    }

    /// Whether the name of a grid is at its start, and at its end.
    pub fn grid_bubbles(&self, id: ElementId) -> Result<[bool; 2]> {
        match &self.instance(id)?.shape {
            Shape::Grid(grid) => Ok(grid.bubbles),
            _ => Err(wrong_kind(id, "grid")),
        }
    }

    /// What a grid that turns would be with one of its corners, counted from
    /// its start, at a place. Arcs turn as far as they did.
    pub fn cornered(&self, id: ElementId, corner: usize, to: Point2) -> Result<Vec<Line2>> {
        let mut parts = self.grid_parts(id)?;
        if corner + 1 >= parts.len() {
            return Err(Error::NotFound(id));
        }
        parts[corner].end = to;
        parts[corner + 1].start = to;
        check_jointed(&parts)?;
        if parts.iter().any(|part| part.length() < SHORTEST) {
            let why = "that would leave nothing of it to see";
            return Err(Error::InvalidValue(why.into()));
        }
        Ok(parts)
    }

    /// What a grid or reference plane, and others of its kind that end level
    /// with it, would be with that end as far along it as a point.
    pub fn stretched(
        &self,
        id: ElementId,
        end: usize,
        to: Point2,
    ) -> Result<Vec<(ElementId, Line2)>> {
        let like = match &self.instance(id)?.shape {
            // Only the part at that end, and none of the others with it.
            Shape::Grid(grid) if !grid.more.is_empty() => {
                let parts = [Some(&grid.line), grid.more.last()];
                let part = parts.get(end).copied().flatten();
                vec![(id, *part.ok_or(Error::NotFound(id))?)]
            }
            Shape::Grid(_) => {
                let mut all = self.grids();
                all.retain(|(id, _)| self.grid_parts(*id).is_ok_and(|p| p.len() == 1));
                all
            }
            Shape::Plane(_) => self.reference_planes(),
            _ => return Err(wrong_kind(id, "grid or reference plane")),
        };
        let ends = |l: &Line2| [l.start, l.end];
        let own = like.iter().find(|(other, _)| *other == id);
        let Some((_, own)) = own else {
            return Err(Error::NotFound(id));
        };
        if own.is_arc() {
            // Round the same circle, by itself.
            let along = own.distance_along(to);
            let line = own.with_end(end, own.at(along));
            let is_whole = line
                .circle()
                .is_none_or(|(_, radius)| line.length() > 0.95 * std::f64::consts::TAU * radius);
            let is_gone = match end {
                0 => along > own.length() - SHORTEST,
                _ => along < SHORTEST,
            };
            if is_gone || is_whole {
                let why = "that would leave nothing of it to see, or go all the way round";
                return Err(Error::InvalidValue(why.into()));
            }
            return Ok(vec![(id, line)]);
        }
        let (way, corner) = (own.direction_at(0.0), ends(own)[end.min(1)]);
        let by = dot(to, corner, way);
        let outwards = if end == 0 { -1.0 } else { 1.0 };
        let mut all = vec![];
        for (other, line) in &like {
            let along = line.direction_at(0.0);
            let turn = way.0 * along.0 + way.1 * along.1;
            if line.is_arc() || turn.abs() < 1.0 - 1e-9 {
                continue;
            }
            // Drawn the other way, it is its other end that is on this side.
            let side = usize::from((outwards * turn) > 0.0);
            let at = ends(line)[side];
            let is_level = dot(at, corner, way).abs() <= LEVEL;
            if *other != id && (!is_level || self.is_pinned(*other)) {
                continue;
            }
            let to = Point2::new(at.x + way.0 * by, at.y + way.1 * by);
            let left = dot(to, ends(line)[1 - side], way) * outwards;
            if left < SHORTEST {
                let why = "that would leave nothing of it to see";
                return Err(Error::InvalidValue(why.into()));
            }
            all.push((*other, line.with_end(side, to)));
        }
        Ok(all)
    }
}

impl Transaction<'_> {
    /// Shows the name of a grid at its start (0) or end (1), or not.
    pub fn set_grid_bubble(&mut self, id: ElementId, end: usize, on: bool) -> Result<()> {
        let mut bubbles = self.grid_bubbles(id)?;
        *bubbles.get_mut(end).ok_or(Error::NotFound(id))? = on;
        self.update_instance(id, |i| {
            if let Shape::Grid(grid) = &mut i.shape {
                grid.bubbles = bubbles;
            }
        })
    }

    /// Puts the name at the start (0) or end (1) of a grid so far to the left of
    /// it, in millimetres on paper.
    pub fn set_grid_elbow(&mut self, id: ElementId, end: usize, aside: f64) -> Result<()> {
        let aside = checked(aside)?;
        let mut elbows = self.grid_elbows(id)?;
        *elbows.get_mut(end).ok_or(Error::NotFound(id))? = aside;
        self.update_instance(id, |i| {
            if let Shape::Grid(grid) = &mut i.shape {
                grid.elbows = elbows;
            }
        })
    }

    /// Shows the name of a level at the left (0) or right (1), or not.
    pub fn set_level_bubble(&mut self, id: ElementId, side: usize, on: bool) -> Result<()> {
        let mut bubbles = self.level_bubbles(id)?;
        *bubbles.get_mut(side).ok_or(Error::NotFound(id))? = on;
        self.update_level(id, |level| level.bubbles = bubbles)
    }

    /// Puts the name at the left (0) or right (1) of a level so far above it,
    /// in millimetres on paper.
    pub fn set_level_elbow(&mut self, id: ElementId, side: usize, above: f64) -> Result<()> {
        let above = checked(above)?;
        let mut elbows = self.level_elbows(id)?;
        *elbows.get_mut(side).ok_or(Error::NotFound(id))? = above;
        self.update_level(id, |level| level.elbows = elbows)
    }

    /// Moves a corner of a grid that turns, counted from its start.
    pub fn move_corner(&mut self, id: ElementId, corner: usize, to: Point2) -> Result<()> {
        self.check_unpinned(&[id])?;
        let parts = self.cornered(id, corner, to)?;
        self.update_instance(id, |i| {
            if let Shape::Grid(grid) = &mut i.shape {
                grid.line = parts[0];
                grid.more = parts[1..].to_vec();
            }
        })
    }

    /// Draws a grid or reference plane as far as a point, and others that end
    /// level with it.
    pub fn stretch(&mut self, id: ElementId, end: usize, to: Point2) -> Result<()> {
        if self.is_pinned(id) {
            return Err(Error::InvalidValue("it is pinned".into()));
        }
        for (id, new) in self.stretched(id, end, to)? {
            self.update_instance(id, |i| {
                if let Shape::Grid(grid) = &mut i.shape
                    && end == 1
                    && let Some(line) = grid.more.last_mut()
                {
                    *line = new;
                } else if let Shape::Grid(crate::model::Grid { line, .. })
                | Shape::Plane(crate::model::RefPlane { line, .. }) = &mut i.shape
                {
                    *line = new;
                }
            })?;
        }
        Ok(())
    }
}
