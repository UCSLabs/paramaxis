//! Roofs with a shape drawn from the side, the same all the way along.

use serde::{Deserialize, Serialize};

use crate::geometry::{MAX_BULGE, MIN_SIZE};
use crate::roof::{RoofFace, SLOPES};
use crate::{Boundary, Category, ElementId, Error, Line2, Loop, Point2, Result, Transaction};

/// The underside of a roof as seen from the side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofProfile {
    /// Runs across the roof in plan. Beyond its ends the roof carries on at
    /// the slope that it has there.
    pub across: Line2,
    /// Each a share of the way along that line, and a height above the roof's
    /// own.
    pub points: Vec<Point2>,
    /// How each part between two points curves, as [`Line2::bulge`]. Empty if
    /// all are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<f64>,
}

/// Slopes the whole of a floor, ceiling, roof or soffit one way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlopeArrow {
    /// From its tail to its head, in plan.
    pub line: Line2,
    /// How far above the height of the whole thing it is at each end.
    pub tail: f64,
    pub head: f64,
}

impl SlopeArrow {
    /// The angle it rises at from tail to head, in radians.
    pub fn angle(&self) -> f64 {
        ((self.head - self.tail) / self.line.length()).atan()
    }

    /// The same arrow with its head moved up or down to give it an angle.
    pub fn at_angle(self, angle: f64) -> Self {
        Self {
            head: self.tail + self.line.length() * angle.tan(),
            ..self
        }
    }
}

impl From<SlopeArrow> for RoofProfile {
    fn from(arrow: SlopeArrow) -> Self {
        Self {
            across: arrow.line,
            points: vec![Point2::new(0.0, arrow.tail), Point2::new(1.0, arrow.head)],
            bulges: vec![],
        }
    }
}

fn invalid<T>(why: &str) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}

/// The line through points given as distances across and heights. If it is
/// curved, each arc goes through three of them and ends where the next starts.
pub fn profile_lines(points: &[Point2], curved: bool) -> Vec<Line2> {
    let straight = || points.windows(2).map(|w| Line2::new(w[0], w[1]));
    if !curved {
        return straight().collect();
    }
    let arcs = points.windows(3).step_by(2);
    let mut lines: Vec<_> = arcs.map(|w| Line2::through(w[0], w[1], w[2])).collect();
    if points.len().is_multiple_of(2) {
        // One is left over, and cannot make an arc by itself.
        lines.extend(straight().next_back());
    }
    lines
}

impl RoofProfile {
    /// The arrow that would give the same shape, if it is a single slope.
    pub fn arrow(&self) -> Option<SlopeArrow> {
        let ([a, b], []) = (&self.points[..], &self.bulges[..]) else {
            return None;
        };
        let length = self.across.length();
        Some(SlopeArrow {
            line: Line2::new(self.across.at(a.x * length), self.across.at(b.x * length)),
            tail: a.y,
            head: b.y,
        })
    }

    /// Its points in millimetres, with curves as short straight parts.
    fn outline(&self) -> Vec<Point2> {
        let length = self.across.length();
        let at = |p: &Point2| Point2::new(p.x * length, p.y);
        let mut outline: Vec<Point2> = self.points.first().map(at).into_iter().collect();
        for (i, w) in self.points.windows(2).enumerate() {
            let bulge = self.bulges.get(i).copied().unwrap_or(0.0);
            let part = Line2::arc(at(&w[0]), at(&w[1]), bulge).points();
            outline.extend(part.into_iter().skip(1));
        }
        outline
    }

    pub(crate) fn check(&self) -> Result<()> {
        let numbers = self.points.iter().flat_map(|p| [p.x, p.y]);
        let ends = [self.across.start, self.across.end];
        let mut numbers = numbers.chain(ends.into_iter().flat_map(|p| [p.x, p.y]));
        if !numbers.all(f64::is_finite) || self.across.is_arc() {
            return invalid("the shape of the roof makes no sense");
        }
        if self.points.len() < 2 || self.across.length() < MIN_SIZE {
            return invalid("the shape of a roof needs two points or more");
        }
        let fits = self.bulges.is_empty() || self.bulges.len() + 1 == self.points.len();
        let mut bulges = self.bulges.iter();
        if !fits || !bulges.all(|b| b.is_finite() && b.abs() <= MAX_BULGE) {
            return invalid("an arc turns too far");
        }
        let steepest = SLOPES.end().to_radians().tan();
        let outline = self.outline();
        let parts = outline.windows(2);
        for (along, up) in parts.map(|w| (w[1].x - w[0].x, w[1].y - w[0].y)) {
            if along < 0.5 || up.abs() > along * steepest {
                return invalid(
                    "the shape of a roof has to go from one side to the other, no steeper than \
                     80 degrees",
                );
            }
        }
        Ok(())
    }

