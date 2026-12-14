//! Runs of stairs and ramps whose sides are not straight.

use crate::stair::{Frame, Stair};
use crate::stair_landing::Sketched;
use crate::{Boundary, Document, ElementId, Error, Line2, Loop, Point2, Result, Transaction};

/// How near to the middle of a run its sides may come.
const NARROWEST: f64 = 50.0;
const CLOSE: f64 = 0.5;

/// Both sides of a run, as how far along it and how far to the left of its
/// middle each corner is, going up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RunSides {
    pub right: Vec<(f64, f64)>,
    pub left: Vec<(f64, f64)>,
}

impl RunSides {
    pub fn straight(length: f64, half: f64) -> Self {
        Self {
            right: vec![(0.0, -half), (length, -half)],
            left: vec![(0.0, half), (length, half)],
        }
    }

    /// Those of an anticlockwise outline, which has to go straight across at
    /// its foot and its head, and not double back between them.
    fn of(outline: &[Point2], frame: &Frame) -> Option<Self> {
        let (start, (dx, dy)) = (frame.line.start, frame.along);
        let local = outline.iter().map(|p| {
            let (x, y) = (p.x - start.x, p.y - start.y);
            (x * dx + y * dy, y * dx - x * dy)
        });
        let local: Vec<(f64, f64)> = local.collect();
        let along = local.iter().map(|p| p.0);
        let (foot, head) = (
            along.clone().fold(f64::MAX, f64::min),
            along.fold(f64::MIN, f64::max),
        );
        // The outermost corner at one end, to one side.
        let corner = |end: f64, side: f64| {
            let there = local.iter().enumerate();
            there
                .filter(|(_, p)| (p.0 - end).abs() < CLOSE)
                .max_by(|a, b| (a.1.1 * side).total_cmp(&(b.1.1 * side)))
                .map(|(i, _)| i)
        };
        let chain = |from: usize, to: usize| {
            let count = (to + local.len() - from) % local.len();
            let corners = (0..=count).map(|i| local[(from + i) % local.len()]);
            corners.collect::<Vec<_>>()
        };
        let right = chain(corner(foot, -1.0)?, corner(head, -1.0)?);
        let mut left = chain(corner(head, 1.0)?, corner(foot, 1.0)?);
        left.reverse();
        let goes_up = |side: &[(f64, f64)]| side.windows(2).all(|w| w[1].0 >= w[0].0 - CLOSE);
        let sound = goes_up(&right)
            && goes_up(&left)
            && right.iter().all(|p| p.1 <= -NARROWEST)
            && left.iter().all(|p| p.1 >= NARROWEST);
        sound.then_some(Self { right, left })
    }

    pub fn ends(&self) -> [f64; 2] {
        [self.right[0].0, self.right[self.right.len() - 1].0]
    }

    /// How far out a side is, just past a place along it or just before.
    fn out(side: &[(f64, f64)], along: f64, past: bool) -> f64 {
        let on = |w: &&[(f64, f64)]| match past {
            true => along < w[1].0 - 1e-6,
            false => along <= w[1].0 + 1e-6 && w[1].0 > w[0].0 + 1e-6,
        };
        match side.windows(2).find(on) {
            Some(w) => {
                let share = ((along - w[0].0) / (w[1].0 - w[0].0).max(1e-9)).clamp(0.0, 1.0);
                w[0].1 + (w[1].1 - w[0].1) * share
            }
            None => side[side.len() - 1].1,
        }
    }

    /// From the right side to the left at a place along, `clear` in from both.
    pub fn across(&self, frame: &Frame, along: f64, past: bool, clear: f64) -> Line2 {
        Line2::new(
            frame.at(along, Self::out(&self.right, along, past) + clear),
            frame.at(along, Self::out(&self.left, along, past) - clear),
        )
    }

    /// The part between two places along, anticlockwise from the right of its
    /// foot, `clear` in from both sides.
    pub fn part(&self, frame: &Frame, from: f64, to: f64, clear: f64) -> Loop {
        let (low, high) = (
            self.across(frame, from, true, clear),
            self.across(frame, to, false, clear),
        );
        let between = |p: &&(f64, f64)| p.0 > from + CLOSE && p.0 < to - CLOSE;
        let right = self.right.iter().filter(between);
        let left = self.left.iter().rev().filter(between);
        std::iter::once(low.start)
            .chain(right.map(|p| frame.at(p.0, p.1 + clear)))
            .chain([high.start, high.end])
            .chain(left.map(|p| frame.at(p.0, p.1 - clear)))
            .chain([low.end])
            .collect()
    }

    /// Lines so far inside each side, from the same foot to the same head.
    pub fn moved_in(&self, by: f64) -> Self {
        let all = self.right.iter().chain(self.left.iter().rev());
        let outline: Vec<_> = all.map(|p| Point2::new(p.0, p.1)).collect();
        let mut inner = crate::stair_landing::moved_in(&outline, by)
            .into_iter()
            .map(|p| (p.x, p.y))
            .collect::<Vec<_>>();
        let mut left = inner.split_off(self.right.len());
        left.reverse();
        let mut sides = Self { right: inner, left };
        let ends = self.ends();
        for side in [&mut sides.right, &mut sides.left] {
            let last = side.len() - 1;
            (side[0].0, side[last].0) = (ends[0], ends[1]);
        }
        sides
    }

