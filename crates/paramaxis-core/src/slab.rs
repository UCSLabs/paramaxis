//! Floors, ceilings and flat roofs: a boundary given some thickness.

use crate::geometry::{MAX_BULGE, MIN_SIZE};
use crate::roof::{RoofFace, SLOPES, roof_faces};
use crate::{Category, Coat, ElementId, Error, Layers, Line2, Point2, Result, RoofProfile};

/// A closed outline. The last point joins back to the first.
pub type Loop = Vec<Point2>;

/// The outline of a floor, ceiling or roof, and for a roof how it slopes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Boundary {
    pub loops: Vec<Loop>,
    /// The angle of each edge of each loop in radians, or `None` for a gable.
    /// Empty if it is flat.
    pub slopes: Vec<Vec<Option<f64>>>,
    /// How each edge curves, as [`Line2::bulge`]. Empty if all are straight.
    pub bulges: Vec<Vec<f64>>,
    /// For a roof shaped from the side instead, or anything that slopes one
    /// way as a [`crate::SlopeArrow`] says.
    pub profile: Option<RoofProfile>,
}

/// Loops with their curved edges divided into nearly straight ones.
pub(crate) fn flatten(loops: &[Loop], bulges: &[Vec<f64>]) -> Vec<Loop> {
    if bulges.is_empty() {
        return loops.to_vec();
    }
    let flat = |(points, bulges): (&Loop, &Vec<f64>)| {
        let edges = edges(points).zip(bulges);
        let points = edges.flat_map(|(e, bulge)| {
            let mut points = Line2::arc(e.start, e.end, *bulge).points();
            points.pop();
            points
        });
        points.collect()
    };
    loops.iter().zip(bulges).map(flat).collect()
}

impl From<Vec<Loop>> for Boundary {
    fn from(loops: Vec<Loop>) -> Self {
        Self {
            loops,
            slopes: vec![],
            bulges: vec![],
            profile: None,
        }
    }
}

impl Boundary {
    /// Every edge of every loop, curves and all.
    pub fn edges(&self) -> Vec<Line2> {
        let loops = self.loops.iter().enumerate().flat_map(|(l, points)| {
            edges(points).enumerate().map(move |(i, edge)| {
                let bulge = self.bulges.get(l).and_then(|b| b.get(i));
                Line2::arc(edge.start, edge.end, bulge.copied().unwrap_or_default())
            })
        });
        loops.collect()
    }

    /// Checks the loops alone, curves and all.
    pub(crate) fn check_edges(&self) -> Result<()> {
        if self.bulges.is_empty() {
            return check_loops(&self.loops);
        }
        let counts = self.bulges.iter().map(Vec::len);
        if !counts.eq(self.loops.iter().map(Vec::len)) {
            return Err(Error::InvalidValue(
                "every edge needs to be straight or a curve".into(),
            ));
        }
        let mut bulges = self.bulges.iter().flatten();
        if bulges.any(|b| !(b.is_finite() && b.abs() <= MAX_BULGE)) {
            return Err(Error::InvalidValue("an arc turns too far".into()));
        }
        check_loops(&flatten(&self.loops, &self.bulges))
    }

    pub(crate) fn check(&self, category: Category) -> Result<()> {
        self.check_edges()?;
        if let Some(profile) = &self.profile {
            let arrow = profile.arrow().is_some();
            if arrow && !self.slopes.is_empty() {
                return Err(Error::InvalidValue(
                    "a roof slopes by its edges or by a slope arrow, not both".into(),
                ));
            }
            if (category != Category::Roofs && !arrow) || !self.slopes.is_empty() {
                return Err(Error::InvalidValue(
                    "only a roof whose edges do not slope can be shaped from the side".into(),
                ));
            }
            return profile
                .faces(&flatten(&self.loops, &self.bulges))
                .map(|_| ());
        }
        if self.slopes.is_empty() {
            return Ok(());
        }
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        if category != Category::Roofs {
            return invalid("only the edges of a roof can slope, but a slope arrow will do");
        }
        if self.bulges.iter().flatten().any(|b| *b != 0.0) {
            return invalid("a sloping roof cannot have curved edges");
        }
        let counts = |l: &[Vec<Option<f64>>]| l.iter().map(Vec::len).collect::<Vec<_>>();
        if counts(&self.slopes) != self.loops.iter().map(Vec::len).collect::<Vec<_>>() {
            return invalid("every edge of a sloping roof needs a slope or a gable");
        }
        let angles = self.slopes.iter().flatten().flatten();
        if angles.clone().any(|a| !SLOPES.contains(&a.to_degrees())) {
            return invalid("roofs slope between 1 and 80 degrees");
        }
        roof_faces(&self.loops, &self.slopes).map(|_| ())
    }
}

