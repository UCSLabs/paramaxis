//! The shapes that walls and boundaries can be drawn in.

use std::f64::consts::PI;

use glam::DVec2;
use paramaxis_core::{Line2, Point2};

use crate::geometry::{point, vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Line,
    Rectangle,
    /// A regular polygon with its corners on a circle.
    InscribedPolygon,
    /// A regular polygon round the outside of a circle.
    CircumscribedPolygon,
    Circle,
    /// Both ends, then a point in between.
    EndsArc,
    /// The centre, then one end, then the other.
    CentreArc,
    /// Carries on smoothly from the end of something.
    TangentArc,
    /// The centre, the end of one axis, then how wide it is across that.
    Ellipse,
    /// Half of one: both ends, then how far out it goes.
    HalfEllipse,
    /// Smoothly through any number of points.
    Spline,
}

impl Shape {
    pub const ALL: [Self; 11] = [
        Self::Line,
        Self::Rectangle,
        Self::Circle,
        Self::EndsArc,
        Self::CentreArc,
        Self::TangentArc,
        Self::InscribedPolygon,
        Self::CircumscribedPolygon,
        Self::Ellipse,
        Self::HalfEllipse,
        Self::Spline,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Rectangle => "Rectangle",
            Self::InscribedPolygon => "Polygon to corner",
            Self::CircumscribedPolygon => "Polygon to side",
            Self::Circle => "Circle",
            Self::EndsArc => "Arc by ends",
            Self::CentreArc => "Arc by centre",
            Self::TangentArc => "Tangent arc",
            Self::Ellipse => "Ellipse",
            Self::HalfEllipse => "Half ellipse",
            Self::Spline => "Spline",
        }
    }

    pub fn is_polygon(self) -> bool {
        matches!(self, Self::InscribedPolygon | Self::CircumscribedPolygon)
    }

    /// Whether it encloses something by itself.
    pub fn is_closed(self) -> bool {
        self.is_polygon() || matches!(self, Self::Rectangle | Self::Circle | Self::Ellipse)
    }

    /// Whether it takes three clicks rather than two.
    pub fn takes_three(self) -> bool {
        matches!(
            self,
            Self::EndsArc | Self::CentreArc | Self::Ellipse | Self::HalfEllipse
        )
    }

    /// Whether a length can be typed for it.
    pub(crate) fn is_typed(self) -> bool {
        !matches!(self, Self::Rectangle | Self::Spline)
    }

    /// Whether another can start where it ends.
    pub fn chains(self) -> bool {
        matches!(self, Self::Line | Self::EndsArc | Self::TangentArc)
    }

    /// What to click, after a number of clicks.
    pub fn prompt(self, clicks: usize) -> &'static str {
        match (self, clicks) {
            (Self::Line, 0) => "Click the start of the line.",
            (Self::Line, _) => "Click the end of the line, or type a length.",
            (Self::Rectangle, 0) => "Click the first corner.",
            (Self::Rectangle, _) => "Click the opposite corner.",
            (Self::InscribedPolygon | Self::CircumscribedPolygon | Self::Circle, 0) => {
                "Click the centre."
            }
            (Self::InscribedPolygon, _) => "Click a corner, or type a radius.",
            (Self::CircumscribedPolygon, _) => "Click the middle of a side, or type a radius.",
            (Self::Circle, _) => "Click a point on the circle, or type a radius.",
            (Self::EndsArc, 0) => "Click the start of the arc.",
            (Self::EndsArc, 1) => "Click the end of the arc.",
            (Self::EndsArc, _) => "Click a point on the arc, or type a radius.",
            (Self::CentreArc, 0) => "Click the centre of the arc.",
            (Self::CentreArc, 1) => "Click the start of the arc, or type a radius.",
            (Self::CentreArc, _) => "Click the end of the arc.",
            (Self::TangentArc, 0) => "Click the end of something to carry on from.",
            (Self::TangentArc, _) => "Click the end of the arc.",
            (Self::Ellipse, 0) => "Click the centre.",
            (Self::Ellipse, 1) => "Click the end of one axis, or type half its length.",
            (Self::Ellipse, _) => "Click how far out it goes the other way, or type that.",
            (Self::HalfEllipse, 0) => "Click one end.",
            (Self::HalfEllipse, 1) => "Click the other end.",
            (Self::HalfEllipse, _) => "Click how far out it goes, or type that.",
            (Self::Spline, 0) => "Click where the spline starts.",
            (Self::Spline, 1) => "Click the next point for it to go through.",
            (Self::Spline, _) => "Click the next point, or press Enter to finish.",
        }
    }
}

