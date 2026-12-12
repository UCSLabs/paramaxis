//! What a floor plan shows.

use std::collections::BTreeMap;

use glam::DVec2;
use paramaxis_core::{Document, ElementId, Line2, Point2, Result, WallShape};

use crate::geometry::{nearest_on, vec};

/// Height above the level at which a plan cuts through the model.
pub const CUT_HEIGHT: f64 = 1200.0;

/// A wall as it appears in a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanWall {
    pub id: ElementId,
    pub outline: Vec<Point2>,
    /// Exterior and interior faces, as far as their joins.
    pub faces: [Line2; 2],
    pub location_line: Line2,
    /// Whether the cut plane passes through it, or it is seen from above.
    pub is_cut: bool,
}

impl PlanWall {
    fn edges(&self) -> impl Iterator<Item = Line2> {
        let next = self.outline.iter().cycle().skip(1);
        self.outline
            .iter()
            .zip(next)
            .map(|(a, b)| Line2::new(*a, *b))
    }

    pub(crate) fn contains(&self, at: DVec2) -> bool {
        // Counts how many edges a line running right from the point crosses.
        let crossings = self.edges().filter(|e| {
            let (a, b) = (vec(e.start), vec(e.end));
            (a.y > at.y) != (b.y > at.y) && {
                let along = (at.y - a.y) / (b.y - a.y);
                at.x < a.x + (b.x - a.x) * along
            }
        });
        crossings.count() % 2 == 1
    }
}

/// Walls between `level` and the cut plane above it, out of all the document's
/// [`wall_shapes`](Document::wall_shapes).
pub fn walls_on(
    doc: &Document,
    shapes: &BTreeMap<ElementId, WallShape>,
    level: ElementId,
) -> Result<Vec<PlanWall>> {
    let bottom = doc.elevation(level)?;
    let cut = bottom + CUT_HEIGHT;
    let shown = shapes
        .iter()
        .filter(|(_, s)| s.geometry.base_elevation <= cut && s.geometry.top_elevation > bottom);
    Ok(shown
        .map(|(id, s)| PlanWall {
            id: *id,
            outline: s.outline(),
            faces: [s.exterior_face(), s.interior_face()],
            location_line: s.geometry.location_line,
            is_cut: s.geometry.top_elevation > cut,
        })
        .collect())
}

/// The wall under `at`, or failing that the nearest within `tolerance`.
pub fn pick(walls: &[PlanWall], at: Point2, tolerance: f64) -> Option<ElementId> {
    let at = vec(at);
    walls
        .iter()
        .map(|wall| {
            let gap = wall.edges().map(|e| nearest_on(e, at).distance(at));
            let gap = gap.fold(f64::INFINITY, f64::min);
            (if wall.contains(at) { 0.0 } else { gap }, wall)
        })
        .filter(|(gap, _)| *gap <= tolerance)
        // Where walls overlap, a cut one is drawn on top, and then the newest.
        .min_by(|(a, x), (b, y)| {
            (a.total_cmp(b))
                .then(y.is_cut.cmp(&x.is_cut))
                .then(y.id.cmp(&x.id))
        })
        .map(|(_, wall)| wall.id)
}

/// Walls caught by a box: entirely inside it, or also `crossing` its edge.
pub fn walls_in(walls: &[PlanWall], a: Point2, b: Point2, crossing: bool) -> Vec<ElementId> {
    let (low, high) = (vec(a).min(vec(b)), vec(a).max(vec(b)));
    let inside = |p: DVec2| p.cmpge(low).all() && p.cmple(high).all();
    let caught = walls.iter().filter(|wall| {
        if !crossing {
            return wall.outline.iter().all(|p| inside(vec(*p)));
        }
        wall.edges()
            .any(|e| meets_box(vec(e.start), vec(e.end), low, high))
            || wall.contains((low + high) / 2.0)
    });
    caught.map(|w| w.id).collect()
}

/// Whether a segment passes through a box, by clipping it to each side in turn.
fn meets_box(start: DVec2, end: DVec2, low: DVec2, high: DVec2) -> bool {
    let side = end - start;
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for axis in 0..2 {
        if side[axis] == 0.0 {
            if start[axis] < low[axis] || start[axis] > high[axis] {
                return false;
            }
            continue;
        }
        let a = (low[axis] - start[axis]) / side[axis];
        let b = (high[axis] - start[axis]) / side[axis];
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far
}
