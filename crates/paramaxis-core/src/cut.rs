//! Taking shafts and other openings out of floors, ceilings and roofs.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

use crate::roof::RoofFace;
use crate::slab::signed_area;
use crate::{ElementId, Line2, Loop, Point2, SlabShape, Through};

/// A shaft as built: a hole through every floor, ceiling and roof it meets.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaftShape {
    pub id: ElementId,
    pub loops: Vec<Loop>,
    /// Elevations.
    pub bottom: f64,
    pub top: f64,
    /// The one thing it goes through, if not all it meets.
    pub through: Option<Through>,
}

type Contour = Vec<[f64; 2]>;

fn contours(loops: &[Loop]) -> Vec<Contour> {
    let contour = |l: &Loop| l.iter().map(|p| [p.x, p.y]).collect();
    loops.iter().map(contour).collect()
}

/// Combines two sets of loops, in each of which one inside another is a hole.
/// Returns separate shapes, each an outline and then any holes in it.
fn combine(a: &[Loop], b: &[Loop], rule: OverlayRule) -> Vec<Vec<Loop>> {
    let shapes = contours(a).overlay(&contours(b), rule, FillRule::EvenOdd);
    let back = |c: Contour| c.into_iter().map(|[x, y]| Point2::new(x, y)).collect();
    let shapes = shapes.into_iter();
    shapes
        .map(|s| s.into_iter().map(back).collect::<Vec<Loop>>())
        .filter(|s: &Vec<Loop>| s.first().is_some_and(|l| signed_area(l).abs() > 1.0))
        .collect()
}

/// The first set with only what is in the second, or only what is not, divided
/// until no part has a hole. All run anticlockwise.
pub(crate) fn pieces(a: &[Loop], b: &[Loop], within: bool) -> Vec<Loop> {
    let rule = match within {
        true => OverlayRule::Intersect,
        false => OverlayRule::Difference,
    };
    let parts = combine(a, b, rule).into_iter().flat_map(without_holes);
    parts
        .map(|mut l| {
            if signed_area(&l) < 0.0 {
                l.reverse();
            }
            l
        })
        .collect()
}

/// Every edge of what two sets of loops have in common, holes included.
pub(crate) fn common(a: &[Loop], b: &[Loop]) -> Vec<Loop> {
    let shapes = combine(a, b, OverlayRule::Intersect);
    shapes.into_iter().flatten().collect()
}

/// What of some loops is inside an outline, however little that is. One inside
/// another is a hole, and each shape that is left is an outline and its holes.
pub fn within(loops: &[Loop], outline: &Loop) -> Vec<Vec<Loop>> {
    let outline = contours(std::slice::from_ref(outline));
    let shapes = contours(loops).overlay(&outline, OverlayRule::Intersect, FillRule::EvenOdd);
    let back = |c: Contour| c.into_iter().map(|[x, y]| Point2::new(x, y)).collect();
    let shapes = shapes.into_iter();
    shapes.map(|s| s.into_iter().map(back).collect()).collect()
}

/// The outer edges of shapes merged together, without any corners too close to
/// tell apart.
pub(crate) fn outsides(shapes: impl Iterator<Item = Loop>) -> Vec<Loop> {
    // All the same way round, so that where they overlap still counts as inside.
    let shapes = shapes.map(|mut l| {
        if signed_area(&l) < 0.0 {
            l.reverse();
        }
        l
    });
    let shapes = contours(&shapes.collect::<Vec<_>>());
    let nothing: Vec<Contour> = vec![];
    let merged = shapes.overlay(&nothing, OverlayRule::Union, FillRule::NonZero);
    let outsides = merged.into_iter().filter_map(|s| s.into_iter().next());
    let loops = outsides.map(|c| {
        let mut points: Loop = c.into_iter().map(|[x, y]| Point2::new(x, y)).collect();
        points.dedup_by(|a, b| (a.x - b.x).hypot(a.y - b.y) < 2.0);
        points
    });
    loops.filter(|l| l.len() >= 3).collect()
}