/// A shape part way through being drawn.
#[derive(Debug, Clone)]
pub(crate) struct Drawn {
    pub shape: Shape,
    pub from: Point2,
    /// The second click, if there will be three.
    pub second: Option<Point2>,
    /// Those a spline has been given since the first.
    pub through: Vec<Point2>,
    /// Where the pointer is.
    pub to: Point2,
    /// Number of sides of a polygon.
    pub sides: u32,
    /// The length or radius typed.
    pub typed: Option<f64>,
    /// Which way something was going where this starts.
    pub tangent: Option<(f64, f64)>,
}

impl Drawn {
    /// Whether the next click completes it.
    pub fn is_last(&self) -> bool {
        self.shape != Shape::Spline && (!self.shape.takes_three() || self.second.is_some())
    }

    /// The last point, with any typed length allowed for.
    pub fn target(&self) -> Point2 {
        match self.typed {
            Some(length) if self.second.is_none() && self.shape != Shape::Rectangle => {
                let towards = (vec(self.to) - vec(self.from)).normalize_or_zero();
                point(vec(self.from) + towards * length)
            }
            _ => self.to,
        }
    }

    /// The finished shape. Closed ones run clockwise, so that their outside is
    /// on the left.
    pub fn lines(&self) -> Vec<Line2> {
        let (from, to) = (vec(self.from), vec(self.target()));
        let joined = |corners: Vec<DVec2>| {
            let next = corners.iter().cycle().skip(1);
            let sides = corners.iter().zip(next);
            sides
                .map(|(a, b)| Line2::new(point(*a), point(*b)))
                .collect()
        };
        let polygon = |out: f64, turn: f64| {
            let (sides, spoke) = (self.sides.max(3), (to - from) * out);
            let corner = |i| {
                let angle = turn - 2.0 * PI * f64::from(i) / f64::from(sides);
                from + DVec2::from_angle(angle).rotate(spoke)
            };
            joined((0..sides).map(corner).collect())
        };
        match self.shape {
            Shape::Line => vec![Line2::new(self.from, point(to))],
            Shape::Rectangle => {
                let (low, high) = (from.min(to), from.max(to));
                joined(vec![
                    low,
                    DVec2::new(low.x, high.y),
                    high,
                    DVec2::new(high.x, low.y),
                ])
            }
            Shape::InscribedPolygon => polygon(1.0, 0.0),
            Shape::CircumscribedPolygon => {
                let half = PI / f64::from(self.sides.max(3));
                polygon(1.0 / half.cos(), half)
            }
            Shape::Circle => {
                let (a, b) = (point(to), point(from * 2.0 - to));
                vec![Line2::arc(a, b, -1.0), Line2::arc(b, a, -1.0)]
            }
            Shape::EndsArc => match self.second {
                None => vec![Line2::new(self.from, point(to))],
                Some(end) => vec![self.arc_between(end)],
            },
            Shape::CentreArc => match self.second {
                None => vec![Line2::new(self.from, point(to))],
                Some(start) => {
                    let turn = (vec(start) - from).perp_dot(to - from);
                    vec![Line2::around(self.from, start, self.to, turn > 0.0)]
                }
            },
            Shape::Ellipse | Shape::HalfEllipse => match self.second {
                None => vec![Line2::new(self.from, point(to))],
                Some(second) => self.elliptical(vec(second)),
            },
            Shape::Spline => {
                let points = [&[self.from], &self.through[..], &[self.to]].concat();
                spline(&points)
            }
            Shape::TangentArc => {
                let along = to - from;
                let Some((x, y)) = self.tangent else {
                    return vec![Line2::new(self.from, point(to))];
                };
                let half = DVec2::new(x, y).angle_to(along);
                vec![leaving(from, to, half)]
            }
        }
    }

