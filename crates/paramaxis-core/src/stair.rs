//! Stairs, ramps, railings and the insides of curtain walls. All are built from
//! [`Prism`]s, like things from families.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::model::{Record, Shape};
use crate::rails::{Stop, rails};
use crate::slab::signed_area;
use crate::stair_build::{Builder, Looks, StairParts};
use crate::stair_landing::Sketched;
use crate::transaction::{Transaction, check_points, check_straight};
use crate::{
    Category, Color, ComponentShape, Document, ElementId, Error, Levels, Line2, Loop, Point2,
    Prism, Result, Sides, Texture, TopConstraint,
};

pub(crate) const CONCRETE: Color = Color {
    r: 203,
    g: 200,
    b: 193,
};
pub(crate) const STEEL: Color = Color {
    r: 110,
    g: 114,
    b: 120,
};

/// What every stair or ramp of a type keeps to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StairRules {
    /// The tallest a riser may be. A ramp has none.
    pub max_riser: f64,
    /// From the front of one tread to the next.
    pub tread: f64,
    /// Length along the ground for each unit of height, for a ramp.
    pub run_per_rise: f64,
    /// Of the structure underneath.
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "StairParts::is_usual")]
    pub parts: StairParts,
}

impl StairRules {
    pub(crate) fn stair() -> Self {
        Self {
            max_riser: 180.0,
            tread: 270.0,
            run_per_rise: 0.0,
            thickness: 150.0,
            parts: StairParts::default(),
        }
    }

    pub(crate) fn ramp() -> Self {
        Self {
            max_riser: 0.0,
            tread: 0.0,
            run_per_rise: 12.0,
            ..Self::stair()
        }
    }

    pub fn is_ramp(&self) -> bool {
        self.run_per_rise > 0.0
    }

    /// The fewest risers that climb a height.
    pub fn risers(&self, height: f64) -> u32 {
        (height / self.max_riser - 1e-6).ceil().clamp(2.0, 1000.0) as u32
    }

    pub(crate) fn check(&self) -> Result<()> {
        let usable = |v: f64| v.is_finite() && v >= MIN_SIZE;
        let sized = match self.is_ramp() {
            true => self.run_per_rise.is_finite(),
            false => usable(self.max_riser) && usable(self.tread),
        };
        if sized && usable(self.thickness) {
            return self.parts.check();
        }
        Err(Error::InvalidValue("stairs need sizes above zero".into()))
    }
}

/// A stair or a ramp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stair {
    pub level: ElementId,
    pub base_offset: f64,
    pub top: TopConstraint,
    pub width: f64,
    /// Along the middle of each run, going up. A landing joins each to the next.
    pub runs: Vec<Line2>,
    /// Whether it has a rail on each side.
    pub railings: bool,
    /// The type of those rails, if not the usual ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub railing_type: Option<ElementId>,
    /// Whether it cuts the floors, ceilings and roofs it goes up through,
    /// as a shaft round it would.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cuts: bool,
    /// For a spiral, how far round it goes in radians, anticlockwise if
    /// positive. Its one run is then from the foot to the centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep: Option<f64>,
    /// Whether steps carry on round the corners between runs, in place of
    /// landings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub winders: bool,
    /// The level that the same stair is built again up to, a storey at a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_to: Option<ElementId>,
    /// In place of the usual ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landings: Vec<Sketched>,
    /// Those whose sides are not straight, or not as far apart as the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketched_runs: Vec<Sketched>,
}

/// What a stair was drawn with, to draw it again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StairDrawn {
    pub type_id: ElementId,
    pub level: ElementId,
    pub top: TopConstraint,
    /// How far up it goes.
    pub height: f64,
    pub width: f64,
    pub spiral: bool,
    pub clockwise: bool,
    pub winders: bool,
}

/// A rail along a path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Railing {
    pub level: ElementId,
    pub offset: f64,
    pub height: f64,
    pub path: Vec<Point2>,
    /// What it goes up and down with, if not just its level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<ElementId>,
}

/// How the panels of a curtain wall are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurtainGrid {
    /// The widest and tallest that panels may be. They are all made the same.
    pub width: f64,
    pub height: f64,
    /// Width of the mullions between them, as seen from the front.
    pub mullion: f64,
}

impl CurtainGrid {
    pub(crate) fn check(&self) -> Result<()> {
        let usable = |v: f64| v.is_finite() && v >= MIN_SIZE;
        let room = self.width.min(self.height) > self.mullion * 2.0;
        if usable(self.width) && usable(self.height) && usable(self.mullion) && room {
            return Ok(());
        }
        Err(Error::InvalidValue(
            "curtain panels have to be wider than their mullions".into(),
        ))
    }
}

