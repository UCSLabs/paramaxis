//! Draws detail and model lines: straight ones, curves and closed shapes.

use paramaxis_core::{Error, Line2, Point2, Result};

use crate::geometry::{rounded_run, vec};
use crate::pick::{Lines, picked_at};
use crate::shapes::{Drawn, Shape, spline, tangent_at};
use crate::wall_tool::{Pointer, parse_length};

/// Ends nearer than this are not worth drawing between.
const LEAST: f64 = 1.0;

/// An arc that comes this near to being a whole circle is a slip.
const MOST_BULGE: f64 = 50.0;

/// What is drawn by clicking, one line or shape after the other. Those that
/// follow each other are one thing in the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    shape: Shape,
    /// Number of sides of a polygon.
    pub sides: u32,
    /// Whether each line carries on from the last.
    pub chain: bool,
    /// Whether clicks pick lines that are there already, to draw along.
    pub picking: bool,
    /// Whether they are picked with all that follow on from them.
    run: bool,
    picked: Vec<Line2>,
    /// How far to the left of the clicks it goes.
    pub offset: f64,
    /// Whether corners are rounded, and how much.
    pub rounds: bool,
    pub radius: f64,
    /// As clicked, before any offset.
    lines: Vec<Line2>,
    from: Option<Point2>,
    /// The second click of a shape that takes three.
    second: Option<Point2>,
    /// Those a spline has been given since the first.
    through: Vec<Point2>,
    /// Which way something else was going where this starts.
    tangent: Option<(f64, f64)>,
    at: Option<Point2>,
    typed: String,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            shape: Shape::Line,
            sides: 6,
            chain: true,
            picking: false,
            run: false,
            picked: vec![],
            offset: 0.0,
            rounds: false,
            radius: 500.0,
            lines: vec![],
            from: None,
            second: None,
            through: vec![],
            tangent: None,
            at: None,
            typed: String::new(),
        }
    }
}

impl Pen {
    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// Carries on with another shape, if both can follow each other.
    pub fn set_shape(&mut self, shape: Shape) {
        if !(self.shape.chains() && shape.chains()) {
            self.escape();
        }
        (self.shape, self.second, self.picking) = (shape, None, false);
        self.through.clear();
        self.typed.clear();
    }

    /// What has been clicked so far, before any offset.
    pub(crate) fn placed(&self) -> &[Line2] {
        &self.lines
    }

    /// Where the next point is measured from, if that is of use in placing it.
    pub fn from(&self) -> Option<Point2> {
        let bending = self.second.is_some()
            && matches!(
                self.shape,
                Shape::EndsArc | Shape::Ellipse | Shape::HalfEllipse
            );
        let last = self.through.last().copied();
        last.or(self.from)
            .filter(|_| !bending && self.shape != Shape::Rectangle)
    }

    pub fn is_busy(&self) -> bool {
        self.from.is_some()
    }