    /// Half the length of the axis that the second click ends, half that of the
    /// other, and the middle.
    fn axes(&self, second: DVec2) -> (DVec2, DVec2, DVec2) {
        let from = vec(self.from);
        let (centre, along) = match self.shape {
            Shape::Ellipse => (from, second - from),
            _ => ((from + second) / 2.0, (second - from) / 2.0),
        };
        let left = along.perp().normalize_or_zero();
        let out = (vec(self.to) - centre).dot(left);
        let out = self.typed.map_or(out, |typed| typed.copysign(out));
        (along, left * out, centre)
    }

    fn elliptical(&self, second: DVec2) -> Vec<Line2> {
        let (along, across, centre) = self.axes(second);
        if across.length() < 1e-6 || along.length() < 1e-6 {
            return vec![Line2::new(self.from, point(second))];
        }
        let is_whole = self.shape == Shape::Ellipse;
        // Round clockwise if whole, or else from the first end to the second.
        let (start, across) = match is_whole {
            true => (along, across * -along.perp_dot(across).signum()),
            false => (-along, across),
        };
        let count = if is_whole { QUARTER * 4 } else { QUARTER * 2 };
        let places = (0..=count).map(|i| {
            let (sin, cos) = match (i % (QUARTER * 4), QUARTER) {
                // Exactly where the axes end.
                (0, _) => (0.0, 1.0),
                (i, q) if i == q * 2 => (0.0, -1.0),
                (i, q) => {
                    // Closer together where it turns more tightly.
                    let even = PI / 2.0 * f64::from(i) / f64::from(q);
                    let (sin, cos) = even.sin_cos();
                    let (long, wide) = (start.length(), across.length());
                    let turned = DVec2::new(cos, sin).angle_to(DVec2::new(long * cos, wide * sin));
                    (even + turned / 2.0).sin_cos()
                }
            };
            let at = centre + start * cos + across * sin;
            (at, (across * cos - start * sin).normalize())
        });
        let places: Vec<_> = places.collect();
        let pairs = places.windows(2);
        pairs.flat_map(|w| biarc(w[0], w[1])).collect()
    }

    /// The arc by way of the pointer, or of the typed radius on that side.
    fn arc_between(&self, end: Point2) -> Line2 {
        let arc = Line2::through(self.from, self.to, end);
        let chord = vec(end).distance(vec(self.from));
        match self.typed {
            Some(radius) if radius * 2.0 >= chord => {
                let quarter = (chord / 2.0 / radius).asin() / 2.0;
                let side = Line2::new(self.from, end).left_of(self.to).signum();
                Line2::arc(self.from, end, -side * quarter.tan())
            }
            _ => arc,
        }
    }

    /// What to write beside it.
    pub fn size(&self) -> String {
        let lines = self.lines();
        let Some(first) = lines.first() else {
            return String::new();
        };
        if let (Some(second), Shape::Ellipse | Shape::HalfEllipse) = (self.second, self.shape) {
            let (along, across, _) = self.axes(vec(second));
            let out = across.length();
            return format!("{:.0} × {out:.0} mm", along.length());
        }
        if self.shape == Shape::Spline {
            return format!("{:.0} mm", lines.iter().map(|l| l.length()).sum::<f64>());
        }
        if let Some((_, radius)) = first.circle() {
            return format!("R {radius:.0} mm");
        }
        match self.shape {
            Shape::Rectangle => {
                let size = (vec(self.to) - vec(self.from)).abs();
                format!("{:.0} × {:.0} mm", size.x, size.y)
            }
            shape if shape.is_polygon() => {
                let radius = vec(self.target()).distance(vec(self.from));
                format!("R {radius:.0} mm")
            }
            _ => format!("{:.0} mm", first.length()),
        }
    }
}

