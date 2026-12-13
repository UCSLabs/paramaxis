//! Walkthroughs: the way a camera goes through the building, and cameras that
//! stay where they were put.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use serde::{Deserialize, Serialize};

use crate::model::Record;
use crate::{Document, ElementId, Error, Orientation, Point2, Result, Side, Transaction, Upright};

/// How high eyes are above the floor, in millimetres.
pub const EYE_HEIGHT: f64 = 1700.0;

/// How far ahead of the eye a camera on foot looks at.
const AHEAD: f64 = 3000.0;

/// How much is taken in from inside a building, which is more than from
/// outside, in radians.
const WIDE: f64 = 1.0;

/// Millimetres walked in a second.
const PACE: f64 = 1400.0;

/// Turning by a radian takes as long as walking this far.
const TURN: f64 = 1000.0;

/// Where the camera is told to be at some point on the way.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// In millimetres.
    pub eye: [f64; 3],
    /// Which way back the eye is from what it looks at, in radians round from
    /// along the plan, and up, as in an [`Orientation`].
    pub yaw: f64,
    pub pitch: f64,
}

/// A way through a building, from the first of its stops to the last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Walk {
    pub stops: Vec<Stop>,
    /// Pictures from one end to the other.
    pub frames: u32,
    pub per_second: u32,
}

/// Which way one of some places is gone through.
fn way_at(points: &[Point2], i: usize) -> (f64, f64) {
    let last = points.len().saturating_sub(1);
    let (a, p, b) = (
        points[i.saturating_sub(1)],
        points[i],
        points[(i + 1).min(last)],
    );
    let way = (b.x - a.x, b.y - a.y);
    // Straight back the way it came says nothing of which way to look.
    match way.0.hypot(way.1) > 1.0 {
        true => way,
        false => (b.x - p.x, b.y - p.y),
    }
}

impl Stop {
    /// Level, and looking some way on plan.
    fn looking(at: Point2, z: f64, (dx, dy): (f64, f64)) -> Self {
        Self {
            eye: [at.x, at.y, z],
            yaw: (-dy).atan2(-dx),
            pitch: 0.0,
        }
    }

    /// Unit vector from what it looks at to the eye.
    fn back(&self) -> [f64; 3] {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        [cp * cy, cp * sy, sp]
    }

    /// Which way it looks on plan.
    pub fn ahead(&self) -> (f64, f64) {
        let (sin, cos) = self.yaw.sin_cos();
        (-cos, -sin)
    }

    pub fn orientation(&self) -> Orientation {
        let back = self.back();
        Orientation {
            target: std::array::from_fn(|i| self.eye[i] - back[i] * AHEAD),
            distance: AHEAD,
            yaw: self.yaw,
            pitch: self.pitch,
            angle: WIDE,
        }
    }

    /// Where a camera has its eye, however far ahead it looks.
    pub fn of(from: &Orientation) -> Self {
        let mut stop = Self {
            eye: from.target,
            yaw: from.yaw,
            pitch: from.pitch,
        };
        let back = stop.back();
        stop.eye = std::array::from_fn(|i| from.target[i] + back[i] * from.distance);
        stop
    }

    fn numbers(&self) -> [f64; 5] {
        let [x, y, z] = self.eye;
        [x, y, z, self.yaw, self.pitch]
    }
}

impl Walk {
    pub const FRAMES: std::ops::RangeInclusive<u32> = 2..=20_000;
    pub const PER_SECOND: std::ops::RangeInclusive<u32> = 1..=60;

    /// Through some places at one height, looking where it goes, at the pace
    /// of someone walking.
    fn through(points: &[Point2], z: f64) -> Self {
        let stops = points.iter().enumerate();
        let stops = stops.map(|(i, p)| Stop::looking(*p, z, way_at(points, i)));
        let mut walk = Self {
            stops: stops.collect(),
            frames: 2,
            per_second: 24,
        };
        let seconds = walk.moments().last().copied().unwrap_or_default() / PACE;
        let frames = (seconds * f64::from(walk.per_second)).round();
        // Too many to count stops at the most there can be.
        walk.frames = (frames as u32).clamp(*Self::FRAMES.start(), *Self::FRAMES.end());
        walk
    }

    /// Each stop as numbers, turning the short way round from the one before.
    fn unwound(&self) -> Vec<[f64; 5]> {
        let mut all: Vec<[f64; 5]> = vec![];
        for stop in &self.stops {
            let mut next = stop.numbers();
            if let Some(before) = all.last() {
                let turn = (next[3] - before[3] + PI).rem_euclid(TAU) - PI;
                next[3] = before[3] + turn;
            }
            all.push(next);
        }
        all
    }

