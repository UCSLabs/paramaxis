//! Plan geometry. Coordinates are in millimetres.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Shortest wall, in plan or in height, that the model accepts.
pub(crate) const MIN_SIZE: f64 = 1.0;
/// The most an arc can curve, which is nearly a full circle.
pub(crate) const MAX_BULGE: f64 = 50.0;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub(crate) fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// A directed straight line or circular arc in plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Line2 {
    pub start: Point2,
    pub end: Point2,
    /// The tangent of a quarter of the angle it turns through: zero if it is
    /// straight, 1 for a half circle, and positive if it turns to the left.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bulge: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// The widest gap between an arc and the straight lines standing in for it.
const FLATNESS: f64 = 0.5;

fn between(a: Point2, b: Point2) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

impl Line2 {
    pub const fn new(start: Point2, end: Point2) -> Self {
        Self::arc(start, end, 0.0)
    }

    pub const fn arc(start: Point2, end: Point2, bulge: f64) -> Self {
        Self { start, end, bulge }
    }

    /// The arc from one point to another by way of a third, or a straight line
    /// if they are all in a row.
    pub fn through(start: Point2, middle: Point2, end: Point2) -> Self {
        let (ax, ay) = (middle.x - start.x, middle.y - start.y);
        let (bx, by) = (end.x - middle.x, end.y - middle.y);
        // The line turns by half the arc's angle where it passes the middle.
        let half = (ax * by - ay * bx).atan2(ax * bx + ay * by);
        let bulge = (half / 2.0).tan();
        let flat = bulge.abs() * between(start, end) / 2.0 < 0.01;
        Self::arc(start, end, if flat { 0.0 } else { bulge })
    }

    /// The arc round `centre` from one point to the direction of another,
    /// anticlockwise if `left`.
    pub fn around(centre: Point2, start: Point2, towards: Point2, left: bool) -> Self {
        let (sx, sy) = (start.x - centre.x, start.y - centre.y);
        let (tx, ty) = (towards.x - centre.x, towards.y - centre.y);
        let turn = (sx * ty - sy * tx).atan2(sx * tx + sy * ty);
        let full = std::f64::consts::TAU;
        let turn = match left {
            true => turn.rem_euclid(full),
            false => -(-turn).rem_euclid(full),
        };
        let scale = sx.hypot(sy) / tx.hypot(ty);
        let end = Point2::new(centre.x + tx * scale, centre.y + ty * scale);
        Self::arc(start, end, (turn / 4.0).tan())
    }

    pub fn is_arc(self) -> bool {
        self.bulge != 0.0
    }

    /// The angle an arc turns through in radians, positive to the left.
    pub fn sweep(self) -> f64 {
        4.0 * self.bulge.atan()
    }

    /// Positive if the centre is on the left. Meaningless for a straight line.
    fn signed_radius(self) -> f64 {
        between(self.start, self.end) * (1.0 + self.bulge * self.bulge) / (4.0 * self.bulge)
    }

    /// The centre and radius of an arc.
    pub fn circle(self) -> Option<(Point2, f64)> {
        if !self.is_arc() {
            return None;
        }
        let (dx, dy) = (self.end.x - self.start.x, self.end.y - self.start.y);
        let out = (1.0 - self.bulge * self.bulge) / (4.0 * self.bulge);
        let centre = Point2::new(
            (self.start.x + self.end.x) / 2.0 - dy * out,
            (self.start.y + self.end.y) / 2.0 + dx * out,
        );
        Some((centre, self.signed_radius().abs()))
    }

    pub fn length(self) -> f64 {
        if self.is_arc() {
            return (self.signed_radius() * self.sweep()).abs();
        }
        between(self.start, self.end)
    }

    /// The point a distance along the line from its start.
    pub fn at(self, distance: f64) -> Point2 {
        if let Some((centre, _)) = self.circle() {
            let (sin, cos) = (distance / self.signed_radius()).sin_cos();
            let (x, y) = (self.start.x - centre.x, self.start.y - centre.y);
            return Point2::new(centre.x + x * cos - y * sin, centre.y + x * sin + y * cos);
        }
        let part = distance / self.length();
        Point2::new(
            self.start.x + (self.end.x - self.start.x) * part,
            self.start.y + (self.end.y - self.start.y) * part,
        )
    }