/// How many parts a quarter of an ellipse is made in, each of them two arcs.
const QUARTER: u32 = 4;

/// The arc from one point to another that leaves its chord at an angle, which
/// is half of what it turns through.
fn leaving(from: DVec2, to: DVec2, half: f64) -> Line2 {
    let bulge = if half.abs() < 1e-6 {
        0.0
    } else {
        (half / 2.0).tan()
    };
    Line2::arc(point(from), point(to), bulge)
}

/// Two arcs that run smoothly into each other, from one place and direction to
/// another.
fn biarc((from, out): (DVec2, DVec2), (to, into): (DVec2, DVec2)) -> Vec<Line2> {
    let (chord, both) = (to - from, out + into);
    let (a, b) = (2.0 * (1.0 - out.dot(into)), chord.dot(both));
    let reach = if a > 1e-9 {
        ((b * b + a * chord.length_squared()).sqrt() - b) / a
    } else if b > 1e-9 {
        chord.length_squared() / (2.0 * b)
    } else {
        return vec![Line2::new(point(from), point(to))];
    };
    let middle = (from + to + (out - into) * reach) / 2.0;
    let halves = [
        (from, middle, out.angle_to(middle - from)),
        (middle, to, (to - middle).angle_to(into)),
    ];
    let straight = halves.iter().all(|(_, _, half)| half.abs() < 1e-6);
    match straight {
        true => vec![Line2::new(point(from), point(to))],
        false => halves.map(|(a, b, half)| leaving(a, b, half)).to_vec(),
    }
}

/// A smooth curve through points, of arcs that run into each other. One that
/// comes back to its first point is smooth there too.
pub(crate) fn spline(points: &[Point2]) -> Vec<Line2> {
    let mut places: Vec<DVec2> = points.iter().map(|p| vec(*p)).collect();
    places.dedup_by(|a, b| a.distance(*b) < 1e-3);
    if places.len() < 3 {
        let ends = places.windows(2);
        return ends.map(|w| Line2::new(point(w[0]), point(w[1]))).collect();
    }
    // As the circle through a place and its neighbours goes.
    let towards = |before: DVec2, at: DVec2, after: DVec2| {
        let (a, b) = (at - before, after - at);
        let along = a.normalize() * b.length() + b.normalize() * a.length();
        along.try_normalize().unwrap_or(a.normalize().perp())
    };
    let last = places.len() - 1;
    let mut ways: Vec<_> = places
        .windows(3)
        .map(|w| towards(w[0], w[1], w[2]))
        .collect();
    let (first_way, last_way) = if places[0].distance(places[last]) < 1e-3 {
        let way = towards(places[last - 1], places[0], places[1]);
        (way, way)
    } else {
        let mirrored = |way: DVec2, chord: DVec2| {
            let chord = chord.normalize();
            chord * 2.0 * way.dot(chord) - way
        };
        (
            mirrored(ways[0], places[1] - places[0]),
            mirrored(ways[ways.len() - 1], places[last] - places[last - 1]),
        )
    };
    ways.insert(0, first_way);
    ways.push(last_way);
    let places: Vec<_> = places.into_iter().zip(ways).collect();
    places.windows(2).flat_map(|w| biarc(w[0], w[1])).collect()
}