    /// How far along the way each stop is, with turning counted as walking.
    fn moments(&self) -> Vec<f64> {
        let mut at = 0.0;
        let all = self.unwound();
        let steps = all.windows(2).map(|w| {
            let by: [f64; 5] = std::array::from_fn(|i| w[1][i] - w[0][i]);
            let moved = by[..3].iter().map(|v| v * v).sum::<f64>().sqrt();
            at += (moved + by[3].hypot(by[4]) * TURN).max(1.0);
            at
        });
        std::iter::once(0.0).chain(steps).collect()
    }

    /// Of the last picture.
    pub fn last(&self) -> f64 {
        f64::from(self.frames.saturating_sub(1))
    }

    /// Which picture each stop is in, not always a whole one.
    pub fn stops_at(&self) -> Vec<f64> {
        let moments = self.moments();
        let whole = moments.last().copied().unwrap_or(1.0).max(1.0);
        let shares = moments.iter().map(|m| m / whole * self.last());
        shares.collect()
    }

    /// The stop that a picture is nearest to, if it is as good as there.
    pub fn stop_near(&self, frame: f64) -> Option<usize> {
        let away = self.stops_at().into_iter().map(|at| (at - frame).abs());
        let nearest = away.enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.filter(|(_, away)| *away <= 0.5).map(|(i, _)| i)
    }

    /// Where the camera is for a picture, or between two. It goes smoothly
    /// through every stop.
    pub fn at(&self, frame: f64) -> Stop {
        let (all, moments) = (self.unwound(), self.moments());
        let share = (frame / self.last().max(1.0)).clamp(0.0, 1.0);
        let when = share * moments[moments.len() - 1];
        let next = moments.partition_point(|m| *m <= when);
        let i = next.clamp(1, all.len() - 1) - 1;
        // How fast it is going at a stop, from those on either side.
        let speed = |k: usize| -> [f64; 5] {
            let (a, b) = (k.saturating_sub(1), (k + 1).min(all.len() - 1));
            let time = moments[b] - moments[a];
            std::array::from_fn(|n| (all[b][n] - all[a][n]) / time)
        };
        let (from, to) = (speed(i), speed(i + 1));
        let time = moments[i + 1] - moments[i];
        let t = ((when - moments[i]) / time).clamp(0.0, 1.0);
        let (t2, t3) = (t * t, t * t * t);
        let [x, y, z, yaw, pitch] = std::array::from_fn(|n| {
            (2.0 * t3 - 3.0 * t2 + 1.0) * all[i][n]
                + (t3 - 2.0 * t2 + t) * time * from[n]
                + (3.0 * t2 - 2.0 * t3) * all[i + 1][n]
                + (t3 - t2) * time * to[n]
        });
        Stop {
            eye: [x, y, z],
            yaw,
            pitch: pitch.clamp(-FRAC_PI_2, FRAC_PI_2),
        }
    }

    /// The way as a line on plan.
    pub fn path(&self) -> Vec<Point2> {
        let parts = 24 * (self.stops.len() - 1);
        let at = |i| self.at(self.last() * i as f64 / parts as f64).eye;
        (0..=parts)
            .map(|i| Point2::new(at(i)[0], at(i)[1]))
            .collect()
    }

    /// The same with the camera somewhere else at a picture: the stop there
    /// moves, or there is another. Says which stop it is.
    pub fn with_stop(&self, frame: f64, stop: Stop) -> (Self, usize) {
        let mut walk = self.clone();
        if let Some(i) = self.stop_near(frame) {
            walk.stops[i] = stop;
            return (walk, i);
        }
        let i = self.stops_at().partition_point(|at| *at < frame);
        walk.stops.insert(i, stop);
        (walk, i)
    }

    fn on_plan(&self) -> Vec<Point2> {
        let eyes = self.stops.iter().map(|s| s.eye);
        eyes.map(|[x, y, _]| Point2::new(x, y)).collect()
    }

    /// Whether each stop looks level and the way it goes, not being turned.
    fn follows(&self) -> Vec<bool> {
        let points = self.on_plan();
        let stops = self.stops.iter().enumerate();
        let follows = stops.map(|(i, stop)| {
            let (dx, dy) = way_at(&points, i);
            let off = (-dy).atan2(-dx) - stop.yaw;
            let off = (off + PI).rem_euclid(TAU) - PI;
            off.abs() < 1e-3 && stop.pitch.abs() < 1e-3
        });
        follows.collect()
    }

    /// Turns some stops the way that they now go.
    fn aim(&mut self, which: &[bool]) {
        let points = self.on_plan();
        for (i, stop) in self.stops.iter_mut().enumerate() {
            let way = way_at(&points, i);
            if which[i] && way.0.hypot(way.1) > 1.0 {
                *stop = Stop::looking(points[i], stop.eye[2], way);
            }
        }
    }

