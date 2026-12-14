//! Landings between the runs of a stair or a ramp, of any outline.

use serde::{Deserialize, Serialize};

use crate::slab::{flatten, signed_area};
use crate::stair::{Frame, Stair, hull, landing, winders};
use crate::{
    Boundary, Document, ElementId, Error, Line2, Loop, Point2, Result, Transaction, Transform,
    is_inside,
};

/// How far the end of a run may be from the edge of a landing.
const TOUCHING: f64 = 2.0;

/// A landing or a run that was sketched, in place of the usual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sketched {
    /// Which run it is, or is at the head of, from zero.
    pub after: usize,
    pub outline: Loop,
    /// How each edge curves. Empty if all are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<f64>,
}

impl Sketched {
    pub(crate) fn new(after: usize, outline: Loop, bulges: Vec<f64>) -> Self {
        Self {
            after,
            outline,
            bulges: match bulges.iter().all(|b| *b == 0.0) {
                true => vec![],
                false => bulges,
            },
        }
    }

    pub(crate) fn boundary(&self) -> Boundary {
        Boundary {
            bulges: match self.bulges.is_empty() {
                true => vec![],
                false => vec![self.bulges.clone()],
            },
            ..vec![self.outline.clone()].into()
        }
    }

    /// Anticlockwise, with its curves as short straight edges.
    pub(crate) fn flat(&self) -> Loop {
        let Boundary { loops, bulges, .. } = self.boundary();
        let mut outline = flatten(&loops, &bulges).remove(0);
        if signed_area(&outline) < 0.0 {
            outline.reverse();
        }
        outline
    }

    pub(crate) fn transform(&mut self, transform: &Transform) {
        for point in &mut self.outline {
            *point = transform.apply(*point);
        }
        if transform.is_mirrored() {
            self.bulges.iter_mut().for_each(|b| *b = -*b);
        }
    }
}

