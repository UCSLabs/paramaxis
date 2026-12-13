//! Finds lines that are there already, to draw more along them.

use paramaxis_core::{Category, Document, ElementId, Line2, Point2};

use crate::geometry::{nearest_on, vec};
use crate::plan::{PlanWall, guides};
use crate::wall_tool::Pointer;

/// Every line of a plan that can be picked near the pointer: faces and
/// middles of walls, edges of floors and the like, grids, reference planes,
/// and lines drawn in the model, on the view or in imported drawings. Those of
/// `not` are left out.
fn lines_on(
    doc: &Document,
    (view, level): (Option<ElementId>, ElementId),
    walls: &[PlanWall],
    pointer: Pointer,
    not: Option<ElementId>,
) -> Vec<Line2> {
    let walls = walls.iter();
    let mut lines: Vec<_> = walls
        .flat_map(|w| [w.faces[0], w.faces[1], w.location_line])
        .collect();
    let drawn = view.map(|view| doc.detail_lines_on(view));
    let drawn = drawn.into_iter().flatten().filter(|d| Some(d.0) != not);
    lines.extend(drawn.map(|d| d.1));
    let slabs = [
        Category::Floors,
        Category::Roofs,
        Category::Ceilings,
        Category::Shafts,
    ];
    let types = slabs.into_iter().flat_map(|c| doc.types_in(c));
    let slabs = types.flat_map(|t| doc.instances_of(t));
    let slabs = slabs.filter(|id| Some(*id) != not && doc.slab_level(*id) == Ok(level));
    let edges = slabs.filter_map(|id| doc.slab_boundary(id).ok());
    lines.extend(edges.flat_map(|b| b.edges()));
    // Planes are snapped to far past their ends, but are only so long.
    let planes = doc.reference_planes();
    let far = |l: &Line2| l.length() < 1e6;
    lines.extend(guides(doc, Some(level), pointer).into_iter().filter(far));
    lines.extend(planes.into_iter().map(|(_, line)| line));
    lines
}

/// The line nearest the pointer, if any is in reach.
pub(crate) fn nearest_line(lines: &[Line2], pointer: Pointer) -> Option<Line2> {
    let at = vec(pointer.at);
    let lines = lines.iter().filter(|l| l.length() >= 1.0);
    let gaps = lines.map(|l| (nearest_on(*l, at).distance(at), *l));
    let near = gaps.filter(|(gap, _)| *gap <= pointer.reach);
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, l)| l)
}

pub(crate) fn line_under(
    doc: &Document,
    on: (Option<ElementId>, ElementId),
    walls: &[PlanWall],
    pointer: Pointer,
    not: Option<ElementId>,
) -> Option<Line2> {
    nearest_line(&lines_on(doc, on, walls, pointer, not), pointer)
}

/// A line some way off to the side that a place is on.
pub(crate) fn beside(line: Line2, at: Point2, by: f64) -> Line2 {
    let side = if line.left_of(at) < 0.0 { -1.0 } else { 1.0 };
    match by == 0.0 {
        true => line,
        false => line.offset_left(side * by),
    }
}