    /// The same with a stop somewhere else on plan, at the height it was.
    /// Stops that look the way they go still do, and others look as before.
    pub fn moved_stop(&self, i: usize, to: Point2) -> Self {
        let (mut walk, follows) = (self.clone(), self.follows());
        (walk.stops[i].eye[0], walk.stops[i].eye[1]) = (to.x, to.y);
        walk.aim(&follows);
        walk
    }

    /// The same with a stop turned to look at a place on plan.
    pub fn turned_stop(&self, i: usize, to: Point2) -> Self {
        let mut walk = self.clone();
        let stop = &mut walk.stops[i];
        let way = (to.x - stop.eye[0], to.y - stop.eye[1]);
        if way.0.hypot(way.1) > 1.0 {
            stop.yaw = (-way.1).atan2(-way.0);
        }
        walk
    }

    /// The same with one more stop on the way, at a picture. Says which it is,
    /// or which was there already.
    pub fn split(&self, frame: f64) -> (Self, usize) {
        if let Some(i) = self.stop_near(frame) {
            return (self.clone(), i);
        }
        let mut follows = self.follows();
        let (mut walk, i) = self.with_stop(frame, self.at(frame));
        let before = i.saturating_sub(1);
        follows.insert(i, follows[before] && follows[i.min(follows.len() - 1)]);
        walk.aim(&follows);
        (walk, i)
    }

    /// The same without one of its stops, if that leaves a way to go.
    pub fn without_stop(&self, i: usize) -> Option<Self> {
        let mut walk = self.clone();
        (i < walk.stops.len() && walk.stops.len() > 2).then(|| {
            walk.stops.remove(i);
            walk
        })
    }

    pub(crate) fn check(&self) -> Result<()> {
        let no = |why: &str| Err(Error::InvalidValue(why.into()));
        if self.stops.len() < 2 {
            return no("a walkthrough needs somewhere to start and somewhere to end");
        }
        let mut all = self.stops.iter().flat_map(Stop::numbers);
        if !all.all(f64::is_finite) {
            return no("a walkthrough has to go somewhere");
        }
        if !Self::FRAMES.contains(&self.frames) {
            return no("a walkthrough has from 2 to 20000 frames");
        }
        if !Self::PER_SECOND.contains(&self.per_second) {
            return no("a walkthrough shows from 1 to 60 frames a second");
        }
        Ok(())
    }
}

impl Document {
    /// A name that no 3D view has yet, such as "Camera 2".
    pub fn fresh_view_name(&self, what: &str) -> String {
        let views = self.named_views();
        let mut names = (1..).map(|n| format!("{what} {n}"));
        let name = names.find(|n| !views.iter().any(|id| self.name(*id) == Ok(n)));
        name.unwrap_or_default()
    }

    /// Whether a view goes through the building.
    pub fn is_walk(&self, id: ElementId) -> bool {
        matches!(self.record(id), Ok(Record::Upright(u)) if u.walk.is_some())
    }
}

impl Transaction<'_> {
    /// A 3D view from one place on a level towards another, at the height of
    /// someone's eyes.
    pub fn create_camera(
        &mut self,
        level: ElementId,
        from: Point2,
        towards: Point2,
    ) -> Result<ElementId> {
        let (dx, dy) = (towards.x - from.x, towards.y - from.y);
        let far = dx.hypot(dy);
        if far < 1.0 {
            return Err(Error::InvalidValue("a camera has to look somewhere".into()));
        }
        let z = self.elevation(level)? + EYE_HEIGHT;
        let saved = Orientation {
            target: [towards.x, towards.y, z],
            distance: far,
            ..Stop::looking(from, z, (dx, dy)).orientation()
        };
        let like = Upright {
            saved: Some(saved),
            ..Default::default()
        };
        self.create_named_view(&self.fresh_view_name("Camera"), like)
    }

    /// A 3D view that goes through some places on a level.
    pub fn create_walk(&mut self, level: ElementId, points: &[Point2]) -> Result<ElementId> {
        let walk = Walk::through(points, self.elevation(level)? + EYE_HEIGHT);
        walk.check()?;
        let like = Upright {
            saved: Some(walk.at(0.0).orientation()),
            walk: Some(walk),
            ..Default::default()
        };
        self.create_named_view(&self.fresh_view_name("Walkthrough"), like)
    }

    /// Changes the way that a view goes.
    pub fn set_walk(&mut self, view: ElementId, walk: Walk) -> Result<()> {
        walk.check()?;
        self.check_named_view(view)?;
        self.set_upright(Upright {
            saved: Some(walk.at(0.0).orientation()),
            walk: Some(walk),
            ..self.upright(Some(Side::Model(view)))
        })
    }
}