/// A floor, ceiling or roof as built.
#[derive(Debug, Clone, PartialEq)]
pub struct SlabShape {
    pub id: ElementId,
    pub category: Category,
    /// Outlines and the holes in them, in any order.
    pub loops: Vec<Loop>,
    /// Elevations.
    pub bottom: f64,
    pub top: f64,
    /// The parts of a sloping roof, with heights above `bottom`. Empty if flat.
    pub faces: Vec<RoofFace>,
    /// Measured straight up.
    pub thickness: f64,
    /// How its top and its bottom look, where a material says.
    pub coats: [Option<Coat>; 2],
    pub layers: Layers,
    /// The roof that it stops at.
    pub joined: Option<ElementId>,
}

/// One connected part of a slab.
#[derive(Debug, Clone, PartialEq)]
pub struct Region<'a> {
    pub outline: &'a [Point2],
    pub holes: Vec<&'a [Point2]>,
}

impl SlabShape {
    /// Only what is between two shares of the way down through it.
    pub(crate) fn sliced(&self, [from, to]: [f64; 2]) -> Self {
        let mut part = self.clone();
        let up = self.thickness * (1.0 - to);
        let leaning = self.faces.iter().filter(|f| !f.leans.is_empty());
        for face in leaning {
            for ((from, _), (to, _)) in face.corners.iter().zip(face.corners_up(up)) {
                let corners = self.loops.iter().zip(&mut part.loops);
                for (old, new) in corners.flat_map(|(a, b)| a.iter().zip(b)) {
                    if (old.x - from.x).hypot(old.y - from.y) < 0.1 {
                        *new = to;
                    }
                }
            }
        }
        for face in &mut part.faces {
            face.corners = face.corners_up(up);
        }
        part.bottom += up;
        part.top -= self.thickness * from;
        part.thickness *= to - from;
        part.layers = Layers::default();
        part
    }

    /// Its layers by themselves, from the top, with how each looks. None if
    /// there is only one and no material for it.
    pub fn each_layer(&self) -> Vec<(Self, Option<Coat>)> {
        crate::material::each_layer(&self.layers, |part| self.sliced(part))
    }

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

    /// Elevation of the underside at a point in plan, if it is covered there.
    pub fn underside(&self, p: Point2) -> Option<f64> {
        if self.faces.is_empty() {
            return self.covers(p).then_some(self.bottom);
        }
        let at = |x: f64, y: f64| {
            let p = Point2::new(p.x + x, p.y + y);
            self.faces.iter().find(|f| f.covers(p))
        };
        // Right on a ridge, rounding can leave it between two faces.
        let beside = || {
            let around = [(0.1, 0.0), (-0.1, 0.0), (0.0, 0.1), (0.0, -0.1)];
            let mut around = around.into_iter().filter(|_| self.covers(p));
            around.find_map(|(x, y)| at(x, y))
        };
        let face = at(0.0, 0.0).or_else(beside)?;
        Some(self.bottom + face.height_at(p))
    }

