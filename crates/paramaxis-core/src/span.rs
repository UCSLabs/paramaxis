//! Which way floors and bays of beams span, and symbols that say so or say
//! which way stairs go.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::slab::{contains, flatten};
use crate::structure::{BeamSystem, Structural, inside};
use crate::tag_turn::readable;
use crate::{Category, Document, Draft, Drawn, ElementId, Line2, Loop, Point2, Result};

/// The way that a floor spans.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Span {
    /// In radians, or the shorter way across if it is not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// And square to that too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub both: bool,
}

impl Span {
    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// How far an outline reaches in a direction.
fn reach(outline: &[Point2], turn: f64) -> f64 {
    let (sin, cos) = turn.sin_cos();
    let along = outline.iter().map(|p| p.x * cos + p.y * sin);
    let [low, high] = along.fold([f64::MAX, f64::MIN], |[a, b], d| [a.min(d), b.max(d)]);
    high - low
}

/// The shorter way across an outline, out of along its longest edge and
/// square to that.
fn shorter(outline: &[Point2]) -> f64 {
    let next = outline.iter().cycle().skip(1);
    let edges = outline.iter().zip(next).map(|(a, b)| Line2::new(*a, *b));
    let Some(longest) = edges.max_by(|a, b| a.length().total_cmp(&b.length())) else {
        return 0.0;
    };
    let (x, y) = longest.direction_at(0.0);
    let along = y.atan2(x);
    let across = along + std::f64::consts::FRAC_PI_2;
    match reach(outline, along) < reach(outline, across) - 1e-6 {
        true => readable(along),
        false => readable(across),
    }
}

/// From one side of an outline to the other, through a place in it. Through
/// its middle if that is not in it, as when it has moved away.
fn across(loops: &[Loop], at: Point2, turn: f64) -> Option<Line2> {
    let loops: Vec<&[Point2]> = loops.iter().map(Vec::as_slice).collect();
    let (sin, cos) = turn.sin_cos();
    let through = |p: Point2| {
        let line = Line2::new(p, Point2::new(p.x + cos, p.y + sin));
        (line, inside(line, &loops))
    };
    let place = |line: Line2, [a, b]: [f64; 2]| Line2::new(line.at(a), line.at(b));
    let (line, parts) = through(at);
    if let Some(part) = parts.into_iter().find(|[a, b]| *a <= 0.0 && *b >= 0.0) {
        return Some(place(line, part));
    }
    let [mut low, mut high] = [*loops.first()?.first()?; 2];
    for p in *loops.first()? {
        low = Point2::new(low.x.min(p.x), low.y.min(p.y));
        high = Point2::new(high.x.max(p.x), high.y.max(p.y));
    }
    let (line, parts) = through(Point2::new((low.x + high.x) / 2.0, (low.y + high.y) / 2.0));
    let longest = parts
        .into_iter()
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
    longest.map(|part| place(line, part))
}

/// A line with half an arrowhead at each end, a little in from both.
fn arrow(line: Line2, paper: f64) -> Vec<(Vec<Point2>, bool)> {
    let length = line.length();
    let (x, y) = line.direction_at(0.0);
    let gap = (paper * 2.0).min(length * 0.1);
    let head = (paper * 4.0).min(length * 0.25);
    let spot = |along: f64, left: f64| {
        Point2::new(
            line.start.x + x * along - y * left,
            line.start.y + y * along + x * left,
        )
    };
    let points = vec![
        spot(gap + head, head * 0.4),
        spot(gap, 0.0),
        spot(length - gap, 0.0),
        spot(length - gap - head, -head * 0.4),
    ];
    vec![(points, false)]
}

impl Document {
    /// Which way a floor spans, in radians, and whether it spans both ways.
    pub fn floor_span(&self, id: ElementId) -> Result<(f64, bool)> {
        if self.category(id)? != Category::Floors {
            return Err(wrong_kind(id, "floor"));
        }
        let slab = self.slab(id)?;
        let loops = flatten(&slab.loops, &slab.bulges);
        let usual = || loops.first().map_or(0.0, |l| shorter(l));
        Ok((
            readable(slab.span.turn.unwrap_or_else(usual)),
            slab.span.both,
        ))
    }