fn gap(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// The nearest place to a point on the edges of an outline, as which edge and
/// how far along it.
fn nearest(outline: &[Point2], p: Point2) -> (usize, f64, Point2) {
    let places = outline.iter().enumerate().map(|(i, a)| {
        let edge = Line2::new(*a, outline[(i + 1) % outline.len()]);
        let along = edge.distance_along(p).clamp(0.0, edge.length());
        (i, along, edge.at(along))
    });
    places
        .min_by(|a, b| gap(a.2, p).total_cmp(&gap(b.2, p)))
        .unwrap_or((0, 0.0, p))
}

/// An anticlockwise outline with every edge moved in, corner for corner.
pub(crate) fn moved_in(outline: &[Point2], by: f64) -> Loop {
    let count = outline.len();
    let way = |i: usize| {
        let (a, b) = (outline[i % count], outline[(i + 1) % count]);
        let length = gap(a, b).max(1e-9);
        ((b.x - a.x) / length, (b.y - a.y) / length)
    };
    let corner = |i: usize| {
        let (a, b) = (way(i + count - 1), way(i));
        let (x, y) = (-a.1 - b.1, a.0 + b.0);
        // No further than this from a corner that is very sharp.
        let size = by / (1.0 + a.0 * b.0 + a.1 * b.1).max(0.2);
        Point2::new(outline[i].x + x * size, outline[i].y + y * size)
    };
    (0..count).map(corner).collect()
}

/// The way round the inside of a landing between two places by its edge: to
/// the left as seen from the middle if `with`, and to the right if not. Empty
/// if there are no corners on the way.
pub(crate) fn way_round(
    outline: &[Point2],
    inset: f64,
    [from, to]: [Point2; 2],
    with: bool,
) -> Vec<Point2> {
    let mut inner = moved_in(outline, inset);
    if !with {
        inner.reverse();
    }
    let ((a, along, start), (b, until, end)) = (nearest(&inner, from), nearest(&inner, to));
    let count = inner.len();
    let corners = match (b + count - a) % count {
        0 if until < along => count,
        corners => corners,
    };
    let between: Vec<_> = (1..=corners).map(|i| inner[(a + i) % count]).collect();
    // Going nearly all the way round is only stepping back.
    let length = |places: &[Point2]| places.windows(2).map(|w| gap(w[0], w[1])).sum::<f64>();
    let around = length(&inner) + gap(inner[0], inner[count - 1]);
    let gone = length(&[&[start], &between[..], &[end]].concat());
    if corners == 0 || around - gone < inset * 3.0 {
        return vec![];
    }
    let way = std::iter::once(start).chain(between).chain([end]);
    let mut kept = vec![from];
    let way: Vec<_> = way.chain([to]).collect();
    for (i, p) in way.iter().enumerate().take(way.len() - 1) {
        let last = kept[kept.len() - 1];
        let next = way[i + 1..].iter().find(|n| gap(**n, *p) > 1.0);
        let next = next.copied().unwrap_or(to);
        // Straight on is no corner.
        let cross = (p.x - last.x) * (next.y - p.y) - (p.y - last.y) * (next.x - p.x);
        let bends = cross.abs() > 0.01 * gap(last, *p) * gap(*p, next);
        if gap(last, *p) > 1.0 && bends {
            kept.push(*p);
        }
    }
    kept.remove(0);
    kept
}

impl Stair {
    /// Whether steps go round between a run and the next.
    fn is_wound(&self, after: usize, is_ramp: bool) -> bool {
        let (from, to) = (self.runs[after], self.runs[after + 1]);
        self.winders && !is_ramp && winders(Frame::new(from), Frame::new(to), self.width).is_some()
    }

    pub(crate) fn sketched_after(&self, after: usize) -> Option<Loop> {
        let mut all = self.landings.iter();
        all.find(|l| l.after == after).map(Sketched::flat)
    }

    /// The landing at the head of a run.
    pub(crate) fn landing_after(&self, after: usize) -> Loop {
        self.sketched_after(after).unwrap_or_else(|| {
            let [from, to] = [after, after + 1].map(|i| Frame::new(self.runs[i]));
            let usual = landing(from, to, self.width);
            if !self.is_run_sketched(after) && !self.is_run_sketched(after + 1) {
                return usual;
            }
            // As wide as they are where they meet it.
            let end = from.line.length();
            let head = self.run_sides(after).across(&from, end, false, 0.0);
            let foot = self.run_sides(after + 1).across(&to, 0.0, true, 0.0);
            hull([usual, vec![head.start, head.end, foot.start, foot.end]].concat())
        })
    }

    /// Whether an outline reaches the middle of both runs that it is between.
    fn joins(&self, outline: &[Point2], after: usize) -> bool {
        let ends = [self.runs[after].end, self.runs[after + 1].start];
        let reaches = |p: Point2| is_inside(outline, p) || gap(nearest(outline, p).2, p) < TOUCHING;
        ends.into_iter().all(reaches)
    }

    pub(crate) fn check_landings(&self) -> Result<()> {
        for (i, landing) in self.landings.iter().enumerate() {
            landing.boundary().check_edges()?;
            let twice = self.landings[..i].iter().any(|l| l.after == landing.after);
            let is_between = self.sweep.is_none() && landing.after + 1 < self.runs.len();
            if twice || !is_between || !self.joins(&landing.flat(), landing.after) {
                return Err(Error::InvalidValue(
                    "a landing has to reach the runs on both sides of it".into(),
                ));
            }
        }
        Ok(())
    }
}

impl Document {
    /// The outlines of the landings of a stair or ramp, going up. Those where
    /// steps go round are left out.
    pub fn stair_landings(&self, id: ElementId) -> Result<Boundary> {
        let stair = self.stair(id)?;
        let is_ramp = self.stair_rules(self.type_of(id)?)?.is_ramp();
        let mut found = Boundary::default();
        if stair.sweep.is_some() {
            return Ok(found);
        }
        for after in 0..stair.runs.len().saturating_sub(1) {
            if stair.is_wound(after, is_ramp) {
                continue;
            }
            let sketched = stair.landings.iter().find(|l| l.after == after);
            let outline = match sketched {
                Some(landing) => landing.outline.clone(),
                None => stair.landing_after(after),
            };
            let bulges = sketched.map(|l| l.bulges.clone()).unwrap_or_default();
            found.bulges.push(match bulges.is_empty() {
                true => vec![0.0; outline.len()],
                false => bulges,
            });
            found.loops.push(outline);
        }
        if found.bulges.iter().flatten().all(|b| *b == 0.0) {
            found.bulges.clear();
        }
        Ok(found)
    }

    pub fn has_sketched_landings(&self, id: ElementId) -> bool {
        self.stair(id).is_ok_and(|s| !s.landings.is_empty())
    }
}

impl Transaction<'_> {
    /// Gives every landing of a stair or ramp an outline of its own, in any
    /// order, or the usual one again.
    pub fn set_stair_landings(&mut self, id: ElementId, to: Option<Boundary>) -> Result<()> {
        let Some(to) = to else {
            return self.update_stair(id, |s| s.landings.clear());
        };
        to.check_edges()?;
        let stair = self.stair(id)?.clone();
        let is_ramp = self.stair_rules(self.type_of(id)?)?.is_ramp();
        let between = match stair.sweep {
            Some(_) => 0,
            None => stair.runs.len() - 1,
        };
        let mut wanted: Vec<_> = (0..between)
            .filter(|i| !stair.is_wound(*i, is_ramp))
            .collect();
        // Those that are out of use for now stay.
        let kept = stair.landings.iter().filter(|l| !wanted.contains(&l.after));
        let mut landings: Vec<_> = kept.cloned().collect();
        let (count, given) = (wanted.len(), to.loops.len());
        for (i, outline) in to.loops.into_iter().enumerate() {
            let bulges = to.bulges.get(i).cloned().unwrap_or_default();
            let mut landing = Sketched::new(0, outline, bulges);
            let flat = landing.flat();
            let Some(at) = wanted.iter().position(|w| stair.joins(&flat, *w)) else {
                return Err(Error::InvalidValue(
                    "each outline has to reach the head of one run and the foot of the next".into(),
                ));
            };
            landing.after = wanted.remove(at);
            landings.push(landing);
        }
        if !wanted.is_empty() {
            return Err(Error::InvalidValue(format!(
                "the stair has {count} landings, and there are outlines for {given}"
            )));
        }
        landings.sort_by_key(|l| l.after);
        self.update_stair(id, |s| s.landings = landings)
    }
}