    /// The direction of travel at a distance along the line, as a unit vector.
    pub fn direction_at(self, distance: f64) -> (f64, f64) {
        if let Some((centre, _)) = self.circle() {
            let (p, r) = (self.at(distance), self.signed_radius());
            return (-(p.y - centre.y) / r, (p.x - centre.x) / r);
        }
        let length = self.length();
        (
            (self.end.x - self.start.x) / length,
            (self.end.y - self.start.y) / length,
        )
    }

    /// How far along the line the nearest point to `p` is, from its start.
    /// Negative before the start, and beyond the length after the end.
    pub fn distance_along(self, p: Point2) -> f64 {
        if let Some((centre, _)) = self.circle() {
            let (ax, ay) = (self.start.x - centre.x, self.start.y - centre.y);
            let (bx, by) = (p.x - centre.x, p.y - centre.y);
            let turn = (ax * by - ay * bx).atan2(ax * bx + ay * by);
            // Measured from the middle, so that the jump is opposite the arc.
            let (middle, half) = (self.sweep() / 2.0, std::f64::consts::PI);
            let turn = (turn - middle + half).rem_euclid(2.0 * half) - half + middle;
            return turn * self.signed_radius();
        }
        let (dx, dy) = (self.end.x - self.start.x, self.end.y - self.start.y);
        ((p.x - self.start.x) * dx + (p.y - self.start.y) * dy) / self.length()
    }

    /// The closest point that is on the line itself.
    pub fn nearest(self, p: Point2) -> Point2 {
        let length = self.length();
        if length == 0.0 {
            return self.start;
        }
        match self.distance_along(p) {
            along if along <= 0.0 => self.start,
            along if along >= length => self.end,
            along => self.at(along),
        }
    }

    /// How far a point is to the left of the line, continued past its ends.
    pub fn left_of(self, p: Point2) -> f64 {
        if let Some((centre, radius)) = self.circle() {
            return (radius - between(centre, p)) * self.signed_radius().signum();
        }
        let (dx, dy) = self.direction_at(0.0);
        dx * (p.y - self.start.y) - dy * (p.x - self.start.x)
    }

    /// The line `distance` to the left of the direction of travel. An arc with
    /// no room for that comes back with no length.
    pub fn offset_left(self, distance: f64) -> Self {
        if let Some((centre, _)) = self.circle() {
            let radius = self.signed_radius();
            let scale = ((radius - distance) / radius).max(0.0);
            let move_out = |p: Point2| {
                Point2::new(
                    centre.x + (p.x - centre.x) * scale,
                    centre.y + (p.y - centre.y) * scale,
                )
            };
            return Self::arc(move_out(self.start), move_out(self.end), self.bulge);
        }
        let length = self.length();
        let dx = -(self.end.y - self.start.y) / length * distance;
        let dy = (self.end.x - self.start.x) / length * distance;
        let shift = |p: Point2| Point2::new(p.x + dx, p.y + dy);
        Self::new(shift(self.start), shift(self.end))
    }

    pub fn reversed(self) -> Self {
        Self::arc(self.end, self.start, -self.bulge)
    }

    /// The part between two distances along the line, which may go past its ends.
    pub fn part(self, from: f64, to: f64) -> Self {
        let bulge = match self.is_arc() {
            true => ((to - from) / self.signed_radius() / 4.0).tan(),
            false => 0.0,
        };
        Self::arc(self.at(from), self.at(to), bulge)
    }

    /// The line with its start or end moved to a point, which for an arc
    /// should be on the same circle.
    pub fn with_end(self, end: usize, to: Point2) -> Self {
        let mut line = self;
        if self.is_arc() {
            let along = self.distance_along(to);
            line = match end {
                0 => self.part(along, self.length()),
                _ => self.part(0.0, along),
            };
        }
        match end {
            0 => line.start = to,
            _ => line.end = to,
        }
        line
    }