/// Where a run has got to.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub line: Line2,
    pub along: (f64, f64),
}

impl Frame {
    pub fn new(line: Line2) -> Self {
        Self {
            line,
            along: line.direction_at(0.0),
        }
    }

    /// A point some way along, and to the left of, the run.
    pub fn at(&self, along: f64, left: f64) -> Point2 {
        let (dx, dy) = self.along;
        Point2::new(
            self.line.start.x + dx * along - dy * left,
            self.line.start.y + dy * along + dx * left,
        )
    }

    /// Across the run between two distances along it, anticlockwise.
    pub fn strip(&self, from: f64, to: f64, half: f64) -> Loop {
        vec![
            self.at(from, -half),
            self.at(to, -half),
            self.at(to, half),
            self.at(from, half),
        ]
    }
}

pub(crate) fn prism(outline: Loop, low: f64, high: f64, color: Color) -> Prism {
    Prism {
        mesh: None,
        inside: None,
        part: None,

        outline,
        low,
        high,
        tilt: (0.0, 0.0),
        top: None,
        color,
        in_plan: true,
        is_round: false,
        is_bare: false,
        levels: Levels::ALL,
        when_cut: false,
        sides: Sides::default(),
        texture: match color {
            CONCRETE => Texture::Concrete,
            STEEL => Texture::Metal,
            Color::GLASS => Texture::Glass,
            _ => Texture::Plain,
        },
    }
}

/// The smallest outline with no dents that holds some points.
pub(crate) fn hull(mut points: Vec<Point2>) -> Loop {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let turn =
        |o: Point2, a: Point2, b: Point2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let half = |points: &mut dyn Iterator<Item = Point2>| {
        let mut side: Loop = vec![];
        for p in points {
            while side.len() >= 2 && turn(side[side.len() - 2], side[side.len() - 1], p) <= 1e-6 {
                side.pop();
            }
            side.push(p);
        }
        side.pop();
        side
    };
    let mut outline = half(&mut points.iter().copied());
    outline.extend(half(&mut points.iter().rev().copied()));
    outline
}

/// The landing between two runs.
pub(crate) fn landing(from: Frame, to: Frame, width: f64) -> Loop {
    let (end, half) = (from.line.length(), width / 2.0);
    let mut points = vec![
        from.at(end, -half),
        from.at(end, half),
        to.at(0.0, -half),
        to.at(0.0, half),
    ];
    let same_way = from.along.0 * to.along.0 + from.along.1 * to.along.1 > 0.999;
    if !same_way {
        // As deep as the stair is wide, so that there is room to turn.
        points.extend([from.at(end + width, -half), from.at(end + width, half)]);
        points.extend([to.at(-width, -half), to.at(-width, half)]);
    }
    hull(points)
}

/// Steps round a corner, all the way from one run to the next. There are twice
/// as many where a stair turns back on itself.
const WINDERS: u32 = 3;

/// The place that steps fan out from when a run goes back beside the last: the
/// middle of the gap between them, level with the end of one and the start of
/// the other.
fn turn_back(from: Frame, to: Frame, width: f64) -> Option<(Point2, f64)> {
    let end = from.line.end;
    let (x, y) = (to.line.start.x - end.x, to.line.start.y - end.y);
    let on = x * from.along.0 + y * from.along.1;
    let left = y * from.along.0 - x * from.along.1;
    let gap = left.abs() - width;
    let fits = on.abs() < 5.0 && (-1.0..=width).contains(&gap);
    let pivot = from.at(from.line.length(), left / 2.0);
    fits.then(|| (pivot, std::f64::consts::PI * left.signum()))
}

/// The inner corner that steps fan out from, and how far they turn: to the left
/// if positive. `None` if one run does not turn sharply enough from the other,
/// or too sharply without going right back, or is too far from it.
fn turn(from: Frame, to: Frame, width: f64) -> Option<(Point2, f64)> {
    let (a, b) = (from.along, to.along);
    let cross = a.0 * b.1 - a.1 * b.0;
    let angle = cross.atan2(a.0 * b.0 + a.1 * b.1);
    if angle.abs().to_degrees() > 179.0 {
        return turn_back(from, to, width);
    }
    if !(59.0..=121.0).contains(&angle.abs().to_degrees()) {
        return None;
    }
    let inner = width / 2.0 * angle.signum();
    let (end, start) = (from.at(from.line.length(), inner), to.at(0.0, inner));
    // Where the inner edges of the runs meet: on from one, and back from the other.
    let gap = (start.x - end.x, start.y - end.y);
    let on = (gap.0 * b.1 - gap.1 * b.0) / cross;
    let back = (gap.0 * a.1 - gap.1 * a.0) / cross;
    let near = -1.0..=width;
    (near.contains(&on) && near.contains(&-back))
        .then(|| (Point2::new(end.x + a.0 * on, end.y + a.1 * on), angle))
}

