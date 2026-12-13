//! Moving things by dragging them across an elevation or a section.

use std::collections::{BTreeMap, BTreeSet};

use paramaxis_core::{BuildingModel, ElementId, Point2, Result, Side, Transaction};

use crate::elevation::Plane;
use crate::snap::length_increment;

/// Opposite corners: the lowest to the left, and the highest to the right.
pub type SideBox = [Point2; 2];

fn around(points: impl IntoIterator<Item = Point2>) -> Option<SideBox> {
    points.into_iter().fold(None, |found, p| {
        let [a, b] = found.unwrap_or([p, p]);
        let low = Point2::new(a.x.min(p.x), a.y.min(p.y));
        Some([low, Point2::new(b.x.max(p.x), b.y.max(p.y))])
    })
}

/// How much of a view everything built takes up, as seen on a plane.
pub fn side_boxes(model: &BuildingModel, plane: &Plane) -> BTreeMap<ElementId, SideBox> {
    let seen = |p: Point2, z: f64| Point2::new(plane.across(p), z);
    let mut boxes = BTreeMap::new();
    let mut add = |id, points: Vec<Point2>| {
        let own = boxes.get(&id).copied().into_iter().flatten();
        if let Some(all) = around(points.into_iter().chain(own)) {
            boxes.insert(id, all);
        }
    };
    for (id, wall) in model.walls() {
        let heights = [wall.geometry.base_elevation, wall.highest()];
        let outline = wall.outline().into_iter();
        add(
            *id,
            outline.flat_map(|p| heights.map(|z| seen(p, z))).collect(),
        );
        for hole in wall.openings() {
            let sides = [hole.from, hole.to].map(|x| wall.geometry.location_line.at(x));
            let corners = sides.into_iter();
            let heights = [hole.bottom, hole.top];
            add(
                hole.id,
                corners.flat_map(|p| heights.map(|z| seen(p, z))).collect(),
            );
        }
    }
    for (id, slab) in model.slabs() {
        let outline = slab.loops.iter().flatten();
        let heights = [slab.bottom, slab.top];
        add(
            *id,
            outline.flat_map(|p| heights.map(|z| seen(*p, z))).collect(),
        );
    }
    for (id, component) in model.components() {
        let solid = component.prisms.iter().flat_map(|prism| {
            let (low, high) = prism.extent();
            let outline = prism.outline.iter().chain(prism.top_outline());
            outline.flat_map(move |p| [(*p, low), (*p, high)])
        });
        let strokes = component.strokes.iter().flatten().copied();
        add(*id, solid.chain(strokes).map(|(p, z)| seen(p, z)).collect());
    }
    boxes
}

/// Things taken hold of in a view, and what their edges can line up with.
#[derive(Debug, Clone, Default)]
pub struct SideDrag {
    /// Where they were taken hold of.
    pub boxes: Vec<SideBox>,
    /// Places across, and heights.
    lines: [Vec<f64>; 2],
}

/// How far something has been dragged.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SideMove {
    pub across: f64,
    pub up: f64,
    /// What an edge of it has lined up with: a place across, and a height.
    pub on: [Option<f64>; 2],
}

impl SideDrag {
    /// `others` has whatever stays where it is. Grids and the like are `across`
    /// the view, and levels are `heights`.
    pub fn new(
        boxes: Vec<SideBox>,
        others: impl IntoIterator<Item = SideBox>,
        across: impl IntoIterator<Item = f64>,
        heights: impl IntoIterator<Item = f64>,
    ) -> Self {
        let mut lines = [Vec::from_iter(across), Vec::from_iter(heights)];
        for [low, high] in others {
            lines[0].extend([low.x, high.x]);
            lines[1].extend([low.y, high.y]);
        }
        Self { boxes, lines }
    }

    /// Where the pointer takes them: to a round distance, or to where an edge
    /// lines up with something. It goes one way alone if `straight`, or if it
    /// is hardly off that.
    pub fn moved(&self, by: (f64, f64), reach: f64, straight: bool) -> SideMove {
        let by = [by.0, by.1];
        let least = usize::from(by[1].abs() < by[0].abs());
        let is_one_way = straight || by[least].abs() < reach && by[1 - least].abs() >= reach;
        let all = around(self.boxes.iter().flatten().copied());
        let one = |axis: usize| {
            if is_one_way && axis == least {
                return (0.0, None);
            }
            let edges = all.map(|[a, b]| [[a.x, b.x], [a.y, b.y]][axis]);
            let edges = edges.into_iter().flatten();
            let pairs = edges.flat_map(|e| self.lines[axis].iter().map(move |l| (l - e, *l)));
            let near = pairs.filter(|(d, _)| (d - by[axis]).abs() <= reach / 2.0);
            let nearest = near.min_by(|(a, _), (b, _)| {
                let gap = |d: &f64| (d - by[axis]).abs();
                gap(a).total_cmp(&gap(b))
            });
            let step = length_increment(reach);
            match nearest {
                Some((distance, line)) => (distance, Some(line)),
                None => ((by[axis] / step).round() * step, None),
            }
        };
        let ((across, line), (up, height)) = (one(0), one(1));
        SideMove {
            across,
            up,
            on: [line, height],
        }
    }
}

/// Moves elements across a view and up it. Walls joined to them follow, and
/// doors and windows slide along their walls.
pub fn move_from_side(
    t: &mut Transaction<'_>,
    view: (&Plane, Option<Side>),
    ids: &BTreeSet<ElementId>,
    by: SideMove,
) -> Result<()> {
    let (plane, side) = view;
    let is_drawn = |id: &ElementId| side.is_some() && t.drafted_side(*id) == side;
    let (drawn, built): (BTreeSet<_>, BTreeSet<_>) = ids.iter().copied().partition(is_drawn);
    if let Some(side) = side.filter(|_| !drawn.is_empty()) {
        t.move_drawn(side, &drawn, by.across, by.up)?;
    }
    if built.is_empty() {
        return Ok(());
    }
    if by.across != 0.0 {
        let (from, to) = (plane.point(0.0, 0.0), plane.point(by.across, 0.0));
        t.move_joined(&built, to.x - from.x, to.y - from.y)?;
    }
    match by.up {
        0.0 => Ok(()),
        up => t.raise(&built, up),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag() -> SideDrag {
        let at = |x, y| Point2::new(x, y);
        SideDrag::new(
            vec![[at(1000.0, 900.0), at(2000.0, 2100.0)]],
            [[at(4000.0, 900.0), at(5000.0, 2200.0)]],
            [],
            [0.0, 3000.0],
        )
    }

    #[test]
    fn edges_line_up_with_others() {
        // Its right edge on the other's left, and its top on the other's.
        let moved = drag().moved((2030.0, 125.0), 100.0, false);
        assert_eq!((moved.across, moved.up), (2000.0, 100.0));
        assert_eq!(moved.on, [Some(4000.0), Some(2200.0)]);
        // Away from anything, it goes a round distance.
        let moved = drag().moved((512.0, 449.0), 60.0, false);
        assert_eq!((moved.across, moved.up), (500.0, 450.0));
        assert_eq!(moved.on, [None, None]);
    }

    #[test]
    fn it_goes_one_way_unless_taken_both() {
        let up = |by, straight| drag().moved(by, 100.0, straight).up;
        assert_eq!(up((700.0, 60.0), false), 0.0);
        assert_eq!(up((700.0, 400.0), false), 400.0);
        assert_eq!(up((700.0, 400.0), true), 0.0);
        assert_eq!(drag().moved((50.0, 400.0), 100.0, false).across, 0.0);
    }
}
