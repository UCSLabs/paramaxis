//! Ground taken out for whatever is built into it.

use crate::geometry::MIN_SIZE;
use crate::slab::signed_area;
use crate::stair::prism;
use crate::{BuildingModel, Category, Color, Line2, Loop, Point2, Prism};

/// Something that ground is dug out for, down to its underside.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Digger {
    pub loops: Vec<Loop>,
    pub bottom: f64,
    /// Least and most x and y.
    bounds: [f64; 4],
}

fn bounds<'a>(points: impl Iterator<Item = &'a Point2>) -> [f64; 4] {
    let none = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    points.fold(none, |b, p| {
        [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]
    })
}

impl Digger {
    fn new(loops: Vec<Loop>, bottom: f64) -> Self {
        Self {
            bounds: bounds(loops.iter().flatten()),
            loops,
            bottom,
        }
    }

    pub fn covers(&self, p: Point2) -> bool {
        let inside = self.loops.iter().filter(|l| crate::slab::contains(l, p));
        inside.count() % 2 == 1
    }
}

impl BuildingModel {
    /// Floors and foundations, the deepest first.
    pub(crate) fn diggers(&self) -> Vec<Digger> {
        let floors = self.slabs().values();
        let floors = floors.filter(|s| s.category == Category::Floors);
        let floors = floors.map(|s| Digger::new(s.loops.clone(), s.bottom));
        let footings = self.components().values();
        let footings = footings.filter(|c| c.category == Category::Foundations);
        let footings = footings.flat_map(|c| c.real_parts());
        let footings = footings.map(|p| Digger::new(vec![p.outline.clone()], p.extent().0));
        let mut all: Vec<_> = floors.chain(footings).collect();
        all.sort_by(|a, b| a.bottom.total_cmp(&b.bottom));
        all
    }
}

/// The part of a shape where a sloping surface is above a height, or below it.
pub(crate) fn part(points: &[Point2], above: &dyn Fn(Point2) -> f64) -> Loop {
    let mut out = vec![];
    for (i, p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        let (a, b) = (above(*p), above(q));
        if a >= 0.0 {
            out.push(*p);
        }
        if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
            let t = a / (a - b);
            out.push(Point2::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t));
        }
    }
    out
}

/// A line in parts, each either inside or outside every hole.
pub(crate) fn split(line: Line2, diggers: &[Digger]) -> Vec<Line2> {
    let length = line.length();
    let edges = diggers.iter().flat_map(|d| &d.loops);
    let edges = edges.flat_map(|l| crate::slab::edges(l));
    let mut cuts: Vec<f64> = edges
        .filter_map(|edge| {
            let (a, b) = (line.left_of(edge.start), line.left_of(edge.end));
            let (c, d) = (edge.left_of(line.start), edge.left_of(line.end));
            ((a > 0.0) != (b > 0.0) && (c > 0.0) != (d > 0.0)).then_some(length * c / (c - d))
        })
        .collect();
    cuts.extend([0.0, length]);
    cuts.sort_by(f64::total_cmp);
    let parts = cuts.windows(2).filter(|w| w[1] - w[0] >= MIN_SIZE);
    parts.map(|w| line.part(w[0], w[1])).collect()
}

/// The middle of a closed shape, by its area.
pub(crate) fn centre(points: &[Point2]) -> Point2 {
    middle(points)
}

/// The middle of a shape, by its area.
pub(crate) fn middle(points: &[Point2]) -> Point2 {
    let o = points[0];
    let (mut x, mut y, mut twice) = (0.0, 0.0, 0.0);
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]].map(|p| (p.x - o.x, p.y - o.y));
        let cross = a.0 * b.1 - b.0 * a.1;
        twice += cross;
        x += (a.0 + b.0) * cross;
        y += (a.1 + b.1) * cross;
    }
    match twice.abs() < 1e-9 {
        true => o,
        false => Point2::new(o.x + x / twice / 3.0, o.y + y / twice / 3.0),
    }
}

/// What is left of one piece of ground, and how much was taken out.
pub(crate) fn dig(piece: &Prism, diggers: &[Digger], color: Color) -> (Vec<Prism>, f64) {
    let depth = piece.high - piece.low;
    let top = |p: Point2| piece.high + piece.rise_at(p);
    let here = bounds(piece.outline.iter());
    let near = |d: &&Digger| {
        let b = d.bounds;
        b[0] < here[2] && here[0] < b[2] && b[1] < here[3] && here[1] < b[3]
    };
    let highest = piece.extent().1;
    let mut left = vec![piece.outline.clone()];
    let (mut made, mut dug, mut touched) = (vec![], 0.0, false);
    // The same slope from another corner.
    let sloping = |outline: Loop| Prism {
        low: top(outline[0]) - depth,
        high: top(outline[0]),
        outline,
        ..piece.clone()
    };
    for digger in diggers.iter().filter(near) {
        if digger.bottom >= highest - 1.0 {
            continue;
        }
        let mut rest = vec![];
        for outline in left {
            let outline = [outline];
            let inside = crate::cut::pieces(&outline, &digger.loops, true);
            if inside.is_empty() {
                let [outline] = outline;
                rest.push(outline);
                continue;
            }
            touched = true;
            rest.extend(crate::cut::pieces(&outline, &digger.loops, false));
            for inside in inside {
                let over = part(&inside, &|p| top(p) - digger.bottom);
                let under = part(&inside, &|p| digger.bottom - top(p));
                let real = |l: &Loop| l.len() > 2 && signed_area(l).abs() > 1.0;
                if real(&under) {
                    made.push(sloping(under));
                }
                // Where the hole goes right through there is nothing left.
                let through = part(&over, &|p| top(p) - depth - digger.bottom);
                let over = part(&over, &|p| digger.bottom + depth - top(p));
                if real(&through) {
                    dug += signed_area(&through).abs() * depth;
                }
                if real(&over) {
                    let taken = top(middle(&over)) - digger.bottom;
                    dug += signed_area(&over).abs() * taken;
                    let bottoms = over.iter().map(|p| top(*p) - depth);
                    let low = bottoms.fold(f64::MAX, f64::min);
                    if low < digger.bottom - 1.0 {
                        made.push(Prism {
                            is_round: true,
                            in_plan: false,
                            ..prism(over, low, digger.bottom, color)
                        });
                    }
                }
            }
        }
        left = rest;
    }
    if !touched {
        return (vec![piece.clone()], 0.0);
    }
    made.extend(left.into_iter().map(sloping));
    (made, dug)
}
