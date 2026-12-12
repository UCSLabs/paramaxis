//! Floors, ceilings and flat roofs: a boundary given some thickness.

use crate::geometry::MIN_SIZE;
use crate::{Category, ElementId, Error, Line2, Point2, Result};

/// A closed outline. The last point joins back to the first.
pub type Loop = Vec<Point2>;

/// A floor, ceiling or flat roof as built.
#[derive(Debug, Clone, PartialEq)]
pub struct SlabShape {
    pub id: ElementId,
    pub category: Category,
    /// Outlines and the holes in them, in any order.
    pub loops: Vec<Loop>,
    /// Elevations.
    pub bottom: f64,
    pub top: f64,
}

/// One connected part of a slab.
#[derive(Debug, Clone, PartialEq)]
pub struct Region<'a> {
    pub outline: &'a [Point2],
    pub holes: Vec<&'a [Point2]>,
}

impl SlabShape {
    /// The separate parts of the slab. A loop inside another is a hole, and
    /// one inside a hole is solid again.
    pub fn regions(&self) -> Vec<Region<'_>> {
        let around = |i: usize| {
            let inside = move |j: &usize| *j != i && contains(&self.loops[*j], self.loops[i][0]);
            (0..self.loops.len()).filter(inside)
        };
        let depth: Vec<_> = (0..self.loops.len()).map(|i| around(i).count()).collect();
        let solid = (0..self.loops.len()).filter(|i| depth[*i] % 2 == 0);
        solid
            .map(|i| Region {
                outline: &self.loops[i],
                holes: (0..self.loops.len())
                    .filter(|j| depth[*j] == depth[i] + 1 && around(*j).any(|k| k == i))
                    .map(|j| &self.loops[j][..])
                    .collect(),
            })
            .collect()
    }

    /// Whether a point in plan is on the slab, and not in a hole.
    pub fn covers(&self, p: Point2) -> bool {
        self.loops.iter().filter(|l| contains(l, p)).count() % 2 == 1
    }

    pub fn area(&self) -> f64 {
        let region = |r: &Region<'_>| {
            let holes: f64 = r.holes.iter().map(|h| loop_area(h).abs()).sum();
            loop_area(r.outline).abs() - holes
        };
        self.regions().iter().map(region).sum()
    }

    /// Length of every edge, around holes as well.
    pub fn perimeter(&self) -> f64 {
        let edges = self.loops.iter().flat_map(|l| edges(l));
        edges.map(|e| e.length()).sum()
    }

    pub fn volume(&self) -> f64 {
        self.area() * (self.top - self.bottom)
    }
}

pub(crate) fn edges(points: &[Point2]) -> impl Iterator<Item = Line2> {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| Line2::new(*a, *b))
}

/// Area of a loop, positive if it runs anticlockwise.
fn loop_area(points: &[Point2]) -> f64 {
    // Measured from the first corner, so that large coordinates lose nothing.
    let o = points[0];
    let twice: f64 = edges(points)
        .map(|e| (e.start.x - o.x) * (e.end.y - o.y) - (e.end.x - o.x) * (e.start.y - o.y))
        .sum();
    twice / 2.0
}

fn contains(points: &[Point2], p: Point2) -> bool {
    let crossed = edges(points).filter(|e| {
        (e.start.y > p.y) != (e.end.y > p.y)
            && p.x < e.start.x + (e.end.x - e.start.x) * (p.y - e.start.y) / (e.end.y - e.start.y)
    });
    crossed.count() % 2 == 1
}

fn side(line: Line2, p: Point2) -> f64 {
    let (dx, dy) = (line.end.x - line.start.x, line.end.y - line.start.y);
    (dx * (p.y - line.start.y) - dy * (p.x - line.start.x)) / line.length()
}

/// Whether two segments cross or touch, to within a hundredth of a millimetre.
fn meet(a: Line2, b: Line2) -> bool {
    const NEAR: f64 = 0.01;
    let (p, q) = (side(a, b.start), side(a, b.end));
    let (r, s) = (side(b, a.start), side(b, a.end));
    let apart = |x: f64, y: f64| (x > NEAR && y > NEAR) || (x < -NEAR && y < -NEAR);
    if apart(p, q) || apart(r, s) {
        return false;
    }
    if p.abs() <= NEAR && q.abs() <= NEAR {
        // In line with each other, so they meet only if they overlap.
        let along = |v: Point2| a.distance_along(v);
        let (low, high) = (
            along(b.start).min(along(b.end)),
            along(b.start).max(along(b.end)),
        );
        return high >= -NEAR && low <= a.length() + NEAR;
    }
    true
}

/// Checks that loops enclose something and neither cross nor touch.
pub(crate) fn check_loops(loops: &[Loop]) -> Result<()> {
    let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
    if loops.is_empty() {
        return invalid("the boundary is empty");
    }
    for points in loops {
        if !points.iter().all(|p| p.is_finite()) {
            return invalid("coordinates must be finite");
        }
        if points.len() < 3 || edges(points).any(|e| e.length() < MIN_SIZE) {
            return invalid("a boundary needs at least three sides, none of them tiny");
        }
        if loop_area(points).abs() < MIN_SIZE * MIN_SIZE {
            return invalid("the boundary encloses nothing");
        }
    }
    let all: Vec<_> = loops
        .iter()
        .enumerate()
        .flat_map(|(l, points)| edges(points).enumerate().map(move |(i, e)| (l, i, e)))
        .collect();
    for (n, (l, i, a)) in all.iter().enumerate() {
        for (m, j, b) in &all[n + 1..] {
            let count = loops[*l].len();
            let next = l == m && ((i + 1) % count == *j || (j + 1) % count == *i);
            let clash = if next {
                // Neighbours share a corner, so only doubling back is wrong.
                let (first, second) = if (i + 1) % count == *j {
                    (a, b)
                } else {
                    (b, a)
                };
                side(*first, second.end).abs() < 0.01
                    && first.distance_along(second.end) < first.length()
            } else {
                meet(*a, *b)
            };
            if clash {
                return invalid("the boundary crosses or touches itself");
            }
        }
    }
    Ok(())
}