    /// Hips, valleys and ridges in plan. Those between two faces appear twice.
    pub fn ridges(&self) -> Vec<Line2> {
        let sides = self.faces.iter().flat_map(|f| {
            let corners: Vec<_> = f.corners.iter().map(|(p, _)| *p).collect();
            edges(&corners).collect::<Vec<_>>()
        });
        sides
            .filter(|e| !self.is_rim(*e) && !self.is_seam(*e))
            .collect()
    }

    /// Whether the edge of a face only divides it for convenience, with more of
    /// the same slope on the other side.
    pub fn is_seam(&self, edge: Line2) -> bool {
        let middle = edge.at(edge.length() / 2.0);
        let (dx, dy) = (edge.end.x - edge.start.x, edge.end.y - edge.start.y);
        let (x, y) = (-dy / edge.length(), dx / edge.length());
        let beside = |by: f64| {
            let p = Point2::new(middle.x + x * by, middle.y + y * by);
            self.faces.iter().find(|f| f.covers(p))
        };
        match (beside(1.0), beside(-1.0)) {
            (Some(a), Some(b)) => a.edge == b.edge && a.pitch == b.pitch && a.base == b.base,
            _ => false,
        }
    }

    /// Whether the edge of a face lies on the outline.
    pub fn is_rim(&self, edge: Line2) -> bool {
        let middle = edge.at(edge.length() / 2.0);
        let outline = self.loops.iter().flat_map(|l| edges(l));
        outline.into_iter().any(|e| {
            let along = e.distance_along(middle);
            side(e, middle).abs() < 1.0 && along > 0.0 && along < e.length()
        })
    }

    /// Area of the top, measured along the slope of a roof.
    pub fn area(&self) -> f64 {
        if !self.faces.is_empty() {
            return self.faces.iter().map(RoofFace::area).sum();
        }
        let region = |r: &Region<'_>| {
            let holes: f64 = r.holes.iter().map(|h| signed_area(h).abs()).sum();
            signed_area(r.outline).abs() - holes
        };
        self.regions().iter().map(region).sum()
    }

    /// Length of every edge, around holes as well.
    pub fn perimeter(&self) -> f64 {
        let edges = self.loops.iter().flat_map(|l| edges(l));
        edges.map(|e| e.length()).sum()
    }

    pub fn volume(&self) -> f64 {
        if self.faces.is_empty() {
            return self.area() * self.thickness;
        }
        // Right however its sides lean, as they are flat.
        let plan = |f: &RoofFace, up: f64| {
            let outline: Loop = f.corners_up(up).iter().map(|(p, _)| *p).collect();
            signed_area(&outline).abs()
        };
        let whole = |f: &RoofFace| match f.leans.is_empty() {
            true => plan(f, 0.0),
            false => {
                let [low, middle, high] = [0.0, 0.5, 1.0].map(|t| plan(f, self.thickness * t));
                (low + 4.0 * middle + high) / 6.0
            }
        };
        self.faces.iter().map(whole).sum::<f64>() * self.thickness
    }
}

pub(crate) fn edges(points: &[Point2]) -> impl Iterator<Item = Line2> {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| Line2::new(*a, *b))
}

/// Area of a loop, positive if it runs anticlockwise.
pub(crate) fn signed_area(points: &[Point2]) -> f64 {
    // Measured from the first corner, so that large coordinates lose nothing.
    let o = points[0];
    let twice: f64 = edges(points)
        .map(|e| (e.start.x - o.x) * (e.end.y - o.y) - (e.end.x - o.x) * (e.start.y - o.y))
        .sum();
    twice / 2.0
}

/// Whether a loop is a hole in those around it.
pub(crate) fn is_hole(loops: &[Loop], i: usize) -> bool {
    let around = loops.iter().enumerate();
    around
        .filter(|(j, l)| *j != i && contains(l, loops[i][0]))
        .count()
        % 2
        == 1
}

/// Whether a point is inside a closed outline.
pub fn is_inside(points: &[Point2], p: Point2) -> bool {
    contains(points, p)
}

pub(crate) fn contains(points: &[Point2], p: Point2) -> bool {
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
        if signed_area(points).abs() < MIN_SIZE * MIN_SIZE {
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
