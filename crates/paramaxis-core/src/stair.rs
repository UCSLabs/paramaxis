//! Stairs, ramps, railings and the insides of curtain walls. All are built from
//! [`Prism`]s, like things from families.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::joins::WallShape;
use crate::model::{Record, Shape};
use crate::slab::signed_area;
use crate::transaction::{Transaction, check_points, check_straight};
use crate::{
    Category, Color, ComponentShape, Document, ElementId, Error, Levels, Line2, Loop, Point2,
    Prism, Result, Sides, Texture, TopConstraint,
};

const CONCRETE: Color = Color {
    r: 203,
    g: 200,
    b: 193,
};
const STEEL: Color = Color {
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
}

impl StairRules {
    pub(crate) const STAIR: Self = Self {
        max_riser: 180.0,
        tread: 270.0,
        run_per_rise: 0.0,
        thickness: 150.0,
    };
    pub(crate) const RAMP: Self = Self {
        max_riser: 0.0,
        tread: 0.0,
        run_per_rise: 12.0,
        thickness: 150.0,
    };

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
            return Ok(());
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
    /// For a spiral, how far round it goes in radians, anticlockwise if
    /// positive. Its one run is then from the foot to the centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep: Option<f64>,
    /// Whether steps carry on round the corners between runs, in place of
    /// landings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
    fn strip(&self, from: f64, to: f64, half: f64) -> Loop {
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
        inside: None,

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

/// Steps round a corner, all the way from one run to the next.
const WINDERS: u32 = 3;

/// The inner corner that steps fan out from, and how far they turn: to the left
/// if positive. `None` if one run does not turn sharply enough from the other,
/// or too sharply, or is too far from it.
fn turn(from: Frame, to: Frame, width: f64) -> Option<(Point2, f64)> {
    let (a, b) = (from.along, to.along);
    let cross = a.0 * b.1 - a.1 * b.0;
    let angle = cross.atan2(a.0 * b.0 + a.1 * b.1);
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

/// The steps that take the place of a landing, going up.
fn winders(from: Frame, to: Frame, width: f64) -> Option<Vec<Loop>> {
    let (pivot, angle) = turn(from, to, width)?;
    let (way, whole) = (angle.signum(), landing(from, to, width));
    // From the inner corner to the outer edge, where the first run ends.
    let (dx, dy) = (from.along.1 * way, -from.along.0 * way);
    let edge = |i: u32| {
        let (sin, cos) = (angle * f64::from(i) / f64::from(WINDERS)).sin_cos();
        (dx * cos - dy * sin, dx * sin + dy * cos)
    };
    let steps = (0..WINDERS).map(|i| {
        let mut step = whole.clone();
        if i > 0 {
            let (x, y) = edge(i);
            step = left_part(&step, pivot, (x * way, y * way));
        }
        if i + 1 < WINDERS {
            let (x, y) = edge(i + 1);
            step = left_part(&step, pivot, (-x * way, -y * way));
        }
        step
    });
    let steps: Vec<_> = steps.collect();
    steps.iter().all(|s| s.len() > 2).then_some(steps)
}

/// How many risers there are in runs of a stair, and between them.
pub fn risers_in(rules: &StairRules, runs: &[Line2], width: f64, has_winders: bool) -> u32 {
    let own: u32 = runs.iter().map(|r| run_risers(r.length(), rules)).sum();
    own + turns(runs, width, has_winders).iter().sum::<u32>()
}

/// How many more risers there are after each run, before the next.
fn turns(runs: &[Line2], width: f64, has_winders: bool) -> Vec<u32> {
    let pairs = runs.windows(2).map(|w| {
        let round = has_winders && winders(Frame::new(w[0]), Frame::new(w[1]), width).is_some();
        if round { WINDERS - 1 } else { 0 }
    });
    pairs.chain([0]).collect()
}

impl Stair {
    /// How far it is along the middle of a run.
    fn run_length(&self, run: &Line2) -> f64 {
        match self.sweep {
            Some(sweep) => run.length() * sweep.abs(),
            None => run.length(),
        }
    }

    /// A place some way round a spiral, a distance from its centre.
    fn round(&self, share: f64, radius: f64) -> Point2 {
        let run = self.runs[0];
        let (dx, dy) = (run.start.x - run.end.x, run.start.y - run.end.y);
        let angle = dy.atan2(dx) + self.sweep.unwrap_or_default() * share;
        Point2::new(
            run.end.x + angle.cos() * radius,
            run.end.y + angle.sin() * radius,
        )
    }

    fn spiral(&self, rules: &StairRules, base: f64, height: f64) -> (Vec<Prism>, Vec<Line2>) {
        let run = self.runs[0];
        let (middle, half) = (run.length(), self.width / 2.0);
        let (inner, outer) = ((middle - half).max(20.0), middle + half);
        let risers = run_risers(self.run_length(&run), rules);
        let treads = risers - 1;
        let rise = height / f64::from(risers);
        let share = |i: f64| i / f64::from(treads);
        let mut prisms = vec![];
        for i in 0..treads {
            let at = |part: f64| share(f64::from(i) + part);
            let mut outline = vec![self.round(at(0.0), inner)];
            outline.extend([0.0, 0.25, 0.5, 0.75, 1.0].map(|p| self.round(at(p), outer)));
            outline.push(self.round(at(1.0), inner));
            if signed_area(&outline) < 0.0 {
                outline.reverse();
            }
            let high = base + rise * f64::from(i + 1);
            let low = (high - rise - rules.thickness).max(base);
            prisms.push(prism(outline, low, high, CONCRETE));
        }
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
                for i in 0..treads {
                    let ends = [0, 1].map(|n| self.round(share(f64::from(i + n)), side));
                    let heights = [1, 2].map(|n| base + rise * f64::from(i + n));
                    if Line2::new(ends[0], ends[1]).length() < 60.0 {
                        continue;
                    }
                    // The post where two lengths meet belongs to the first.
                    let skip = usize::from(i > 0);
                    prisms.extend(rail(ends, heights, 900.0).into_iter().skip(skip));
                }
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

    fn prisms(&self, rules: &StairRules, base: f64, height: f64) -> (Vec<Prism>, Vec<Line2>) {
        if self.sweep.is_some() {
            return self.spiral(rules, base, height);
        }
        let half = self.width / 2.0;
        let frames: Vec<_> = self.runs.iter().map(|r| Frame::new(*r)).collect();
        let climbs = self.climbs(rules, height);
        let mut prisms = vec![];
        let mut symbol = vec![];
        for (i, (frame, (from, to))) in frames.iter().zip(&climbs).enumerate() {
            let length = frame.line.length();
            if rules.is_ramp() {
                let slope = (to - from) / length;
                let outline = frame.strip(0.0, length, half);
                prisms.push(Prism {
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
                let rise = (to - from) / f64::from(risers);
                let going = length / f64::from(risers - 1);
                for step in 0..risers - 1 {
                    let along = going * f64::from(step);
                    let high = base + from + rise * f64::from(step + 1);
                    let low = (high - rise - rules.thickness).max(base);
                    let outline = frame.strip(along, along + going, half);
                    prisms.push(prism(outline, low, high, CONCRETE));
                }
            }
            symbol.push(frame.line);
            if let Some(next) = frames.get(i + 1) {
                let steps = match self.winders && !rules.is_ramp() {
                    true => winders(*frame, *next, self.width),
                    false => None,
                };
                if let Some(steps) = steps {
                    let rise = (climbs[i + 1].0 - to) / f64::from(WINDERS - 1);
                    for (n, mut outline) in (0..).zip(steps) {
                        if signed_area(&outline) < 0.0 {
                            outline.reverse();
                        }
                        let high = base + to + rise * f64::from(n);
                        let low = (high - rise - rules.thickness).max(base);
                        prisms.push(prism(outline, low, high, CONCRETE));
                    }
                } else {
                    let outline = landing(*frame, *next, self.width);
                    let high = base + to;
                    prisms.push(prism(outline, high - rules.thickness, high, CONCRETE));
                }
                symbol.push(Line2::new(frame.line.end, next.line.start));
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
        if self.railings {
            for (frame, (from, to)) in frames.iter().zip(&climbs) {
                let length = frame.line.length();
                for side in [-half + 40.0, half - 40.0] {
                    let ends = [0.0, length].map(|along| frame.at(along, side));
                    // Over the nosings, which are a riser up at the foot of a run.
                    let lift = match rules.is_ramp() {
                        true => 0.0,
                        false => (to - from) / f64::from(run_risers(frame.line.length(), rules)),
                    };
                    let heights = [base + from + lift, base + to];
                    prisms.extend(rail(ends, heights, 900.0));
                }
            }
        }
        (prisms, symbol)
    }
}

/// How many risers a run has. The last one is up to the landing or the floor.
pub(crate) fn run_risers(length: f64, rules: &StairRules) -> u32 {
    (length / rules.tread).round().clamp(1.0, 1000.0) as u32 + 1
}

/// A handrail between two points at different heights, on posts.
pub(crate) fn rail([a, b]: [Point2; 2], [from, to]: [f64; 2], height: f64) -> Vec<Prism> {
    let frame = Frame::new(Line2::new(a, b));
    let length = frame.line.length();
    let slope = (to - from) / length;
    let posts = (length / 1000.0).ceil().max(1.0);
    let mut prisms: Vec<_> = (0..=posts as u32)
        .map(|i| {
            let along = (length * f64::from(i) / posts).clamp(20.0, (length - 20.0).max(20.0));
            let at = from + slope * along;
            prism(
                frame.strip(along - 20.0, along + 20.0, 20.0),
                at,
                at + height - 40.0,
                STEEL,
            )
        })
        .collect();
    let tilt = (frame.along.0 * slope, frame.along.1 * slope);
    for (low, high, half) in [
        (height - 40.0, height, 25.0),
        (height * 0.45, height * 0.45 + 20.0, 10.0),
    ] {
        prisms.push(Prism {
            tilt,
            ..prism(
                frame.strip(0.0, length, half),
                from + low,
                from + high,
                STEEL,
            )
        });
    }
    prisms
}

/// The mullions and panels that a curtain wall is made of.
pub(crate) fn curtain(id: ElementId, wall: &WallShape, grid: &CurtainGrid) -> ComponentShape {
    let g = &wall.geometry;
    let (length, base) = (g.length(), g.base_elevation);
    let count = |size: f64, most: f64| (size / most - 1e-6).ceil().max(1.0);
    let columns = count(length, grid.width);
    let rows = count(wall.highest() - base, grid.height);
    let half = grid.mullion / 2.0;
    let mut prisms = vec![];
    // Part of the wall between distances along it, through part of its thickness.
    let part = |from: f64, to: f64, depth: [f64; 2]| -> Loop {
        let corner = |along: f64, t: f64| {
            let [a, b] = wall.across(along.clamp(0.0, length));
            Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        };
        let mut outline = vec![
            corner(from, depth[0]),
            corner(to, depth[0]),
            corner(to, depth[1]),
            corner(from, depth[1]),
        ];
        if signed_area(&outline) < 0.0 {
            outline.reverse();
        }
        outline
    };
    let opens = |from: f64, to: f64, low: f64, high: f64| {
        let mut openings = wall.openings().iter();
        openings.any(|o| o.from < to && from < o.to && o.bottom < high && low < o.top)
    };
    let mut add = |from: f64, to: f64, low: f64, high: f64, glass: bool| {
        if to - from < MIN_SIZE || high - low < MIN_SIZE || opens(from, to, low, high) {
            return;
        }
        let (depth, color) = match glass {
            true => ([0.4, 0.6], Color::GLASS),
            false => ([0.0, 1.0], STEEL),
        };
        prisms.push(prism(part(from, to, depth), low, high, color));
    };
    let step = length / columns;
    let x = |i: f64| step * i;
    for i in 0..=columns as u32 {
        let i = f64::from(i);
        let (from, to) = ((x(i) - half).max(0.0), (x(i) + half).min(length));
        add(from, to, wall.foot_at(x(i)), wall.top_at(x(i)), false);
    }
    for i in 0..columns as u32 {
        let (from, to) = (x(f64::from(i)) + half, x(f64::from(i) + 1.0) - half);
        // Under a sloping roof, each panel stops at its lower corner.
        let top = wall.top_at(from).min(wall.top_at(to));
        let base = wall.foot_at(from).max(wall.foot_at(to));
        let rise = (top - base) / rows;
        for j in 0..rows as u32 {
            let (low, high) = (
                base + rise * f64::from(j),
                base + rise * (f64::from(j) + 1.0),
            );
            add(from, to, low, (low + grid.mullion).min(high), false);
            let head = if j + 1 == rows as u32 {
                grid.mullion
            } else {
                0.0
            };
            add(from, to, low + grid.mullion, high - head, true);
            add(from, to, high - head, high, false);
        }
    }
    ComponentShape {
        id,
        category: Category::Walls,
        position: g.location_line.start,
        prisms,
        symbol: vec![],
        strokes: vec![],
        cloud: None,
    }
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
        let base = self.elevation(id).ok()?;
        let (prisms, symbol, position) = match &self.instance(id).ok()?.shape {
            Shape::Stair(stair) => {
                let rules = self.stair_rules(self.type_of(id).ok()?).ok()?;
                let height = self.top_of(id).ok()?.1;
                let (prisms, symbol) = stair.prisms(&rules, base, height);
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
            cloud: None,
        })
    }

    pub(crate) fn check_stair(&self, id: ElementId) -> Result<bool> {
        let stair = self.stair(id)?;
        let rules = self.stair_rules(self.type_of(id)?)?;
        rules.check()?;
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
            sweep: None,
            winders: false,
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
