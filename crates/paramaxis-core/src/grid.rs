//! The ends of grids and reference planes, which are how far they are drawn.

use crate::document::wrong_kind;
use crate::model::Shape;
use crate::{Document, ElementId, Error, Line2, Point2, Result, Transaction};

/// Ends this near to being level with each other move together.
const LEVEL: f64 = 1.0;
/// Nothing is made shorter than this.
const SHORTEST: f64 = 100.0;

fn dot(a: Point2, from: Point2, way: (f64, f64)) -> f64 {
    (a.x - from.x) * way.0 + (a.y - from.y) * way.1
}

impl Document {
    /// Whether the name of a grid is at its start, and at its end.
    pub fn grid_bubbles(&self, id: ElementId) -> Result<[bool; 2]> {
        match &self.instance(id)?.shape {
            Shape::Grid(grid) => Ok(grid.bubbles),
            _ => Err(wrong_kind(id, "grid")),
        }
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
            Shape::Grid(_) => self.grids(),
            Shape::Plane(_) => self.reference_planes(),
            _ => return Err(wrong_kind(id, "grid or reference plane")),
        };
        let ends = |l: &Line2| [l.start, l.end];
        let own = like.iter().find(|(other, _)| *other == id);
        let Some((_, own)) = own.filter(|(_, l)| !l.is_arc()) else {
            return Err(Error::NotFound(id));
        };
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

    /// Draws a grid or reference plane as far as a point, and others that end
    /// level with it.
    pub fn stretch(&mut self, id: ElementId, end: usize, to: Point2) -> Result<()> {
        if self.is_pinned(id) {
            return Err(Error::InvalidValue("it is pinned".into()));
        }
        for (id, new) in self.stretched(id, end, to)? {
            self.update_instance(id, |i| {
                if let Shape::Grid(crate::model::Grid { line, .. })
                | Shape::Plane(crate::model::RefPlane { line, .. }) = &mut i.shape
                {
                    *line = new;
                }
            })?;
        }
        Ok(())
    }
}