/// The part of a shape with no dents that is to the left of a line.
fn left_part(outline: &[Point2], at: Point2, (dx, dy): (f64, f64)) -> Loop {
    let side = |p: Point2| dx * (p.y - at.y) - dy * (p.x - at.x);
    let mut kept = vec![];
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let (from, to) = (side(*a), side(b));
        if from >= 0.0 {
            kept.push(*a);
        }
        if from * to < 0.0 {
            let t = from / (from - to);
            kept.push(Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
        }
    }
    kept
}

/// The steps that take the place of a landing.
pub(crate) struct Winding {
    /// Going up.
    pub steps: Vec<Loop>,
    /// Between each and the next, from the inner corner to the outside.
    edges: Vec<Line2>,
    /// One if it turns to the left, and minus one to the right.
    way: f64,
    goes_back: bool,
}

impl Winding {
    /// How many more risers it has than a landing.
    fn risers(&self) -> u32 {
        self.steps.len() as u32 - 1
    }
}

pub(crate) fn winders(from: Frame, to: Frame, width: f64) -> Option<Winding> {
    let (pivot, angle) = turn(from, to, width)?;
    let (way, whole) = (angle.signum(), landing(from, to, width));
    // From the inner corner to the outer edge, where the first run ends.
    let (dx, dy) = (from.along.1 * way, -from.along.0 * way);
    let goes_back = angle.abs() > 3.0;
    let count = if goes_back { WINDERS * 2 } else { WINDERS };
    let edge = |i: u32| {
        let (sin, cos) = (angle * f64::from(i) / f64::from(count)).sin_cos();
        (dx * cos - dy * sin, dx * sin + dy * cos)
    };
    let steps = (0..count).map(|i| {
        let mut step = whole.clone();
        if i > 0 {
            let (x, y) = edge(i);
            step = left_part(&step, pivot, (x * way, y * way));
        }
        if i + 1 < count {
            let (x, y) = edge(i + 1);
            step = left_part(&step, pivot, (-x * way, -y * way));
        }
        step
    });
    let steps: Vec<_> = steps.collect();
    let edges = (1..count).filter_map(|i| {
        let (x, y) = edge(i);
        let out = |p: &Point2| (p.x - pivot.x) * x + (p.y - pivot.y) * y;
        let aside = |p: &Point2| (p.x - pivot.x) * y - (p.y - pivot.y) * x;
        let corners = steps[i as usize].iter().filter(|p| aside(p).abs() < 1.0);
        let reach = corners.map(out).fold(0.0, f64::max);
        let end = Point2::new(pivot.x + x * reach, pivot.y + y * reach);
        (reach > 1.0).then(|| Line2::new(pivot, end))
    });
    let edges = edges.collect();
    let fits = steps.iter().all(|s| s.len() > 2);
    fits.then_some(Winding {
        steps,
        edges,
        way,
        goes_back,
    })
}

/// How many risers there are in runs of a stair, and between them.
pub fn risers_in(rules: &StairRules, runs: &[Line2], width: f64, has_winders: bool) -> u32 {
    let own: u32 = runs.iter().map(|r| run_risers(r.length(), rules)).sum();
    own + turns(runs, width, has_winders).iter().sum::<u32>()
}

/// How many more risers there are after each run, before the next.
fn turns(runs: &[Line2], width: f64, has_winders: bool) -> Vec<u32> {
    let pairs = runs.windows(2).map(|w| {
        let round = has_winders.then(|| winders(Frame::new(w[0]), Frame::new(w[1]), width));
        round.flatten().map_or(0, |w| w.risers())
    });
    pairs.chain([0]).collect()
}

impl Stair {
    /// How far it is along the middle of a run.
    pub(crate) fn run_length(&self, run: &Line2) -> f64 {
        match self.sweep {
            Some(sweep) => run.length() * sweep.abs(),
            None => run.length(),
        }
    }

    /// A place some way round a spiral, a distance from its centre.
    pub(crate) fn round(&self, share: f64, radius: f64) -> Point2 {
        let run = self.runs[0];
        let (dx, dy) = (run.start.x - run.end.x, run.start.y - run.end.y);
        let angle = dy.atan2(dx) + self.sweep.unwrap_or_default() * share;
        Point2::new(
            run.end.x + angle.cos() * radius,
            run.end.y + angle.sin() * radius,
        )
    }