    fn bay(&self, id: ElementId) -> Option<&BeamSystem> {
        match self.structural(id) {
            Ok(Structural::System(system)) => Some(system),
            _ => None,
        }
    }

    /// The stair, the bay of beams or the floor at a place on the plan of a
    /// level that a symbol can show the way of, the uppermost first.
    pub fn way_under(&self, level: ElementId, at: Point2) -> Option<ElementId> {
        if let Some(Draft::Steps { stair, .. }) = self.steps_under(level, at) {
            return Some(stair);
        }
        let bay = self.instances().find_map(|(id, _)| {
            let bay = self.bay(id)?;
            (bay.level == level && contains(&bay.outline, at)).then_some(id)
        });
        bay.or_else(|| {
            self.instances().find_map(|(id, _)| {
                let slab = self.slab(id).ok()?;
                let is_floor = self.category(id) == Ok(Category::Floors);
                let loops = flatten(&slab.loops, &slab.bulges);
                // In a hole it is inside two of them.
                let within = loops.iter().filter(|l| contains(l, at)).count() % 2 == 1;
                (is_floor && slab.level == level && within).then_some(id)
            })
        })
    }

    /// Whether a symbol can show which way something goes.
    pub(crate) fn has_way(&self, id: ElementId) -> bool {
        let is_stair = || self.category(id) == Ok(Category::Stairs) && self.stair(id).is_ok();
        self.floor_span(id).is_ok() || self.bay(id).is_some() || is_stair()
    }

    /// The symbol for which way something goes, on a plan where a millimetre
    /// on paper stands for `paper`.
    pub(crate) fn way_drawn(
        &self,
        view: ElementId,
        of: ElementId,
        at: Point2,
        paper: f64,
    ) -> Option<Drawn> {
        if let Ok((turn, both)) = self.floor_span(of) {
            let slab = self.slab(of).ok()?;
            let loops = flatten(&slab.loops, &slab.bulges);
            let mut lines = arrow(across(&loops, at, turn)?, paper);
            if both {
                let square = turn + std::f64::consts::FRAC_PI_2;
                lines.extend(arrow(across(&loops, at, square)?, paper));
            }
            return Some(Drawn {
                lines,
                ..Drawn::default()
            });
        }
        if let Some(bay) = self.bay(of) {
            let turn = readable(bay.direction);
            let line = across(std::slice::from_ref(&bay.outline), at, turn)?;
            let name = self.name(self.type_of(of).ok()?).ok()?;
            let text = format!("{name} at {:.0}", bay.spacing);
            // Level writing, far enough to one side to clear the line.
            let half = crate::drafting::long(&text) * 2.5 / 2.0;
            let (sin, cos) = turn.sin_cos();
            let out = (sin.abs() * half + cos.abs() * 1.25 + 1.5) * paper;
            let middle = line.at(line.length() / 2.0);
            let beside = Point2::new(middle.x - sin * out, middle.y + cos * out);
            return Some(Drawn {
                lines: arrow(line, paper),
                label: Some((beside, text)),
                ..Drawn::default()
            });
        }
        let here = self.elevation(self.view_kind(view).ok()?.level()).ok()?;
        // Down from where it ends, unless it goes on up from there.
        let flights = self.flights(of).ok()?;
        let off = |z: f64| (z - here).abs();
        let up = flights.iter().map(|(base, _)| off(*base));
        let down = flights.iter().map(|(base, height)| off(base + height));
        let nearest = |all: &mut dyn Iterator<Item = f64>| all.fold(f64::MAX, f64::min);
        let is_up = nearest(&mut { up }) <= nearest(&mut { down }) + 1.0;
        Some(Drawn {
            label: Some((at, if is_up { "UP" } else { "DN" }.into())),
            ..Drawn::default()
        })
    }
}
