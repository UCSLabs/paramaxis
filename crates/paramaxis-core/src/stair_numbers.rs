//! Numbers on the treads or the risers of a stair.

use crate::stair::{Frame, Stair, run_risers, winders};
use crate::{Document, Draft, ElementId, Point2, StairRules};

/// How far from the middle of a run numbers can be, as a share of the way to
/// its edge.
const FURTHEST: f64 = 0.8;

/// Where plans are cut above their level unless they say, and how far below
/// it they still show things.
const CUT: f64 = 1200.0;
const DEPTH: f64 = 600.0;

fn middle(points: &[Point2]) -> Point2 {
    let count = points.len().max(1) as f64;
    let sum = points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.x, y + p.y));
    Point2::new(sum.0 / count, sum.1 / count)
}

impl Stair {
    /// Where numbers go, going up: one for each riser, or for each tread
    /// that one leads to. Landings are among those, but are not numbered.
    fn numbered(&self, rules: &StairRules, aside: f64, risers: bool) -> Vec<(Point2, bool)> {
        let aside = aside.clamp(-FURTHEST, FURTHEST) * self.width / 2.0;
        if let Some(sweep) = self.sweep {
            let treads = run_risers(self.run_length(&self.runs[0]), rules) - 1;
            // Its left is inwards if it goes round anticlockwise.
            let radius = self.runs[0].length() - aside * sweep.signum();
            let place = |i: f64| self.round(i / f64::from(treads), radius);
            let places: Vec<_> = match risers {
                true => (0..=treads).map(|i| place(f64::from(i))).collect(),
                false => (0..treads).map(|i| place(f64::from(i) + 0.5)).collect(),
            };
            return places.into_iter().map(|p| (p, true)).collect();
        }
        let frames: Vec<_> = self.runs.iter().map(|r| Frame::new(*r)).collect();
        let mut places = vec![];
        for (i, frame) in frames.iter().enumerate() {
            let length = frame.line.length();
            let treads = run_risers(length, rules) - 1;
            let tread = length / f64::from(treads);
            let place = |n: f64| frame.at(tread * n, aside);
            match risers {
                true => places.extend((0..=treads).map(|n| (place(f64::from(n)), true))),
                false => places.extend((0..treads).map(|n| (place(f64::from(n) + 0.5), true))),
            }
            let Some(next) = frames.get(i + 1) else {
                break;
            };
            let round = match self.winders {
                true => winders(*frame, *next, self.width),
                false => None,
            };
            let (between, landing) = match round {
                Some(round) => (round.steps.iter().map(|s| middle(s)).collect(), false),
                None => (vec![middle(&self.landing_after(i))], true),
            };
            match risers {
                // From each of those steps up to the next.
                true => places.extend(between.windows(2).map(|w| (middle(w), true))),
                false => places.extend(between.into_iter().map(|p| (p, !landing))),
            }
        }
        places
    }

    /// How far to the left of the middle a place on one of its runs is, as a
    /// share of the way to the edge.
    fn aside(&self, at: Point2) -> Option<f64> {
        let half = self.width / 2.0;
        if let Some(sweep) = self.sweep {
            let run = self.runs[0];
            let out = (at.x - run.end.x).hypot(at.y - run.end.y);
            let aside = (run.length() - out) / half * sweep.signum();
            return (aside.abs() <= 1.0).then_some(aside);
        }
        let mut runs = self.runs.iter().enumerate();
        runs.find_map(|(i, run)| {
            let frame = Frame::new(*run);
            let outline = self.run_sides(i).part(&frame, 0.0, run.length(), 0.0);
            crate::slab::contains(&outline, at).then(|| run.left_of(at) / half)
        })
    }
}

impl Document {
    /// The numbers of the steps of a stair, and where each is written: those
    /// between two elevations, of the highest storey that has any there. Empty
    /// if it is not one, or is a ramp.
    pub fn step_numbers(
        &self,
        stair: ElementId,
        (aside, risers, first): (f64, bool, i64),
        [low, high]: [f64; 2],
    ) -> Vec<(Point2, String)> {
        let rules = self.type_of(stair).and_then(|t| self.stair_rules(t));
        let (Ok(shape), Ok(rules)) = (self.stair(stair), rules) else {
            return vec![];
        };
        if rules.is_ramp() || shape.runs.is_empty() {
            return vec![];
        }
        let (Ok(flights), Ok((count, _))) = (self.flights(stair), self.risers(stair)) else {
            return vec![];
        };
        let places = shape.numbered(&rules, aside, risers);
        for (base, height) in flights.into_iter().rev() {
            let rise = height / f64::from(count.max(1));
            // Each is numbered after those below it, but for landings.
            let mut next = first;
            let steps = (0_i32..).zip(&places).filter_map(|(i, (p, is_step))| {
                let n = next;
                next += i64::from(*is_step);
                is_step.then_some((i, *p, n))
            });
            let steps: Vec<_> = steps.collect();
            let seen = steps.into_iter().filter(|(i, _, _)| {
                let foot = base + rise * f64::from(*i);
                foot <= high + 1e-6 && foot + rise >= low - 1e-6
            });
            let seen: Vec<_> = seen.map(|(_, p, n)| (p, n.to_string())).collect();
            if !seen.is_empty() {
                return seen;
            }
        }
        vec![]
    }

    /// The lowest and the highest that a plan shows the steps of stairs.
    pub(crate) fn steps_shown(&self, view: ElementId) -> Option<[f64; 2]> {
        let level = self.elevation(self.view_kind(view).ok()?.level()).ok()?;
        let cut = self.view_settings(view).ok()?.cut_height.unwrap_or(CUT);
        Some([level - DEPTH, level + cut])
    }

    /// The stair whose steps are at a place on the plan of a level, as what
    /// numbers them down that side of it.
    pub fn steps_under(&self, level: ElementId, at: Point2) -> Option<Draft> {
        let here = self.level(level).ok()?.elevation;
        self.instances().find_map(|(id, _)| {
            let stair = self.stair(id).ok()?;
            let starts = |(base, _): &(f64, f64)| (base - here).abs() < CUT;
            if !self.flights(id).ok()?.iter().any(starts) {
                return None;
            }
            let aside = stair.aside(at)?.clamp(-FURTHEST, FURTHEST);
            let draft = Draft::Steps {
                stair: id,
                aside,
                risers: false,
                first: 1,
            };
            let range = [here - DEPTH, here + CUT];
            (!self.step_numbers(id, (aside, false, 1), range).is_empty()).then_some(draft)
        })
    }
}