    fn spiral(
        &self,
        rules: &StairRules,
        looks: Looks,
        base: f64,
        height: f64,
    ) -> (Vec<Prism>, Vec<Line2>) {
        let run = self.runs[0];
        let (middle, half) = (run.length(), self.width / 2.0);
        let (inner, outer) = ((middle - half).max(20.0), middle + half);
        let risers = run_risers(self.run_length(&run), rules);
        let treads = risers - 1;
        let rise = height / f64::from(risers);
        let share = |i: f64| i / f64::from(treads);
        let mut built = Builder::new(rules, looks, base);
        for i in 0..treads {
            let at = |part: f64| share(f64::from(i) + part);
            let mut outline = vec![self.round(at(0.0), inner)];
            outline.extend([0.0, 0.25, 0.5, 0.75, 1.0].map(|p| self.round(at(p), outer)));
            outline.push(self.round(at(1.0), inner));
            if signed_area(&outline) < 0.0 {
                outline.reverse();
            }
            let high = base + rise * f64::from(i + 1);
            built.step(outline, high, rise);
            let place = |share: f64, radius: f64| self.round(at(share), radius);
            built.round(place, [inner, outer], inner <= 250.0, high, rise);
        }
        let mut prisms = built.prisms;
        if inner <= 250.0 {
            let pole = (0..16).map(|i| {
                let (sin, cos) = (f64::from(i) / 16.0 * std::f64::consts::TAU).sin_cos();
                Point2::new(run.end.x + cos * inner, run.end.y + sin * inner)
            });
            prisms.push(Prism {
                is_round: true,
                ..prism(pole.collect(), base, base + height + 1000.0, STEEL)
            });
        }
        if self.railings {
            let mut sides = vec![outer - 40.0];
            if inner > 250.0 {
                sides.push(inner + 40.0);
            }
            for side in sides {
                let stops = (0..=treads).map(|i| {
                    let at = self.round(share(f64::from(i)), side);
                    Stop::new(at, base + rise * f64::from(i + 1))
                });
                let made = rails(&stops.collect::<Vec<_>>(), 900.0, looks.rail);
                prisms.extend(looks.coat_rails(made));
            }
        }
        let steps = treads * 2;
        let walk = |i: u32| self.round(f64::from(i) / f64::from(steps), middle);
        let mut symbol: Vec<_> = (0..steps)
            .map(|i| Line2::new(walk(i), walk(i + 1)))
            .collect();
        if let Some(last) = symbol.last().copied() {
            let (end, barb) = (Frame::new(last), self.width * 0.15);
            let length = last.length();
            symbol
                .extend([-barb, barb].map(|side| {
                    Line2::new(end.at(length, 0.0), end.at(length - barb * 1.5, side))
                }));
        }
        (prisms, symbol)
    }

    /// Heights at the foot and the head of each run, above the base.
    pub(crate) fn climbs(&self, rules: &StairRules, height: f64) -> Vec<(f64, f64)> {
        let shares: Vec<f64> = match rules.is_ramp() {
            true => self.runs.iter().map(|r| r.length()).collect(),
            false => {
                let risers = self
                    .runs
                    .iter()
                    .map(|r| f64::from(run_risers(self.run_length(r), rules)));
                risers.collect()
            }
        };
        let between = turns(&self.runs, self.width, self.winders && !rules.is_ramp());
        let between: Vec<_> = between.into_iter().map(f64::from).collect();
        let total: f64 = shares.iter().chain(&between).sum();
        let mut at = 0.0;
        let climb = |(share, after): (&f64, &f64)| {
            let (from, to) = (at, at + height * share / total);
            at = to + height * after / total;
            (from, to)
        };
        shares.iter().zip(&between).map(climb).collect()
    }