/// The first set without the second, as separate shapes.
pub(crate) fn less(a: &[Loop], b: &[Loop]) -> Vec<Vec<Loop>> {
    combine(a, b, OverlayRule::Difference)
}

/// Everything in any of several outlines, with the gaps left between them as holes.
pub(crate) fn union(outlines: &[Loop]) -> Vec<Loop> {
    // All the same way round, so that where they overlap still counts as inside.
    let mut outlines = outlines.to_vec();
    for outline in &mut outlines {
        if signed_area(outline) < 0.0 {
            outline.reverse();
        }
    }
    let nothing: Vec<Contour> = vec![];
    let merged = contours(&outlines).overlay(&nothing, OverlayRule::Union, FillRule::NonZero);
    let back = |c: Contour| -> Loop { c.into_iter().map(|[x, y]| Point2::new(x, y)).collect() };
    let loops = merged.into_iter().flatten().map(back);
    loops.filter(|l| signed_area(l).abs() > 1.0).collect()
}

/// What loops cover together, where those that run clockwise are holes.
pub(crate) fn covered(loops: &[Loop]) -> Vec<Loop> {
    let nothing: Vec<Contour> = vec![];
    let merged = contours(loops).overlay(&nothing, OverlayRule::Union, FillRule::NonZero);
    let back = |c: Contour| -> Loop { c.into_iter().map(|[x, y]| Point2::new(x, y)).collect() };
    let loops = merged.into_iter().flatten().map(back);
    loops.filter(|l| signed_area(l).abs() > 1.0).collect()
}

/// Divides a shape until none of its parts has a hole.
fn without_holes(shape: Vec<Loop>) -> Vec<Loop> {
    let Some(hole) = shape.get(1) else {
        return shape;
    };
    let range = |points: &Loop, of: fn(&Point2) -> f64| {
        let low = points.iter().map(of).fold(f64::INFINITY, f64::min);
        (low, points.iter().map(of).fold(f64::NEG_INFINITY, f64::max))
    };
    let (left, right) = range(hole, |p| p.x);
    let middle = (left + right) / 2.0;
    let (x0, x1) = range(&shape[0], |p| p.x);
    let (y0, y1) = range(&shape[0], |p| p.y);
    let half = |a: f64, b: f64| {
        let corners = [(a, y0 - 1.0), (b, y0 - 1.0), (b, y1 + 1.0), (a, y1 + 1.0)];
        vec![corners.map(|(x, y)| Point2::new(x, y)).to_vec()]
    };
    [half(x0 - 1.0, middle), half(middle, x1 + 1.0)]
        .iter()
        .flat_map(|half| combine(&shape, half, OverlayRule::Intersect))
        .flat_map(without_holes)
        .collect()
}

/// How far a point leans, going by the side of a face that it is on.
pub(crate) fn lean_at(face: &RoofFace, p: Point2) -> (f64, f64) {
    let count = face.leans.len();
    let sides = (0..count).map(|i| (i, (i + 1) % count));
    let mut found = sides.filter_map(|(i, j)| {
        let side = Line2::new(face.corners[i].0, face.corners[j].0);
        let length = side.length();
        let along = side.distance_along(p);
        let is_on = side.left_of(p).abs() < 0.1 && along > -0.1 && along < length + 0.1;
        let share = (along / length).clamp(0.0, 1.0);
        let (a, b) = (face.leans[i], face.leans[j]);
        is_on.then_some((a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share))
    });
    found.next().unwrap_or((0.0, 0.0))
}

pub(crate) fn is_around(loops: &[Loop], p: Point2) -> bool {
    let mut sides = loops.iter().flat_map(|l| crate::slab::edges(l));
    sides.any(|e| {
        let along = e.distance_along(p);
        e.left_of(p).abs() < 0.1 && along > -0.1 && along < e.length() + 0.1
    })
}