/// Moves every side of a closed shape to its left, meeting at new corners.
pub(crate) fn offset_loop(lines: &[Line2], distance: f64) -> Vec<Line2> {
    let mut moved: Vec<_> = lines.iter().map(|l| l.offset_left(distance)).collect();
    if distance == 0.0 {
        return moved;
    }
    for i in 0..moved.len() {
        let next = (i + 1) % moved.len();
        // Curves that carry on from each other still do.
        if moved[i].is_arc() || moved[next].is_arc() {
            continue;
        }
        if let Some(corner) = moved[i].crossing(moved[next], moved[i].end) {
            moved[i].end = corner;
            moved[next].start = corner;
        }
    }
    moved
}

/// The direction to carry on in from a line that ends at a point.
pub(crate) fn tangent_at(line: Line2, p: Point2) -> Option<(f64, f64)> {
    let near = |q: Point2| vec(q).distance(vec(p)) <= 1.0;
    if near(line.end) {
        return Some(line.direction_at(line.length()));
    }
    let (x, y) = line.direction_at(0.0);
    near(line.start).then_some((-x, -y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn drawn(shape: Shape, second: Option<Point2>, to: Point2) -> Drawn {
        Drawn {
            shape,
            from: p(0.0, 0.0),
            second,
            through: vec![],
            to,
            sides: 6,
            typed: None,
            tangent: None,
        }
    }

    fn area(lines: &[Line2]) -> f64 {
        let points: Vec<_> = lines.iter().flat_map(|l| l.points()).collect();
        let next = points.iter().cycle().skip(1);
        let twice = points.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y);
        twice.sum::<f64>() / 2.0
    }

    #[test]
    fn closed_shapes_run_clockwise_and_grow_outwards() {
        for shape in Shape::ALL.into_iter().filter(|s| s.is_closed()) {
            let second = shape.takes_three().then_some(p(1000.0, 1000.0));
            let to = if second.is_some() {
                p(-400.0, 300.0)
            } else {
                p(1000.0, 1000.0)
            };
            let lines = drawn(shape, second, to).lines();
            for i in 0..lines.len() {
                let next = lines[(i + 1) % lines.len()];
                assert!(vec(lines[i].end).distance(vec(next.start)) < 1e-6);
            }
            let (before, after) = (area(&lines), area(&offset_loop(&lines, 100.0)));
            assert!(before < 0.0 && after < before, "{shape:?} {before} {after}");
        }
    }

    #[test]
    fn polygons_measure_to_corners_or_sides() {
        let gaps = |shape| {
            let lines = drawn(shape, None, p(1000.0, 0.0)).lines();
            assert_eq!(lines.len(), 6);
            let corner = vec(lines[0].start).length().round();
            (corner, lines[0].left_of(p(0.0, 0.0)).abs().round())
        };
        assert_eq!(gaps(Shape::InscribedPolygon), (1000.0, 866.0));
        assert_eq!(gaps(Shape::CircumscribedPolygon), (1155.0, 1000.0));
    }

    /// Every line carries on in the direction of the one before.
    fn assert_smooth(lines: &[Line2], closed: bool) {
        let next = lines.iter().cycle().skip(1);
        let pairs = lines
            .iter()
            .zip(next)
            .take(lines.len() - usize::from(!closed));
        for (a, b) in pairs {
            assert!(vec(a.end).distance(vec(b.start)) < 1e-6);
            let (out, into) = (a.direction_at(a.length()), b.direction_at(0.0));
            let turn = DVec2::from(out).angle_to(into.into());
            assert!(turn.abs() < 1e-6, "{turn} at {:?}", a.end);
        }
    }

    #[test]
    fn ellipses_are_as_wide_as_they_should_be() {
        for (long, short) in [
            (1000.0, 1000.0),
            (2000.0, 1000.0),
            (4000.0, 1000.0),
            (500.0, 3000.0),
        ] {
            let lines = drawn(Shape::Ellipse, Some(p(long, 0.0)), p(700.0, short)).lines();
            assert_smooth(&lines, true);
            for q in lines.iter().flat_map(|l| l.points()) {
                // How far it is from the curve that it stands for.
                let (x, y) = (q.x / long, q.y / short);
                let slope = (x / long).hypot(y / short) * 2.0;
                let off = ((x * x + y * y - 1.0) / slope).abs();
                assert!(off < long.max(short) * 0.0015, "{long} {short} {q:?} {off}");
            }
        }
        let typed = Drawn {
            typed: Some(250.0),
            ..drawn(Shape::HalfEllipse, Some(p(2000.0, 0.0)), p(900.0, -3.0))
        };
        let lines = typed.lines();
        assert_smooth(&lines, false);
        let ends = (lines[0].start, lines[lines.len() - 1].end);
        assert_eq!(ends, (p(0.0, 0.0), p(2000.0, 0.0)));
        let lowest = lines.iter().flat_map(|l| l.points()).map(|q| q.y);
        assert!((lowest.fold(0.0, f64::min) + 250.0).abs() < 1e-6);
        assert_eq!(typed.size(), "1000 × 250 mm");
    }

    #[test]
    fn splines_go_smoothly_through_every_point() {
        let points = [
            p(0.0, 0.0),
            p(1000.0, 800.0),
            p(2500.0, -300.0),
            p(2600.0, 900.0),
            p(5000.0, 900.0),
        ];
        let lines = spline(&points);
        assert_smooth(&lines, false);
        for q in points {
            let near = |l: &Line2| vec(l.start).distance(vec(q)) < 1e-9 || l.end == q;
            assert!(lines.iter().any(near), "{q:?}");
        }
        let closed = spline(&[&points[..], &points[..1]].concat());
        assert_smooth(&closed, true);
        // Points of a circle make that circle.
        let round = |i: i32| point(DVec2::from_angle(f64::from(i) * 0.7) * 1000.0);
        let arc = spline(&(0..5).map(round).collect::<Vec<_>>());
        assert!(
            arc.iter()
                .all(|l| (l.circle().unwrap().1 - 1000.0).abs() < 1e-6)
        );
        // Those in a row make a straight line, and one that turns back is still drawn.
        let row = spline(&[p(0.0, 0.0), p(500.0, 0.0), p(900.0, 0.0)]);
        assert!(row.len() == 2 && row.iter().all(|l| !l.is_arc()));
        let back = spline(&[p(0.0, 0.0), p(500.0, 0.0), p(0.0, 1e-9)]);
        assert!(back.iter().all(|l| l.bulge.is_finite()));
    }

    #[test]
    fn arcs_go_where_they_are_drawn() {
        let end = Some(p(2000.0, 0.0));
        let arc = drawn(Shape::EndsArc, end, p(1000.0, 1000.0)).lines()[0];
        assert!((arc.bulge + 1.0).abs() < 1e-9);
        let typed = Drawn {
            typed: Some(5000.0),
            ..drawn(Shape::EndsArc, end, p(1000.0, -10.0))
        };
        let arc = typed.lines()[0];
        assert!(arc.bulge > 0.0 && (arc.circle().unwrap().1 - 5000.0).abs() < 1e-6);

        let arc = drawn(Shape::CentreArc, Some(p(1000.0, 0.0)), p(0.0, -3.0)).lines()[0];
        assert!((arc.sweep() + PI / 2.0).abs() < 1e-9, "the short way round");
        assert!(vec(arc.end).distance(DVec2::new(0.0, -1000.0)) < 1e-6);

        let tangent = Drawn {
            tangent: Some((1.0, 0.0)),
            ..drawn(Shape::TangentArc, None, p(1000.0, 1000.0))
        };
        let arc = tangent.lines()[0];
        assert!((arc.sweep() - PI / 2.0).abs() < 1e-9);
        let (x, y) = arc.direction_at(0.0);
        assert!((x - 1.0).abs() < 1e-9 && y.abs() < 1e-9);
    }
}