    fn prisms(
        &self,
        rules: &StairRules,
        looks: Looks,
        base: f64,
        height: f64,
    ) -> (Vec<Prism>, Vec<Line2>) {
        if self.sweep.is_some() {
            return self.spiral(rules, looks, base, height);
        }
        let frames: Vec<_> = self.runs.iter().map(|r| Frame::new(*r)).collect();
        let climbs = self.climbs(rules, height);
        let mut built = Builder::new(rules, looks, base);
        let mut symbol = vec![];
        for (i, (frame, (from, to))) in frames.iter().zip(&climbs).enumerate() {
            let length = frame.line.length();
            if rules.is_ramp() {
                let slope = (to - from) / length;
                let outline = self.run_sides(i).part(frame, 0.0, length, 0.0);
                built.prisms.push(Prism {
                    tilt: (frame.along.0 * slope, frame.along.1 * slope),
                    ..prism(
                        outline,
                        base + from - rules.thickness,
                        base + from,
                        CONCRETE,
                    )
                });
            } else {
                let risers = run_risers(frame.line.length(), rules);
                built.run(*frame, &self.run_sides(i), (base + from, base + to), risers);
            }
            symbol.push(frame.line);
            if let Some(next) = frames.get(i + 1) {
                let steps = match self.winders && !rules.is_ramp() {
                    true => winders(*frame, *next, self.width),
                    false => None,
                };
                let mut walk = vec![frame.line.end, next.line.start];
                if let Some(Winding {
                    steps,
                    edges,
                    way,
                    goes_back,
                }) = steps
                {
                    if goes_back {
                        let middle = self.width / 2.0;
                        walk.insert(1, frame.at(length + middle, 0.0));
                        walk.insert(2, next.at(-middle, 0.0));
                    }
                    let (next_from, next_to) = climbs[i + 1];
                    let first_riser =
                        (next_to - next_from) / f64::from(run_risers(next.line.length(), rules));
                    let heights = [*to, next_from, next_from + first_riser].map(|z| base + z);
                    let outer = self.outside(*frame, *next, way, rules.parts.width / 2.0);
                    built.winders(steps, &edges, &outer, heights);
                } else if rules.is_ramp() {
                    let outline = self.landing_after(i);
                    let high = base + to;
                    let low = high - rules.thickness;
                    built.prisms.push(prism(outline, low, high, CONCRETE));
                } else {
                    built.landing(self.landing_after(i), base + to);
                }
                symbol.extend(walk.windows(2).map(|w| Line2::new(w[0], w[1])));
            }
        }
        // An arrow at the top, as plans always show the way up.
        if let Some(last) = frames.last() {
            let (end, barb) = (last.line.length(), self.width * 0.15);
            for side in [-barb, barb] {
                symbol.push(Line2::new(
                    last.at(end, 0.0),
                    last.at(end - barb * 1.5, side),
                ));
            }
        }
        let mut prisms = built.prisms;
        if self.railings {
            let made = self.rails(rules, base, &climbs, looks.rail);
            prisms.extend(looks.coat_rails(made));
        }
        (prisms, symbol)
    }
}

/// How many risers a run has. The last one is up to the landing or the floor.
pub(crate) fn run_risers(length: f64, rules: &StairRules) -> u32 {
    (length / rules.tread).round().clamp(1.0, 1000.0) as u32 + 1
}

impl Document {
    pub(crate) fn stair(&self, id: ElementId) -> Result<&Stair> {
        match &self.instance(id)?.shape {
            Shape::Stair(stair) => Ok(stair),
            _ => Err(wrong_kind(id, "stair or ramp")),
        }
    }

    pub(crate) fn railing(&self, id: ElementId) -> Result<&Railing> {
        match &self.instance(id)?.shape {
            Shape::Railing(railing) => Ok(railing),
            _ => Err(wrong_kind(id, "railing")),
        }
    }

    pub fn stair_rules(&self, type_id: ElementId) -> Result<StairRules> {
        let rules = self.type_record(type_id)?.stair;
        rules.ok_or_else(|| wrong_kind(type_id, "stair or ramp type"))
    }

    pub fn curtain_grid(&self, type_id: ElementId) -> Option<CurtainGrid> {
        self.type_record(type_id).ok()?.curtain
    }

    /// Number of risers in a stair, and the height of each.
    pub(crate) fn risers(&self, id: ElementId) -> Result<(u32, f64)> {
        let rules = self.stair_rules(self.type_of(id)?)?;
        let stair = self.stair(id)?;
        let count = match stair.sweep {
            Some(_) => run_risers(stair.run_length(&stair.runs[0]), &rules),
            None => risers_in(&rules, &stair.runs, stair.width, stair.winders),
        };
        Ok((count, self.top_of(id)?.1 / f64::from(count)))
    }

    /// Stairs, ramps and railings, as built.
    pub(crate) fn stair_shape(&self, id: ElementId) -> Option<ComponentShape> {
        let (prisms, symbol, position) = match &self.instance(id).ok()?.shape {
            Shape::Stair(stair) => {
                let rules = self.stair_rules(self.type_of(id).ok()?).ok()?;
                let mut prisms = vec![];
                let mut symbol = vec![];
                let mut looks = self.stair_looks(&rules);
                if let Some(kind) = stair.railing_type {
                    looks.rail = self.railing_make(kind);
                    looks.rail_coat = self.rail_coat(kind).map(|c| (c.color, c.texture));
                }
                for (base, height) in self.flights(id).ok()? {
                    let (built, shown) = stair.prisms(&rules, looks, base, height);
                    prisms.extend(built);
                    symbol = shown;
                }
                (prisms, symbol, stair.runs.first()?.start)
            }
            Shape::Railing(railing) => (self.railing_parts(id)?, vec![], *railing.path.first()?),
            _ => return None,
        };
        Some(ComponentShape {
            id,
            category: self.category(id).ok()?,
            position,
            prisms,
            symbol,
            strokes: vec![],
            lines: vec![],
            cloud: None,
        })
    }