impl SlabShape {
    /// What an opening square to a slope leaves on the underside, given its
    /// outline on top. None if it is not all within one slope.
    pub(crate) fn squared(&self, loops: &[Loop]) -> Option<Vec<Loop>> {
        self.faces.iter().find_map(|face| {
            let (x, y) = face.lean(self.thickness);
            let under = loops.iter().map(|l| {
                let moved = l.iter().map(|p| Point2::new(p.x - x, p.y - y));
                moved.collect::<Loop>()
            });
            let under: Vec<_> = under.collect();
            let outline = [face.outline()];
            let is_in = |l: &[Loop]| combine(l, &outline, OverlayRule::Difference).is_empty();
            (is_in(loops) && is_in(&under)).then_some(under)
        })
    }

    /// Whether any of it is where an opening would go.
    pub(crate) fn meets(&self, loops: &[Loop]) -> bool {
        !combine(&self.loops, loops, OverlayRule::Intersect).is_empty()
    }

    /// Takes out whichever shafts pass through it.
    pub(crate) fn cut<'a>(&mut self, shafts: impl IntoIterator<Item = &'a ShaftShape>) {
        let mut whole = None;
        for shaft in shafts {
            let mut loops = &shaft.loops;
            let under;
            let mut is_square = false;
            if let Some(through) = shaft.through {
                if through.host != self.id {
                    continue;
                }
                if through.is_square && !self.faces.is_empty() {
                    // Judged before anything else was taken out.
                    let whole: &Self = whole.get_or_insert_with(|| self.clone());
                    if let Some(squared) = whole.squared(&shaft.loops) {
                        under = squared;
                        (loops, is_square) = (&under, true);
                    }
                }
            } else if shaft.bottom >= self.top - 0.1 || shaft.top <= self.bottom + 0.1 {
                // One that only comes up to its surface does not break through.
                continue;
            }
            let less = |from: &[Loop]| combine(from, loops, OverlayRule::Difference);
            if !self.meets(loops) {
                continue;
            }
            self.loops = less(&self.loops).into_iter().flatten().collect();
            let faces = std::mem::take(&mut self.faces).into_iter();
            self.faces = faces
                .flat_map(|face| {
                    let left = less(&[face.outline()]).into_iter().flat_map(without_holes);
                    left.map(|mut outline| {
                        if signed_area(&outline) < 0.0 {
                            outline.reverse();
                        }
                        let mut leans = vec![];
                        if is_square || !face.leans.is_empty() {
                            let lean = |p: &Point2| match is_around(loops, *p) {
                                true if is_square => face.lean(1.0),
                                _ => lean_at(&face, *p),
                            };
                            leans = outline.iter().map(lean).collect();
                            if leans.iter().all(|l| *l == (0.0, 0.0)) {
                                leans.clear();
                            }
                        }
                        let corners = outline.into_iter().map(|p| (p, face.height_at(p)));
                        RoofFace {
                            leans,
                            corners: corners.collect(),
                            ..face.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                })
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, size: f64) -> Loop {
        let corners = [(x, y), (x + size, y), (x + size, y + size), (x, y + size)];
        corners.map(|(x, y)| Point2::new(x, y)).to_vec()
    }

    #[test]
    fn parts_without_holes_add_up() {
        let far = 1e6;
        let holes = [
            square(far + 100.0, 100.0, 100.0),
            square(far + 600.0, 500.0, 200.0),
        ];
        let mut shape = vec![square(far, 0.0, 1000.0)];
        shape.extend(holes);
        let parts = without_holes(shape);
        let area: f64 = parts.iter().map(|l| signed_area(l).abs()).sum();
        assert!((area - 950_000.0).abs() < 1.0, "{area}");
    }

    #[test]
    fn a_hole_over_another_stays_empty() {
        let slab = [square(0.0, 0.0, 1000.0), square(200.0, 200.0, 300.0)];
        let shaft = [square(300.0, 300.0, 400.0)];
        let left = combine(&slab, &shaft, OverlayRule::Difference);
        let area = |l: &Loop| signed_area(l).abs();
        let holes: f64 = left[0][1..].iter().map(area).sum();
        assert_eq!(left.len(), 1);
        assert!(
            (holes - (90_000.0 + 160_000.0 - 40_000.0)).abs() < 1.0,
            "{holes}"
        );
    }
}
