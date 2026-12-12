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