    /// How high the line of the nosings of a straight stair is over a point on
    /// one of its runs in the first storey, and how much it rises for each unit
    /// east and north there.
    pub(crate) fn stair_pitch_at(&self, id: ElementId, at: Point2) -> Option<(f64, (f64, f64))> {
        let stair = self.stair(id).ok()?;
        let rules = self.stair_rules(self.type_of(id).ok()?).ok()?;
        if rules.is_ramp() || stair.sweep.is_some() {
            return None;
        }
        let (base, height) = *self.flights(id).ok()?.first()?;
        let climbs = stair.climbs(&rules, height);
        stair.runs.iter().zip(climbs).find_map(|(run, (from, to))| {
            let frame = Frame::new(*run);
            let length = run.length();
            let strip = frame.strip(0.0, length, stair.width / 2.0);
            if length < MIN_SIZE || !crate::slab::contains(&strip, at) {
                return None;
            }
            let (dx, dy) = frame.along;
            let along = (at.x - run.start.x) * dx + (at.y - run.start.y) * dy;
            let pitch = (to - from) / length;
            Some((base + from + pitch * along, (dx * pitch, dy * pitch)))
        })
    }

    /// The hole that a stair makes in what it goes up through, from just under
    /// the top of its first storey to just over the top of its last, if it
    /// makes one. It is as large as the stair seen from above.
    pub(crate) fn stair_well(&self, id: ElementId) -> Option<crate::ShaftShape> {
        if !self.stair(id).ok()?.cuts {
            return None;
        }
        let flights = self.flights(id).ok()?;
        let (base, height) = *flights.first()?;
        let (last, up) = *flights.last()?;
        let outlines: Vec<_> = self
            .stair_shape(id)?
            .prisms
            .into_iter()
            .map(|p| p.outline)
            .collect();
        let loops = crate::cut::union(&outlines);
        // Just the outsides, as what is under a landing is in the well too.
        let loops = loops
            .into_iter()
            .filter(|l| crate::slab::signed_area(l) > 0.0)
            .collect();
        Some(crate::ShaftShape {
            id,
            loops,
            bottom: base + height - 10.0,
            top: last + up + 10.0,
            through: None,
        })
    }

    /// The base of each storey that a stair climbs, and how high that is.
    pub(crate) fn flights(&self, id: ElementId) -> Result<Vec<(f64, f64)>> {
        let mut flights = vec![(self.elevation(id)?, self.top_of(id)?.1)];
        let mut at = flights[0].0 + flights[0].1;
        for (_, up_to) in self.storeys_above(at, self.stair(id)?.on_to)? {
            flights.push((at, up_to - at));
            at = up_to;
        }
        Ok(flights)
    }

    fn top_elevation(&self, stair: &Stair) -> Result<f64> {
        let height = self.height_to(stair.level, stair.base_offset, stair.top)?;
        Ok(self.level(stair.level)?.elevation + stair.base_offset + height)
    }

    /// Levels over the top of a stair, as far as one of them.
    fn storeys_above(&self, top: f64, last: Option<ElementId>) -> Result<Vec<(ElementId, f64)>> {
        let Some(last) = last else {
            return Ok(vec![]);
        };
        let last = self.level(last)?.elevation;
        let levels = self.levels().into_iter();
        let heights = levels.filter_map(|l| Some((l, self.level(l).ok()?.elevation)));
        let mut above: Vec<_> = heights
            .filter(|(_, z)| *z > top + MIN_SIZE && *z <= last + 1e-6)
            .collect();
        above.sort_by(|a, b| a.1.total_cmp(&b.1));
        above.dedup_by(|a, b| (a.1 - b.1).abs() < MIN_SIZE);
        Ok(above)
    }

    /// The level that a stair or ramp is built again up to, if it goes on past
    /// its top.
    pub fn stair_goes_on_to(&self, id: ElementId) -> Result<Option<ElementId>> {
        Ok(self.stair(id)?.on_to)
    }

    /// Levels that it could go on up to, the lowest first.
    pub fn levels_over_stair(&self, id: ElementId) -> Vec<ElementId> {
        let height = |l: &ElementId| self.level(*l).map_or(f64::MIN, |l| l.elevation);
        let levels = self.levels().into_iter();
        let last = levels.max_by(|a, b| height(a).total_cmp(&height(b)));
        let top = self.stair(id).and_then(|s| self.top_elevation(s));
        let above = top.and_then(|top| self.storeys_above(top, last));
        let above = above.unwrap_or_default();
        above.into_iter().map(|(level, _)| level).collect()
    }