    /// Where two lines cross if continued for ever, at whichever place is
    /// nearest to `near`. `None` if they do not, or are nearly parallel.
    pub fn crossing(self, other: Self, near: Point2) -> Option<Point2> {
        let nearest = |found: Vec<Point2>| {
            let gap = |p: &Point2| between(*p, near);
            found.into_iter().min_by(|a, b| gap(a).total_cmp(&gap(b)))
        };
        // Points on a circle at a distance along a line from the closest to its centre.
        let on_line = |foot: Point2, (dx, dy): (f64, f64), centre: Point2, radius: f64| {
            let gap = between(foot, centre);
            // Rounding must not turn a line that only touches into one that cuts.
            let touches = (gap - radius).abs() < 1e-6;
            let half = if touches {
                0.0
            } else {
                (radius * radius - gap * gap).max(0.0).sqrt()
            };
            let found = [half, -half].map(|h| Point2::new(foot.x + dx * h, foot.y + dy * h));
            (gap <= radius + 1e-6).then(|| found.to_vec())
        };
        match (self.circle(), other.circle()) {
            (None, None) => {
                let (u, v) = (self.direction_at(0.0), other.direction_at(0.0));
                let sine = u.0 * v.1 - u.1 * v.0;
                if sine.abs() < 1e-6 {
                    return None;
                }
                let (x, y) = (other.start.x - self.start.x, other.start.y - self.start.y);
                let along = (x * v.1 - y * v.0) / sine;
                Some(Point2::new(
                    self.start.x + u.0 * along,
                    self.start.y + u.1 * along,
                ))
            }
            (Some(_), None) => other.crossing(self, near),
            (None, Some((centre, radius))) => {
                let along = self.direction_at(0.0);
                let foot = self.at(self.distance_along(centre));
                nearest(on_line(foot, along, centre, radius)?)
            }
            (Some((a, r)), Some((b, s))) => {
                let apart = between(a, b);
                if apart < 1e-6 {
                    return None;
                }
                let (dx, dy) = ((b.x - a.x) / apart, (b.y - a.y) / apart);
                let along = (apart * apart + r * r - s * s) / (2.0 * apart);
                let foot = Point2::new(a.x + dx * along, a.y + dy * along);
                nearest(on_line(foot, (-dy, dx), a, r)?)
            }
        }
    }

    /// Distances along an arc at which to divide it into parts that are nearly
    /// straight. None for a straight line.
    pub fn facets(self) -> Vec<f64> {
        let Some((_, radius)) = self.circle() else {
            return vec![];
        };
        let angle = 2.0 * (1.0 - FLATNESS / radius).clamp(0.0, 1.0).acos();
        let angle = angle.to_degrees().clamp(1.0, 10.0);
        let count = (self.sweep().to_degrees().abs() / angle).ceil().max(1.0);
        let length = self.length();
        (1..count as usize)
            .map(|i| length * i as f64 / count)
            .collect()
    }

    /// Points along the line close enough together to draw straight between,
    /// from its start to its end.
    pub fn points(self) -> Vec<Point2> {
        let middle = self.facets().into_iter().map(|along| self.at(along));
        let ends = (std::iter::once(self.start), std::iter::once(self.end));
        ends.0.chain(middle).chain(ends.1).collect()
    }
}

/// Lines through some points, one after the other. `bulges` says how each
/// curves, and is empty if all are straight.
pub(crate) fn run(points: &[Point2], bulges: &[f64]) -> Vec<Line2> {
    let bulges = bulges.iter().copied().chain(std::iter::repeat(0.0));
    let sides = points.windows(2).zip(bulges);
    sides.map(|(w, b)| Line2::arc(w[0], w[1], b)).collect()
}

/// The same with its curves divided up.
pub(crate) fn run_points(points: &[Point2], bulges: &[f64]) -> Vec<Point2> {
    if bulges.is_empty() {
        return points.to_vec();
    }
    let lines = run(points, bulges).into_iter();
    let rest = lines.flat_map(|l| l.points().into_iter().skip(1));
    points.iter().take(1).copied().chain(rest).collect()
}

/// Takes every point somewhere else, and has curves go through where their
/// middles went.
pub(crate) fn carry_run(points: &mut [Point2], bulges: &mut [f64], to: impl Fn(Point2) -> Point2) {
    let was = run(points, bulges);
    points.iter_mut().for_each(|p| *p = to(*p));
    for ((line, ends), bulge) in was.into_iter().zip(points.windows(2)).zip(bulges) {
        if *bulge != 0.0 {
            let middle = to(line.at(line.length() / 2.0));
            *bulge = Line2::through(ends[0], middle, ends[1]).bulge;
        }
    }
}

