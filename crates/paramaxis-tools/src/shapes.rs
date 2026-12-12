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
}

impl Shape {
    pub const ALL: [Self; 8] = [
        Self::Line,
        Self::Rectangle,
        Self::Circle,
        Self::EndsArc,
        Self::CentreArc,
        Self::TangentArc,
        Self::InscribedPolygon,
        Self::CircumscribedPolygon,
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
        }
    }

    pub fn is_polygon(self) -> bool {
        matches!(self, Self::InscribedPolygon | Self::CircumscribedPolygon)
    }

    /// Whether it encloses something by itself.
    pub fn is_closed(self) -> bool {
        self.is_polygon() || matches!(self, Self::Rectangle | Self::Circle)
    }

    /// Whether it takes three clicks rather than two.
    pub fn takes_three(self) -> bool {
        matches!(self, Self::EndsArc | Self::CentreArc)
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
        }
    }
}

/// A shape part way through being drawn.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drawn {
    pub shape: Shape,
    pub from: Point2,
    /// The second click, if there will be three.
    pub second: Option<Point2>,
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
        !self.shape.takes_three() || self.second.is_some()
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
            Shape::TangentArc => {
                let along = to - from;
                let Some((x, y)) = self.tangent else {
                    return vec![Line2::new(self.from, point(to))];
                };
                // An arc leaves its chord at half the angle it turns through.
                let half = DVec2::new(x, y).angle_to(along);
                let bulge = if half.abs() < 1e-6 {
                    0.0
                } else {
                    (half / 2.0).tan()
                };
                vec![Line2::arc(self.from, point(to), bulge)]
            }
        }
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
            let lines = drawn(shape, None, p(1000.0, 1000.0)).lines();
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