    /// The highest level still there that a stair can go on to, when its own
    /// is deleted.
    pub(crate) fn next_stop_down(
        &self,
        stair: &Stair,
        gone: &BTreeSet<ElementId>,
    ) -> Result<Option<ElementId>> {
        let above = self.storeys_above(self.top_elevation(stair)?, stair.on_to)?;
        let mut left = above.into_iter().map(|(level, _)| level);
        Ok(left.rfind(|level| !gone.contains(level)))
    }

    pub fn stair_drawn(&self, id: ElementId) -> Result<StairDrawn> {
        let stair = self.stair(id)?;
        Ok(StairDrawn {
            type_id: self.type_of(id)?,
            level: stair.level,
            top: stair.top,
            height: self.top_of(id)?.1,
            width: stair.width,
            spiral: stair.sweep.is_some(),
            clockwise: stair.sweep.is_some_and(|s| s < 0.0),
            winders: stair.winders,
        })
    }

    /// What is wrong with how a stair climbs, if anything: risers taller than
    /// its type allows, or a ramp that is too steep.
    pub fn stair_warning(&self, id: ElementId) -> Option<String> {
        let stair = self.stair(id).ok()?;
        let rules = self.stair_rules(self.type_of(id).ok()?).ok()?;
        let flights = self.flights(id).ok()?;
        let most = flights.iter().map(|f| f.1).fold(0.0, f64::max);
        if rules.is_ramp() {
            let run: f64 = stair.runs.iter().map(|r| r.length()).sum();
            let slope = run / most;
            return (slope < rules.run_per_rise - 0.05).then(|| {
                let allowed = rules.run_per_rise;
                format!("It is too steep: 1 in {slope:.1}, where its type has 1 in {allowed:.1}.")
            });
        }
        let risers = match stair.sweep {
            Some(_) => run_risers(stair.run_length(&stair.runs[0]), &rules),
            None => risers_in(&rules, &stair.runs, stair.width, stair.winders),
        };
        let riser = most / f64::from(risers);
        (riser > rules.max_riser + 0.5).then(|| {
            let wanted = rules.risers(most);
            let allowed = rules.max_riser;
            format!(
                "It has {risers} risers and needs {wanted}: they are {riser:.0} mm, where its \
                 type allows {allowed:.0} mm."
            )
        })
    }

    pub(crate) fn check_stair(&self, id: ElementId) -> Result<bool> {
        let stair = self.stair(id)?;
        let rules = self.stair_rules(self.type_of(id)?)?;
        rules.check()?;
        stair.check_sketched_runs()?;
        stair.check_landings()?;
        let turns = stair.sweep.is_none_or(|sweep| {
            // There has to be room for treads, and not too many turns of them.
            let round = (0.1..=60.0).contains(&sweep.abs());
            let wide = stair
                .runs
                .first()
                .is_some_and(|r| r.length() > stair.width / 2.0);
            round && wide && stair.runs.len() == 1 && !rules.is_ramp()
        });
        Ok(turns
            && !stair.runs.is_empty()
            && stair.width >= MIN_SIZE
            && self.top_of(id)?.1 >= MIN_SIZE
            && stair.runs.iter().all(|r| r.length() >= MIN_SIZE))
    }
}