    /// The flat parts of the roof over a footprint.
    pub(crate) fn faces(&self, loops: &[Loop]) -> Result<Vec<RoofFace>> {
        self.check()?;
        let outline = self.outline();
        let (ux, uy) = self.across.direction_at(0.0);
        let start = self.across.start;
        // Along the line, and then to its left.
        let at = |along: f64, left: f64| {
            Point2::new(
                start.x + ux * along - uy * left,
                start.y + uy * along + ux * left,
            )
        };
        let corners = || loops.iter().flatten();
        let far = |of: &dyn Fn(&Point2) -> f64| {
            let (low, high) = corners().fold((f64::MAX, f64::MIN), |(a, b), p| {
                (a.min(of(p)), b.max(of(p)))
            });
            [low - 1000.0, high + 1000.0]
        };
        let [first, last] = far(&|p| (p.x - start.x) * ux + (p.y - start.y) * uy);
        let [right, left] = far(&|p| (p.y - start.y) * ux - (p.x - start.x) * uy);
        let count = outline.len() - 1;
        let mut faces = vec![];
        for (i, w) in outline.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let from = if i == 0 { first.min(a.x) } else { a.x };
            let to = if i + 1 == count { last.max(b.x) } else { b.x };
            let strip = vec![at(from, right), at(to, right), at(to, left), at(from, left)];
            let slope = (b.y - a.y) / (b.x - a.x);
            // The face is on the left of the edge that it rises from.
            let (edge, base) = match slope >= 0.0 {
                true => (Line2::new(at(a.x, 1000.0), at(a.x, 0.0)), a.y),
                false => (Line2::new(at(b.x, 0.0), at(b.x, 1000.0)), b.y),
            };
            for part in crate::cut::pieces(loops, &[strip], true) {
                let mut face = RoofFace {
                    leans: vec![],
                    corners: vec![],
                    pitch: slope.abs(),
                    edge,
                    base,
                };
                let corners = part.into_iter().map(|p| (p, face.height_at(p)));
                face.corners = corners.collect();
                faces.push(face);
            }
        }
        match faces.is_empty() {
            true => invalid("the roof covers nothing"),
            false => Ok(faces),
        }
    }
}

impl Transaction<'_> {
    /// Adds a roof shaped by its underside as seen from the side: points along
    /// `across` in millimetres, with heights above the level. It goes `depth`
    /// to the left of that line. See [`profile_lines`] for how it can curve.
    pub fn create_extruded_roof(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        across: Line2,
        points: &[Point2],
        depth: f64,
        curved: bool,
    ) -> Result<ElementId> {
        if self.category(type_id)? != Category::Roofs {
            return invalid("that is not a type of roof");
        }
        let [Some(first), Some(last)] = [points.first(), points.last()] else {
            return invalid("the shape of a roof needs two points or more");
        };
        if !(depth.is_finite() && depth >= MIN_SIZE) || across.length() < MIN_SIZE {
            return invalid("a roof needs a width and a depth");
        }
        // The same way round, whichever way it was drawn.
        let mut points = points.to_vec();
        let (first, last) = match first.x <= last.x {
            true => (first.x, last.x),
            false => {
                points.reverse();
                (last.x, first.x)
            }
        };
        let width = last - first;
        if !(width.is_finite() && width >= MIN_SIZE) {
            return invalid("a roof needs a width and a depth");
        }
        let lines = profile_lines(&points, curved);
        let heights = lines.iter().flat_map(|l| l.points());
        let lowest = heights.map(|p| p.y).fold(f64::MAX, f64::min);
        let (ux, uy) = across.direction_at(0.0);
        let at = |along: f64, left: f64| {
            Point2::new(
                across.start.x + ux * along - uy * left,
                across.start.y + uy * along + ux * left,
            )
        };
        let share = |p: Point2| Point2::new((p.x - first) / width, p.y - lowest);
        let mut shares = vec![share(points[0])];
        shares.extend(lines.iter().map(|l| share(l.end)));
        let profile = RoofProfile {
            across: Line2::new(at(first, 0.0), at(last, 0.0)),
            points: shares,
            bulges: match curved {
                true => lines.iter().map(|l| l.bulge).collect(),
                false => vec![],
            },
        };
        let footprint = [(first, 0.0), (last, 0.0), (last, depth), (first, depth)];
        let boundary = Boundary {
            loops: vec![footprint.map(|(x, y)| at(x, y)).to_vec()],
            profile: Some(profile),
            ..Boundary::default()
        };
        self.create_slab(type_id, level, lowest, boundary)
    }
}
