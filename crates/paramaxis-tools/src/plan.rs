//! What a floor plan shows.

use glam::DVec2;
use paramaxis_core::{Document, ElementId, Line2, Point2, Result};

use crate::geometry::{nearest_on, vec};

/// Height above the level at which a plan cuts through the model.
pub const CUT_HEIGHT: f64 = 1200.0;

/// A wall as it appears in a plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanWall {
    pub id: ElementId,
    /// Outline: exterior start and end, then interior end and start.
    pub corners: [Point2; 4],
    pub location_line: Line2,
    /// Whether the cut plane passes through it, or it is seen from above.
    pub is_cut: bool,
}

impl PlanWall {
    /// Outline edges, starting with the exterior face.
    pub fn edges(&self) -> [Line2; 4] {
        std::array::from_fn(|i| Line2::new(self.corners[i], self.corners[(i + 1) % 4]))
    }

    pub(crate) fn contains(&self, at: DVec2) -> bool {
        let sides = self.edges().map(|e| {
            let start = vec(e.start);
            (vec(e.end) - start).perp_dot(at - start)
        });
        // A flipped wall's outline runs the other way round.
        sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
    }
}

/// Walls between `level` and the cut plane above it.
pub fn walls_on(doc: &Document, level: ElementId) -> Result<Vec<PlanWall>> {
    let bottom = doc.elevation(level)?;
    let cut = bottom + CUT_HEIGHT;
    let mut walls = vec![];
    for wall_type in doc.types_of(doc.wall_family()) {
        for id in doc.instances_of(wall_type) {
            let g = doc.wall_geometry(id)?;
            if g.base_elevation > cut || g.top_elevation <= bottom {
                continue;
            }
            walls.push(PlanWall {
                id,
                corners: [
                    g.exterior_face.start,
                    g.exterior_face.end,
                    g.interior_face.end,
                    g.interior_face.start,
                ],
                location_line: g.location_line,
                is_cut: g.top_elevation > cut,
            });
        }
    }
    Ok(walls)
}

/// The wall under `at`, or failing that the nearest within `tolerance`.
pub fn pick(walls: &[PlanWall], at: Point2, tolerance: f64) -> Option<ElementId> {
    let at = vec(at);
    walls
        .iter()
        .map(|wall| {
            let gap = wall.edges().map(|e| nearest_on(e, at).distance(at));
            let gap = gap.into_iter().fold(f64::INFINITY, f64::min);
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