pub(crate) fn check_run(points: &[Point2], bulges: &[f64]) -> Result<()> {
    let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
    if !points.iter().all(|p| p.is_finite()) {
        return invalid("coordinates must be finite");
    }
    if !bulges.is_empty() && bulges.len() + 1 != points.len() {
        return invalid("every part of a line needs a curve, or none");
    }
    if !bulges.iter().all(|b| b.is_finite() && b.abs() <= MAX_BULGE) {
        return invalid("an arc turns too far");
    }
    let short = |w: &[Point2]| between(w[0], w[1]) < MIN_SIZE;
    if points.len() < 2 || points.windows(2).any(short) {
        return invalid("a line needs some length");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn same(a: Point2, b: Point2) {
        assert!(between(a, b) < 1e-6, "{a:?} {b:?}");
    }

    /// Quarter of a circle of radius 1000 about the origin, anticlockwise.
    fn quarter() -> Line2 {
        Line2::around(p(0.0, 0.0), p(1000.0, 0.0), p(0.0, 5.0), true)
    }

    #[test]
    fn arcs_measure_along_themselves() {
        let arc = quarter();
        let half = 0.5f64.sqrt() * 1000.0;
        assert!((arc.length() - 1000.0 * FRAC_PI_2).abs() < 1e-6);
        same(arc.circle().unwrap().0, p(0.0, 0.0));
        same(arc.at(arc.length() / 2.0), p(half, half));
        same(arc.at(arc.length()), arc.end);
        for line in [arc, arc.reversed(), Line2::new(p(1.0, 2.0), p(7.0, 5.0))] {
            let length = line.length();
            for part in [-0.2, 0.0, 0.3, 1.0, 1.4] {
                let along = line.distance_along(line.at(length * part));
                assert!((along - length * part).abs() < 1e-6, "{along}");
            }
            let left = line.offset_left(0.5);
            assert!((line.left_of(left.at(0.1)) - 0.5).abs() < 1e-6);
        }
        assert!((arc.offset_left(200.0).circle().unwrap().1 - 800.0).abs() < 1e-6);
        assert_eq!(arc.offset_left(1200.0).length(), 0.0);
    }

    #[test]
    fn arcs_are_made_from_what_is_known() {
        let arc = quarter();
        let again = Line2::through(arc.start, arc.at(300.0), arc.end);
        assert!((again.bulge - arc.bulge).abs() < 1e-9);
        let wide = Line2::through(p(-1000.0, 0.0), p(0.0, 1800.0), p(1000.0, 0.0));
        assert!(wide.sweep() < -PI, "more than half way round, to the right");
        assert!(!Line2::through(p(0.0, 0.0), p(5.0, 0.0), p(9.0, 0.0)).is_arc());
        let part = arc.part(100.0, 400.0);
        assert!((part.length() - 300.0).abs() < 1e-6);
        same(part.circle().unwrap().0, p(0.0, 0.0));
    }

    #[test]
    fn lines_and_arcs_cross_where_asked() {
        let arc = quarter();
        let across = Line2::new(p(-10.0, 600.0), p(10.0, 600.0));
        same(arc.crossing(across, p(1.0, 0.0)).unwrap(), p(800.0, 600.0));
        same(
            across.crossing(arc, p(-1.0, 0.0)).unwrap(),
            p(-800.0, 600.0),
        );
        let other = Line2::around(p(1000.0, 0.0), p(0.0, 0.0), p(1000.0, 9.0), false);
        let meet = arc.crossing(other, p(0.0, 9.0)).unwrap();
        same(meet, p(500.0, 0.75f64.sqrt() * 1000.0));
        let far = Line2::new(p(0.0, 1500.0), p(1.0, 1500.0));
        assert_eq!(arc.crossing(far, p(0.0, 0.0)), None);
    }

    #[test]
    fn facets_stay_close_to_the_arc() {
        for radius in [300.0, 5000.0, 60_000.0] {
            let arc = Line2::around(p(0.0, 0.0), p(radius, 0.0), p(-1.0, 0.0), true);
            let points = arc.points();
            let gap = points.windows(2).map(|w| {
                let middle = p((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
                arc.left_of(middle)
            });
            let worst = gap.fold(0.0, f64::max);
            assert!(worst < (radius * 4e-5).max(1.2), "{radius}: {worst}");
        }
    }
}
