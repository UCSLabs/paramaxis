//! Finds lines that are there already, to draw more along them.

use paramaxis_core::{Category, Document, ElementId, Line2, Point2};

use crate::geometry::{nearest_on, vec};
use crate::pen::offset_run;
use crate::plan::{PlanWall, guides};
use crate::wall_tool::Pointer;

/// Ends nearer than this meet.
const MEETS: f64 = 1.0;

/// Lines that can be picked. Only those with the same number, which are of one
/// kind or the edges of one thing, can follow each other.
pub(crate) type Lines = Vec<(usize, Line2)>;

/// Every line of a plan that can be picked near the pointer: faces and
/// middles of walls, edges of floors and the like, grids, reference planes,
/// and lines drawn in the model, on the view or in imported drawings. Those of
/// `not` are left out.
pub(crate) fn lines_on(
    doc: &Document,
    (view, level): (Option<ElementId>, ElementId),
    walls: &[PlanWall],
    pointer: Pointer,
    not: Option<ElementId>,
) -> Lines {
    let of_wall = |w: &PlanWall| [(0, w.faces[0]), (0, w.faces[1]), (1, w.location_line)];
    let mut lines: Lines = walls.iter().flat_map(of_wall).collect();
    let drawn = view.map(|view| doc.detail_lines_on(view));
    let drawn = drawn.into_iter().flatten().filter(|d| Some(d.0) != not);
    lines.extend(drawn.map(|d| (2, d.1)));
    let slabs = [
        Category::Floors,
        Category::Roofs,
        Category::Ceilings,
        Category::Soffits,
        Category::Shafts,
    ];
    let types = slabs.into_iter().flat_map(|c| doc.types_in(c));
    let slabs = types.flat_map(|t| doc.instances_of(t));
    let slabs = slabs.filter(|id| Some(*id) != not && doc.slab_level(*id) == Ok(level));
    let edges = slabs.filter_map(|id| doc.slab_boundary(id).ok());
    for (i, boundary) in edges.enumerate() {
        lines.extend(boundary.edges().into_iter().map(|l| (5 + i, l)));
    }
    // Planes are snapped to far past their ends, but are only so long.
    let planes = doc.reference_planes();
    let far = |l: &Line2| l.length() < 1e6;
    let guides = guides(doc, Some(level), pointer).into_iter().filter(far);
    lines.extend(guides.map(|l| (3, l)));
    lines.extend(planes.into_iter().map(|(_, line)| (4, line)));
    lines
}

/// Which line is nearest the pointer, if any is in reach.
fn nearest(lines: &Lines, pointer: Pointer) -> Option<usize> {
    let at = vec(pointer.at);
    let lines = lines.iter().enumerate();
    let lines = lines.filter(|(_, (_, l))| l.length() >= MEETS);
    let gaps = lines.map(|(i, (_, l))| (nearest_on(*l, at).distance(at), i));
    let near = gaps.filter(|(gap, _)| *gap <= pointer.reach);
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i)| i)
}

/// What a click would pick: the line nearest the pointer, or with `run` all
/// that follow on from it, some way off to the side that the pointer is on.
/// Away from any line, `run` is over.
pub(crate) fn picked_at(lines: &Lines, pointer: Pointer, by: f64, run: &mut bool) -> Vec<Line2> {
    let Some(under) = nearest(lines, pointer) else {
        *run = false;
        return vec![];
    };
    let line = lines[under].1;
    if !*run {
        return vec![beside(line, pointer.at, by)];
    }
    let side = if line.left_of(pointer.at) < 0.0 {
        -1.0
    } else {
        1.0
    };
    offset_run(connected(lines, under), side * by)
}

/// A line with those that follow on from each of its ends, in order and all
/// the same way round. It stops where more than one could be next.
fn connected(lines: &Lines, first: usize) -> Vec<Line2> {
    let (kind, line) = lines[first];
    let near = |a: Point2, b: Point2| vec(a).distance(vec(b)) <= MEETS;
    let same = |a: Line2, b: Line2| {
        let middle = |l: Line2| l.at(l.length() / 2.0);
        near(middle(a), middle(b)) && (near(a.start, b.start) || near(a.start, b.end))
    };
    let mut kin: Vec<Line2> = vec![];
    for (of, other) in lines {
        let new = !same(*other, line) && !kin.iter().any(|l| same(*l, *other));
        if *of == kind && other.length() >= MEETS && new {
            kin.push(*other);
        }
    }
    // Onwards from its end, then the same from its start.
    let [after, before] = [line, line.reversed()].map(|from| {
        let mut run = vec![from];
        loop {
            let end = run[run.len() - 1].end;
            if run.len() > 1 && near(end, from.start) {
                break;
            }
            let meeting = kin
                .iter()
                .filter(|l| near(l.start, end) || near(l.end, end));
            let [next] = meeting.copied().collect::<Vec<_>>()[..] else {
                break;
            };
            kin.retain(|l| *l != next);
            let onwards = match near(next.start, end) {
                true => next,
                false => next.reversed(),
            };
            run.push(onwards.with_end(0, end));
        }
        run
    });
    let before = before.into_iter().skip(1).rev().map(|l| l.reversed());
    let mut run: Vec<_> = before.chain(after).collect();
    let (start, last) = (run[0].start, run.len() - 1);
    if last > 0 && near(run[last].end, start) {
        run[last] = run[last].with_end(1, start);
    }
    run
}

/// A line some way off to the side that a place is on.
fn beside(line: Line2, at: Point2, by: f64) -> Line2 {
    let side = if line.left_of(at) < 0.0 { -1.0 } else { 1.0 };
    match by == 0.0 {
        true => line,
        false => line.offset_left(side * by),
    }
}