    pub fn prompt(&self) -> &'static str {
        if self.picking {
            return "Click a line or an edge on a plan to draw along it. Tab takes all that follow on from it.";
        }
        match (self.from, self.second) {
            (Some(_), None) if self.shape == Shape::Line && !self.lines.is_empty() => {
                "Click the next point, or press Enter to finish."
            }
            (from, second) => {
                let clicks = usize::from(from.is_some()) + usize::from(second.is_some());
                self.shape.prompt(clicks + self.through.len())
            }
        }
    }

    /// Notes what is under the pointer, when picking lines.
    pub(crate) fn offer(&mut self, lines: &Lines, pointer: Pointer) {
        self.picked = picked_at(lines, pointer, self.offset, &mut self.run);
    }

    /// Picks a whole run of lines rather than one, or goes back to one. Returns
    /// false if there is nothing to pick.
    pub fn switch_run(&mut self) -> bool {
        let picks = self.picking && !self.picked.is_empty();
        self.run ^= picks;
        picks
    }

    pub fn start_picking(&mut self) {
        self.escape();
        self.picking = true;
    }

    /// The pointer has moved, or left.
    pub fn hover(&mut self, at: Option<Point2>) {
        self.at = at;
        self.picked.clear();
    }

    fn drawn(&self) -> Option<Drawn> {
        let from = self.from?;
        let last = self.lines.last();
        Some(Drawn {
            shape: self.shape,
            from,
            second: self.second,
            through: self.through.clone(),
            to: self.at?,
            sides: self.sides,
            typed: parse_length(&self.typed),
            tangent: last.and_then(|l| tangent_at(*l, from)).or(self.tangent),
        })
    }

    /// All there would be with a click where the pointer is.
    pub fn lines(&self) -> Vec<Line2> {
        if self.picking {
            return self.picked.clone();
        }
        let next = self.drawn().map_or(vec![], |d| d.lines());
        let next = next.into_iter().filter(is_worth_drawing);
        self.finished(self.lines.iter().copied().chain(next).collect())
    }

    /// The size of what is being drawn or has been typed for it, and where.
    pub fn readout(&self) -> Option<(Point2, String)> {
        let drawn = self.drawn()?;
        let size = match self.typed.is_empty() {
            true => drawn.size(),
            false => format!("{}|", self.typed),
        };
        Some((drawn.target(), size))
    }

    /// Takes a click, or the typed length. Returns what that has finished.
    /// `reach` is how near the start closes it, and `tangent` the way something
    /// there was going.
    pub fn click(
        &mut self,
        at: Point2,
        reach: f64,
        tangent: Option<(f64, f64)>,
    ) -> Option<Vec<Line2>> {
        self.at = Some(at);
        if self.picking {
            let picked = std::mem::take(&mut self.picked);
            self.run = false;
            return (!picked.is_empty()).then_some(picked);
        }
        if self.from.is_none() {
            (self.from, self.tangent) = (Some(at), tangent);
            return None;
        }
        if self.shape == Shape::Spline {
            let (from, last) = (self.from?, self.from()?);
            let gap = |p: Point2| vec(p).distance(vec(at));
            if gap(last) < LEAST {
                return None;
            }
            let closes = self.through.len() > 1 && gap(from) <= reach;
            self.through.push(if closes { from } else { at });
            return closes.then(|| self.end_spline());
        }
        let first = self.lines.first().map(|l| l.start);
        let far = self.drawn()?.target();
        // There and back again is only right if one of them curves.
        let enough = match self.shape {
            Shape::Line => self.lines.len() > 1 || self.lines.iter().any(|l| l.is_arc()),
            _ => !self.lines.is_empty(),
        };
        let ends = self.shape.chains() && self.second.is_none();
        let near = |p: &Point2| vec(*p).distance(vec(far)) <= reach;
        if let Some(first) = first.filter(|p| enough && ends && near(p)) {
            self.at = Some(first);
            self.typed.clear();
        }
        let drawn = self.drawn()?;
        let lines = drawn.lines();
        if !lines.iter().all(is_worth_drawing) {
            return None;
        }
        self.typed.clear();
        if !drawn.is_last() {
            self.second = Some(drawn.target());
            return None;
        }
        self.lines.extend(lines);
        (self.from, self.second) = (self.lines.last().map(|l| l.end), None);
        let goes_on = self.shape.chains() && self.chain && self.from != first;
        (!goes_on).then(|| self.take())
    }

    /// Enter: places what is being typed, or else ends what has been drawn.
    pub fn enter(&mut self) -> Result<Option<Vec<Line2>>> {
        if !self.typed.is_empty() {
            if parse_length(&self.typed).is_none() {
                let typed = std::mem::take(&mut self.typed);
                return Err(Error::InvalidValue(format!("{typed:?} is not a length")));
            }
            let Some(at) = self.at else {
                return Ok(None);
            };
            return Ok(self.click(at, 0.0, None));
        }
        if !self.through.is_empty() {
            return Ok(Some(self.end_spline()));
        }
        Ok((!self.lines.is_empty()).then(|| self.take()))
    }

    /// Takes a spline through what has been clicked.
    fn end_spline(&mut self) -> Vec<Line2> {
        let from = self.from.into_iter();
        let points: Vec<_> = from.chain(self.through.drain(..)).collect();
        self.lines = spline(&points);
        self.take()
    }

    /// Lines as they will be, from how they were clicked.
    fn finished(&self, lines: Vec<Line2>) -> Vec<Line2> {
        let lines = offset_run(lines, self.offset);
        match self.rounds {
            true => rounded_run(lines, self.radius),
            false => lines,
        }
    }

    fn take(&mut self) -> Vec<Line2> {
        let lines = std::mem::take(&mut self.lines);
        let lines = self.finished(lines);
        self.escape();
        lines
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Adds to the typed length. Returns whether the character was used.
    pub fn type_char(&mut self, c: char) -> bool {
        let drawing = self.from.is_some() && self.shape.is_typed();
        let unit = c == 'm' && !self.typed.is_empty();
        let used = drawing && (c.is_ascii_digit() || c == '.' || unit);
        if used {
            self.typed.push(c);
        }
        used
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    /// Forgets what has been started. Returns false if nothing was.
    pub fn escape(&mut self) -> bool {
        let busy = self.is_busy();
        *self = Self {
            shape: self.shape,
            sides: self.sides,
            chain: self.chain,
            picking: self.picking,
            offset: self.offset,
            rounds: self.rounds,
            radius: self.radius,
            ..Self::default()
        };
        busy
    }
}

/// Whether it goes anywhere, and is no more than part of a circle.
fn is_worth_drawing(line: &Line2) -> bool {
    vec(line.start).distance(vec(line.end)) >= LEAST && line.bulge.abs() <= MOST_BULGE
}

/// Moves lines that follow each other to their left, still meeting.
pub(crate) fn offset_run(lines: Vec<Line2>, distance: f64) -> Vec<Line2> {
    if distance == 0.0 || lines.is_empty() {
        return lines;
    }
    let apart = |a: Point2, b: Point2| vec(a).distance(vec(b)) > 1e-6;
    let closed = lines.len() > 1 && !apart(lines[lines.len() - 1].end, lines[0].start);
    let mut moved: Vec<_> = lines.iter().map(|l| l.offset_left(distance)).collect();
    let corners = lines.len() - usize::from(!closed);
    let mut gaps = vec![];
    for i in 0..corners {
        let next = (i + 1) % moved.len();
        let (a, b) = (moved[i], moved[next]);
        if !apart(a.end, b.start) {
            continue;
        }
        let shift = vec(a.end).distance(vec(b.start));
        let meet = a.crossing(b, lines[i].end);
        match meet
            .filter(|p| vec(*p).distance(vec(lines[i].end)) <= (shift + distance.abs()) * 10.0)
        {
            Some(corner) => {
                moved[i] = a.with_end(1, corner);
                moved[next] = moved[next].with_end(0, corner);
            }
            // Curves that no longer meet are joined straight across.
            None => gaps.push(i),
        }
    }
    for i in gaps.into_iter().rev() {
        let next = (i + 1) % moved.len();
        moved.insert(i + 1, Line2::new(moved[i].end, moved[next].start));
    }
    moved
}

/// The points that lines go through one after the other, and how each curves.
pub(crate) fn run_of(lines: &[Line2]) -> (Vec<Point2>, Vec<f64>) {
    let start = lines.first().map(|l| l.start);
    let points = start.into_iter().chain(lines.iter().map(|l| l.end));
    let bulges = match lines.iter().any(|l| l.is_arc()) {
        true => lines.iter().map(|l| l.bulge).collect(),
        false => vec![],
    };
    (points.collect(), bulges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn pen(shape: Shape) -> Pen {
        let mut pen = Pen::default();
        pen.set_shape(shape);
        pen
    }

    fn click(pen: &mut Pen, x: f64, y: f64) -> Option<Vec<Line2>> {
        pen.click(p(x, y), 10.0, None)
    }

    #[test]
    fn lines_and_arcs_follow_each_other() {
        let mut pen = pen(Shape::Line);
        assert_eq!(click(&mut pen, 0.0, 0.0), None);
        assert_eq!(click(&mut pen, 1000.0, 0.0), None);
        pen.set_shape(Shape::TangentArc);
        assert_eq!(click(&mut pen, 1000.0, 1000.0), None);
        pen.set_shape(Shape::Line);
        for c in "1m".chars() {
            assert!(pen.type_char(c));
        }
        pen.hover(Some(p(700.0, 1000.0)));
        assert_eq!(pen.readout().unwrap().1, "1m|");
        assert_eq!(pen.enter(), Ok(None));
        // Near where it began closes it there.
        pen.set_shape(Shape::TangentArc);
        let all = click(&mut pen, 4.0, -3.0).unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(all[3].end, p(0.0, 0.0));
        let length: f64 = all.iter().map(|l| l.length()).sum();
        assert!((length - 2000.0 - PI * 1000.0).abs() < 1e-6);
        let (points, bulges) = run_of(&all);
        assert_eq!((points.len(), bulges.len()), (5, 4));
        assert!(!pen.is_busy());

        // Moved to one side it still goes all the way round.
        let inside = offset_run(all, 100.0);
        let length: f64 = inside.iter().map(|l| l.length()).sum();
        assert!((length - 2000.0 - PI * 800.0).abs() < 1e-6, "{length}");
    }

    #[test]
    fn corners_are_rounded_where_there_is_room() {
        let mut pen = pen(Shape::Line);
        (pen.rounds, pen.radius) = (true, 200.0);
        click(&mut pen, 0.0, 0.0);
        for (x, y) in [
            (1000.0, 0.0),
            (2000.0, 0.0),
            (2000.0, 1000.0),
            (2100.0, 1000.0),
        ] {
            assert_eq!(click(&mut pen, x, y), None);
        }
        // Not where it goes straight on, nor where a line is too short.
        let all = pen.enter().unwrap().unwrap();
        assert_eq!(all.len(), 5);
        assert!((all[2].circle().unwrap().1 - 200.0).abs() < 1e-6);
        assert_eq!(all.iter().filter(|l| l.is_arc()).count(), 1);
        assert!(
            all.windows(2)
                .all(|w| vec(w[0].end).distance(vec(w[1].start)) < 1e-6)
        );

        // All round a closed shape, as large as asked for once it is offset.
        pen.set_shape(Shape::Rectangle);
        pen.offset = 100.0;
        click(&mut pen, 0.0, 0.0);
        let all = click(&mut pen, 2000.0, 1000.0).unwrap();
        let arcs: Vec<_> = all.iter().filter_map(|l| l.circle()).collect();
        assert_eq!((all.len(), arcs.len()), (8, 4));
        assert!(arcs.iter().all(|(_, radius)| (radius - 200.0).abs() < 1e-6));
        let length: f64 = all.iter().map(|l| l.length()).sum();
        let sides = 2.0 * (2200.0 + 1200.0) - 8.0 * 200.0;
        assert!((length - sides - 2.0 * PI * 200.0).abs() < 1e-6, "{length}");
    }

    #[test]
    fn shapes_finish_by_themselves() {
        let mut circle = pen(Shape::Circle);
        click(&mut circle, 0.0, 0.0);
        assert_eq!(click(&mut circle, 0.0, 0.4), None);
        assert_eq!(click(&mut circle, 500.0, 0.0).unwrap().len(), 2);
        let mut arc = pen(Shape::EndsArc);
        click(&mut arc, 0.0, 0.0);
        assert_eq!(click(&mut arc, 2000.0, 0.0), None);
        assert_eq!(click(&mut arc, 1000.0, 1000.0), None);
        let arc = arc.enter().unwrap().unwrap();
        assert!((arc[0].length() - PI * 1000.0).abs() < 1e-6);
        let mut curve = pen(Shape::Spline);
        for (x, y) in [(0.0, 0.0), (1000.0, 500.0), (2000.0, 0.0)] {
            assert_eq!(click(&mut curve, x, y), None);
        }
        assert!(!curve.type_char('5') && curve.from() == Some(p(2000.0, 0.0)));
        let open = curve.enter().unwrap().unwrap();
        assert_eq!(
            (open[0].start, open[open.len() - 1].end),
            (p(0.0, 0.0), p(2000.0, 0.0))
        );
        for (x, y) in [(0.0, 0.0), (1000.0, 500.0), (2000.0, 0.0)] {
            click(&mut curve, x, y);
        }
        let closed = click(&mut curve, 4.0, 4.0).unwrap();
        assert_eq!(closed[closed.len() - 1].end, p(0.0, 0.0));
        // One at a time.
        let mut line = pen(Shape::Line);
        line.chain = false;
        click(&mut line, 0.0, 0.0);
        assert_eq!(click(&mut line, 900.0, 0.0).unwrap().len(), 1);
        assert!(!line.is_busy() && !line.type_char('5'));
    }

    #[test]
    fn offset_lines_still_meet() {
        let corner = vec![
            Line2::new(p(0.0, 0.0), p(1000.0, 0.0)),
            Line2::new(p(1000.0, 0.0), p(1000.0, 1000.0)),
        ];
        let moved = offset_run(corner, 100.0);
        assert!(vec(moved[0].end).distance(vec(p(900.0, 100.0))) < 1e-6);
        assert_eq!(moved[0].end, moved[1].start);
        // Two that bulge towards each other part when moved outwards.
        let pinched = vec![
            Line2::arc(p(0.0, 0.0), p(1000.0, 0.0), -1.0),
            Line2::arc(p(1000.0, 0.0), p(2000.0, 0.0), -1.0),
        ];
        for distance in [100.0, -100.0] {
            let moved = offset_run(pinched.clone(), distance);
            for pair in moved.windows(2) {
                assert!(vec(pair[0].end).distance(vec(pair[1].start)) < 1e-6);
            }
        }
    }
}