impl Transaction<'_> {
    /// Adds a stair or a ramp, according to its type. `runs` go up in order,
    /// with a landing between each and the next.
    pub fn create_stair(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        top: TopConstraint,
        width: f64,
        runs: Vec<Line2>,
    ) -> Result<ElementId> {
        self.stair_rules(type_id)?;
        self.level(level)?;
        self.check_top(top)?;
        runs.iter().try_for_each(|r| check_straight(*r))?;
        if runs.is_empty() || !(width.is_finite() && width >= MIN_SIZE) {
            return Err(Error::InvalidValue(
                "a stair needs a width and a run".into(),
            ));
        }
        let shape = Shape::Stair(Stair {
            level,
            base_offset: 0.0,
            top,
            width,
            runs,
            railings: true,
            railing_type: None,
            cuts: false,
            sweep: None,
            winders: false,
            on_to: None,
            landings: vec![],
            sketched_runs: vec![],
        });
        Ok(self.add_instance(type_id, shape))
    }

    /// Adds a stair that winds round a centre, starting from its foot. It goes
    /// as far round as its treads need.
    pub fn create_spiral_stair(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        top: TopConstraint,
        width: f64,
        [foot, centre]: [Point2; 2],
        clockwise: bool,
    ) -> Result<ElementId> {
        let rules = self.stair_rules(type_id)?;
        let radius = Line2::new(foot, centre).length();
        if rules.is_ramp() || radius < width / 2.0 + 50.0 {
            return Err(Error::InvalidValue(
                "a spiral stair needs a stair type, and a foot further from its centre than half \
                 its width"
                    .into(),
            ));
        }
        let id = self.create_stair(type_id, level, top, width, vec![Line2::new(foot, centre)])?;
        let treads = rules.risers(self.top_of(id)?.1) - 1;
        let sweep = f64::from(treads) * rules.tread / radius;
        self.update_stair(id, |s| {
            s.sweep = Some(if clockwise { -sweep } else { sweep })
        })?;
        Ok(id)
    }

    /// Has a stair or ramp built again on top of itself, up to a level, or no
    /// more than once.
    pub fn continue_stair(&mut self, id: ElementId, on_to: Option<ElementId>) -> Result<()> {
        self.stair(id)?;
        if let Some(level) = on_to
            && !self.levels_over_stair(id).contains(&level)
        {
            return Err(Error::InvalidValue(
                "that level is not above the top of the stair".into(),
            ));
        }
        self.update_stair(id, |s| s.on_to = on_to)
    }

    /// Gives a stair the runs of another that was drawn to take its place,
    /// which goes.
    pub fn redraw_stair(&mut self, id: ElementId, drawn: ElementId) -> Result<()> {
        let (old, new) = (self.stair(id)?.level, self.stair(drawn)?.clone());
        if id == drawn || old != new.level {
            return Err(Error::InvalidValue(
                "a stair is drawn again on its own level".into(),
            ));
        }
        self.delete(drawn)?;
        self.update_stair(id, |s| {
            (s.runs, s.sweep) = (new.runs, new.sweep);
            s.landings.clear();
            s.sketched_runs.clear();
        })
    }

    /// Has a stair or ramp start where it ended, and the other way round.
    pub fn flip_stair(&mut self, id: ElementId) -> Result<()> {
        let stair = self.stair(id)?.clone();
        self.update_stair(id, |s| match stair.sweep {
            Some(sweep) => {
                let centre = stair.runs[0].end;
                s.runs = vec![Line2::new(stair.round(1.0, stair.runs[0].length()), centre)];
                s.sweep = Some(-sweep);
            }
            None => {
                let runs = stair.runs.iter().rev();
                s.runs = runs.map(|r| Line2::new(r.end, r.start)).collect();
                let last = s.runs.len().saturating_sub(2);
                for landing in &mut s.landings {
                    landing.after = last.saturating_sub(landing.after);
                }
                s.landings.reverse();
                let last = s.runs.len() - 1;
                for run in &mut s.sketched_runs {
                    run.after = last.saturating_sub(run.after);
                }
                s.sketched_runs.reverse();
            }
        })
    }

    pub fn create_railing(&mut self, level: ElementId, path: Vec<Point2>) -> Result<ElementId> {
        self.level(level)?;
        check_points(&path)?;
        let short = path
            .windows(2)
            .any(|p| Line2::new(p[0], p[1]).length() < MIN_SIZE);
        if path.len() < 2 || short {
            return Err(Error::InvalidValue("a railing needs some length".into()));
        }
        let shape = Shape::Railing(Railing {
            level,
            offset: 0.0,
            height: 1100.0,
            path,
            host: None,
        });
        self.add_to(Category::Railings, shape)
    }

    /// Adds the usual curtain wall type, unless there is one of that name.
    pub fn add_curtain_type(&mut self) -> Result<()> {
        let name = "Curtain Wall";
        let types = self.types_of(self.wall_family());
        if types.iter().any(|t| self.name(*t) == Ok(name)) {
            return Ok(());
        }
        let id = self.duplicate_type(self.default_wall_type(), name)?;
        self.set_structure(id, crate::WallStructure::single(100.0)?)?;
        let grid = CurtainGrid {
            width: 1500.0,
            height: 1500.0,
            mullion: 50.0,
        };
        self.set_curtain_grid(id, Some(grid))
    }

    /// Makes a wall type a curtain wall, or a solid one again.
    pub fn set_curtain_grid(
        &mut self,
        type_id: ElementId,
        grid: Option<CurtainGrid>,
    ) -> Result<()> {
        self.wall_structure(type_id)?;
        grid.map_or(Ok(()), |g| g.check())?;
        let mut record = self.type_record(type_id)?.clone();
        record.curtain = grid;
        self.write(type_id, Some(Record::Type(record)));
        Ok(())
    }

    pub(crate) fn set_stair_rules(&mut self, type_id: ElementId, rules: StairRules) -> Result<()> {
        rules.check()?;
        self.stair_rules(type_id)?;
        let mut record = self.type_record(type_id)?.clone();
        record.stair = Some(rules);
        self.write(type_id, Some(Record::Type(record)));
        Ok(())
    }

    pub(crate) fn update_stair(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Stair),
    ) -> Result<()> {
        let mut stair = self.stair(id)?.clone();
        edit(&mut stair);
        self.update_instance(id, |i| i.shape = Shape::Stair(stair))
    }
}