    /// The least that either side is from the middle.
    pub fn narrowest(&self) -> f64 {
        let all = self.right.iter().chain(&self.left);
        all.map(|p| p.1.abs()).fold(f64::MAX, f64::min)
    }
}

impl Stair {
    fn sketched_run(&self, run: usize) -> Option<&Sketched> {
        self.sketched_runs.iter().find(|r| r.after == run)
    }

    pub(crate) fn is_run_sketched(&self, run: usize) -> bool {
        self.sketched_run(run).is_some()
    }

    pub(crate) fn run_sides(&self, run: usize) -> RunSides {
        let frame = Frame::new(self.runs[run]);
        let sketched = self.sketched_run(run);
        let sides = sketched.and_then(|r| RunSides::of(&r.flat(), &frame));
        sides.unwrap_or_else(|| RunSides::straight(frame.line.length(), self.width / 2.0))
    }

    pub(crate) fn check_sketched_runs(&self) -> Result<()> {
        for (i, sketched) in self.sketched_runs.iter().enumerate() {
            sketched.boundary().check_edges()?;
            let twice = self.sketched_runs[..i].iter();
            let twice = twice.clone().any(|r| r.after == sketched.after);
            let run = self.runs.get(sketched.after);
            let run = run.filter(|_| !twice && self.sweep.is_none());
            let fits = run.is_some_and(|run| {
                let sides = RunSides::of(&sketched.flat(), &Frame::new(*run));
                let ends = sides.map(|s| s.ends());
                ends.is_some_and(|[from, to]| from.abs() < 1.0 && (to - run.length()).abs() < 1.0)
            });
            if !fits {
                return Err(misshapen());
            }
        }
        Ok(())
    }
}

fn misshapen() -> Error {
    Error::InvalidValue(
        "a run has to go straight across at its foot and its head, with a side on each side of \
         its middle and neither going back on itself"
            .into(),
    )
}

impl Document {
    /// How many straight runs a stair or a ramp has. A spiral has none.
    pub fn stair_run_count(&self, id: ElementId) -> usize {
        let stair = self.stair(id).ok().filter(|s| s.sweep.is_none());
        stair.map_or(0, |s| s.runs.len())
    }

    fn check_run(&self, id: ElementId, run: usize) -> Result<&Stair> {
        let stair = self.stair(id)?;
        match self.stair_run_count(id) {
            count if run < count => Ok(stair),
            0 => Err(Error::InvalidValue("a spiral has no straight runs".into())),
            count => Err(Error::InvalidValue(format!(
                "run {} was asked for, and the last is run {count}",
                run + 1
            ))),
        }
    }

    /// The outline of one run of a stair or ramp, from zero at the foot.
    pub fn stair_run(&self, id: ElementId, run: usize) -> Result<Boundary> {
        let stair = self.check_run(id, run)?;
        Ok(match stair.sketched_run(run) {
            Some(sketched) => sketched.boundary(),
            None => {
                let frame = Frame::new(stair.runs[run]);
                let length = frame.line.length();
                vec![frame.strip(0.0, length, stair.width / 2.0)].into()
            }
        })
    }

    pub fn has_sketched_runs(&self, id: ElementId) -> bool {
        self.stair(id).is_ok_and(|s| !s.sketched_runs.is_empty())
    }
}

impl Transaction<'_> {
    /// Gives one run of a stair or a ramp another outline. The run becomes as
    /// long as that is, with the treads that it has room for.
    pub fn set_stair_run(&mut self, id: ElementId, run: usize, to: Boundary) -> Result<()> {
        let stair = self.check_run(id, run)?;
        to.check_edges()?;
        let (frame, half) = (Frame::new(stair.runs[run]), stair.width / 2.0);
        let mut to = to;
        let (Some(outline), true) = (to.loops.pop(), to.loops.is_empty()) else {
            return Err(Error::InvalidValue("a run has one outline".into()));
        };
        let sketched = Sketched::new(run, outline, to.bulges.pop().unwrap_or_default());
        let sides = RunSides::of(&sketched.flat(), &frame).ok_or_else(misshapen)?;
        let [from, until] = sides.ends();
        let plain = [&sides.right, &sides.left]
            .iter()
            .all(|side| side.iter().all(|p| (p.1.abs() - half).abs() < CLOSE));
        self.update_stair(id, |s| {
            // As it was, if it only starts and ends where it did.
            if from.abs() > CLOSE || (until - frame.line.length()).abs() > CLOSE {
                s.runs[run] = Line2::new(frame.at(from, 0.0), frame.at(until, 0.0));
            }
            s.sketched_runs.retain(|r| r.after != run);
            if !plain {
                s.sketched_runs.push(sketched);
                s.sketched_runs.sort_by_key(|r| r.after);
            }
        })
    }

    /// Gives every run straight sides again, as far apart as the stair is wide.
    pub fn straighten_stair_runs(&mut self, id: ElementId) -> Result<()> {
        self.update_stair(id, |s| s.sketched_runs.clear())
    }
}
