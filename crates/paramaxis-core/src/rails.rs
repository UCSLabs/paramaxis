//! Handrails on posts that go on round corners and over landings.

use crate::family::Prism;
use crate::stair::{Frame, STEEL, Stair, StairRules, prism, run_risers};
use crate::stair_landing::way_round;
use crate::{Line2, Point2};

/// What a type of railing says of its posts and rails.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RailingMake {
    /// How far apart posts are, at most.
    pub apart: f64,
    /// How wide a post is, each way.
    pub post: f64,
    /// Rails under the handrail, spaced evenly between it and the floor.
    pub lower: u32,
    /// How far apart balusters are, from the middle of one to the next, or 0
    /// for none.
    pub balusters: f64,
    /// Whether there is a pane of glass between each two posts.
    pub glass: bool,
}

impl Default for RailingMake {
    fn default() -> Self {
        Self {
            apart: 1000.0,
            post: 40.0,
            lower: 1,
            balusters: 0.0,
            glass: false,
        }
    }
}

/// How wide a baluster is, each way.
const BALUSTER: f64 = 20.0;
/// How thick a pane of glass is, how far it stays off posts, and how far it is
/// over the floor and under the handrail.
const PANE: (f64, f64, f64, f64) = (12.0, 10.0, 100.0, 100.0);

/// How far apart posts of stairs are, at most.
const APART: f64 = 1000.0;

/// The most rails a railing can have under its handrail.
pub const MOST_RAILS: i64 = 8;
/// Less of a turn than this is part of a curve, which has no post at each.
const CORNER: f64 = 0.3;
/// How far rails are in from the edge of a stair.
const INSET: f64 = 40.0;
/// Rails of stairs are this high over the nosings.
const HEIGHT: f64 = 900.0;

/// A place that a rail goes through, and what it is over there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stop {
    pub at: Point2,
    pub z: f64,
    /// Whether a post stands there, besides those that corners and ends have.
    pub post: bool,
}

impl Stop {
    pub fn new(at: Point2, z: f64) -> Self {
        Self { at, z, post: true }
    }

    fn passing(at: Point2, z: f64) -> Self {
        Self { at, z, post: false }
    }
}

fn gap(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// How far one way turns from another, to the left if positive.
fn turned(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1)
}

/// A handrail and a lower rail through places, `height` over each, on posts.
/// Lengths of it are mitred where they meet.
pub(crate) fn rails(stops: &[Stop], height: f64, make: RailingMake) -> Vec<Prism> {
    let (half, apart) = (make.post / 2.0, make.apart);
    let mut through: Vec<Stop> = vec![];
    for stop in stops {
        match through.last_mut() {
            Some(last) if gap(last.at, stop.at) < 1.0 => last.post |= stop.post,
            _ => through.push(*stop),
        }
    }
    let frames: Vec<_> = through
        .windows(2)
        .map(|w| Frame::new(Line2::new(w[0].at, w[1].at)))
        .collect();
    let (Some(first), Some(last)) = (through.first(), through.last()) else {
        return vec![];
    };
    let is_closed =
        frames.len() > 2 && gap(first.at, last.at) < 1.0 && (first.z - last.z).abs() < 1.0;
    let count = frames.len();
    // How far it turns at each place.
    let turns: Vec<f64> = (0..=count)
        .map(|i| match (i, is_closed) {
            (0, true) => turned(frames[count - 1].along, frames[0].along),
            (i, true) if i == count => turned(frames[count - 1].along, frames[0].along),
            (0, false) => 0.0,
            (i, false) if i == count => 0.0,
            _ => turned(frames[i - 1].along, frames[i].along),
        })
        .collect();

    let mut prisms = vec![];
    let post = |frame: &Frame, along: f64, z: f64| {
        let outline = frame.strip(along - half, along + half, half);
        prism(outline, z, z + height - 40.0, STEEL)
    };
    for (i, frame) in frames.iter().enumerate() {
        let length = frame.line.length();
        let (from, to) = (through[i], through[i + 1]);
        let slope = (to.z - from.z) / length;
        let is_corner = |i: usize| turns[i].abs() > CORNER;
        // One at the far end of each length, and the first has another.
        let mut posts = vec![];
        if i == 0 && !is_closed {
            posts.push(half.min(length / 2.0));
        }
        let spaces = (length / apart).ceil().max(1.0) as u32;
        posts.extend((1..spaces).map(|n| length * f64::from(n) / f64::from(spaces)));
        if i + 1 == count && !is_closed {
            posts.push((length - half).max(length / 2.0));
        } else if to.post || is_corner(i + 1) {
            posts.push(length);
        }
        for along in &posts {
            prisms.push(post(frame, *along, from.z + slope * along));
        }
        // Balusters between the posts, as evenly as they go between each two.
        let mut ends = posts.clone();
        ends.extend([0.0, length]);
        ends.sort_by(f64::total_cmp);
        let clear = half + BALUSTER;
        for pair in ends.windows(2).filter(|_| make.balusters > 0.0) {
            let (a, b) = (pair[0], pair[1]);
            let spaces = ((b - a) / make.balusters).round().max(1.0) as u32;
            for n in 1..spaces {
                let along = a + (b - a) * f64::from(n) / f64::from(spaces);
                if posts.iter().any(|p| (p - along).abs() < clear) {
                    continue;
                }
                let outline = frame.strip(
                    along - BALUSTER / 2.0,
                    along + BALUSTER / 2.0,
                    BALUSTER / 2.0,
                );
                let z = from.z + slope * along;
                prisms.push(prism(outline, z, z + height - 40.0, STEEL));
            }
        }
        // Panes of glass between each two posts, or the ends.
        for pair in ends.windows(2).filter(|_| make.glass) {
            let (thick, off, over, under) = PANE;
            let (a, b) = (pair[0], pair[1]);
            let clear = |at: f64| match posts.iter().any(|p| (p - at).abs() < 1.0) {
                true => half + off,
                false => 0.0,
            };
            let (a, b) = (a + clear(a), b - clear(b));
            if b - a < 50.0 {
                continue;
            }
            let outline = frame.strip(a, b, thick / 2.0);
            let z = from.z + slope * a;
            prisms.push(Prism {
                tilt: (frame.along.0 * slope, frame.along.1 * slope),
                ..prism(
                    outline,
                    z + over,
                    z + height - 40.0 - under,
                    crate::Color::GLASS,
                )
            });
        }
        // Cut along the line that halves each corner.
        let mitre = |turn: f64, half: f64| {
            let cut = half * (turn / 2.0).tan();
            let is_sharp = turn.abs() > 2.8 || cut.abs() > length / 2.0;
            if is_sharp { 0.0 } else { cut }
        };
        // The handrail, and those under it evenly spaced.
        let under = make.lower.min(MOST_RAILS as u32);
        let lower = (1..=under).map(|n| {
            let at = height * f64::from(n) / f64::from(under + 1);
            (at, at + 20.0, 10.0)
        });
        for (low, high, half) in std::iter::once((height - 40.0, height, 25.0)).chain(lower) {
            let (start, end) = (mitre(turns[i], half), mitre(turns[i + 1], half));
            let outline = vec![
                frame.at(-start, -half),
                frame.at(length + end, -half),
                frame.at(length - end, half),
                frame.at(start, half),
            ];
            let z = from.z - slope * start;
            prisms.push(Prism {
                tilt: (frame.along.0 * slope, frame.along.1 * slope),
                ..prism(outline, z + low, z + high, STEEL)
            });
        }
    }
    prisms
}

/// Where the rail on one side goes between the head of a run and the foot of
/// the next: the corners of it, and whether the last is straight back from that
/// foot. `left` is how far to the left of the middle of both it is.
fn corners(from: Frame, to: Frame, left: f64, width: f64) -> Vec<Point2> {
    let (end, start) = (from.at(from.line.length(), left), to.at(0.0, left));
    let angle = turned(from.along, to.along);
    if angle.abs() < 0.05 {
        return vec![];
    }
    if angle.abs() > std::f64::consts::PI - 0.1 {
        // Straight across on the inside, and round the landing on the outside.
        let (dx, dy) = from.along;
        let aside =
            dx * (to.line.start.y - from.line.end.y) - dy * (to.line.start.x - from.line.end.x);
        if aside * left > 0.0 {
            return vec![];
        }
        let out = width - INSET;
        return vec![from.at(from.line.length() + out, left), to.at(-out, left)];
    }
    // Where both sides meet, if that is on from one and back from the other.
    let (a, b) = (from.along, to.along);
    let cross = a.0 * b.1 - a.1 * b.0;
    let apart = (start.x - end.x, start.y - end.y);
    let on = (apart.0 * b.1 - apart.1 * b.0) / cross;
    let back = (apart.0 * a.1 - apart.1 * a.0) / cross;
    match on > 1.0 && back < -1.0 {
        true => vec![Point2::new(end.x + a.0 * on, end.y + a.1 * on)],
        false => vec![],
    }
}

impl Stair {
    /// The rails on both sides of straight runs, over the landings between.
    pub(crate) fn rails(
        &self,
        rules: &StairRules,
        base: f64,
        climbs: &[(f64, f64)],
        make: RailingMake,
    ) -> Vec<Prism> {
        let frames: Vec<_> = self.runs.iter().map(|r| Frame::new(*r)).collect();
        let mut prisms = vec![];
        for is_left in [false, true] {
            let mut stops: Vec<Stop> = vec![];
            for (i, (frame, (from, to))) in frames.iter().zip(climbs).enumerate() {
                let length = frame.line.length();
                let risers = run_risers(length, rules);
                // Over the nosings, which are a riser up at the foot of a run.
                let lift = match rules.is_ramp() {
                    true => 0.0,
                    false => (to - from) / f64::from(risers),
                };
                let sides = self.run_sides(i).moved_in(INSET);
                let side = if is_left { sides.left } else { sides.right };
                let left = side[0].1;
                let foot = Stop::new(frame.at(0.0, left), base + from + lift);
                if let (Some(last), Some(before)) = (stops.last().copied(), i.checked_sub(1)) {
                    let climbed = base + from - last.z;
                    // Steps that go round have no landing to follow.
                    let is_odd = self.is_run_sketched(before) || self.is_run_sketched(i);
                    let sketched = match is_odd {
                        true => Some(self.landing_after(before)),
                        false => self.sketched_after(before),
                    };
                    let sketched = sketched.filter(|_| climbed <= 1.0);
                    let corners = match &sketched {
                        Some(outline) => {
                            // On from the run, the edge to its right goes the same way round.
                            way_round(outline, INSET, [last.at, foot.at], !is_left)
                        }
                        None => corners(frames[before], *frame, left, self.width),
                    };
                    let is_straight = match &sketched {
                        Some(_) => {
                            let from = corners.last().copied().unwrap_or(last.at);
                            let leg = (foot.at.x - from.x, foot.at.y - from.y);
                            turned(leg, frame.along).abs() < 0.05
                        }
                        None => {
                            !corners.is_empty()
                                || turned(frames[before].along, frame.along).abs() < 0.05
                        }
                    };
                    let way: Vec<_> = std::iter::once(last.at)
                        .chain(corners)
                        .chain([foot.at])
                        .collect();
                    let whole: f64 = way.windows(2).map(|w| gap(w[0], w[1])).sum();
                    let (mut gone, mut posted) = (0.0, 0.0);
                    for pair in way.windows(3) {
                        gone += gap(pair[0], pair[1]);
                        // Round a curve they are as far apart as elsewhere.
                        let ways =
                            [0, 1].map(|i| (pair[i + 1].x - pair[i].x, pair[i + 1].y - pair[i].y));
                        let on = gone - posted + gap(pair[1], pair[2]);
                        let post = turned(ways[0], ways[1]).abs() > CORNER || on > APART;
                        if post {
                            posted = gone;
                        }
                        // It climbs all the way where steps go round.
                        let z = match climbed > 1.0 {
                            true => last.z + (foot.z - last.z) * gone / whole,
                            false => last.z,
                        };
                        stops.push(Stop {
                            at: pair[1],
                            z,
                            post,
                        });
                    }
                    // Level until one tread before the first step.
                    let going = length / f64::from((risers - 1).max(1));
                    let left_over = gap(way[way.len() - 2], foot.at);
                    if climbed <= 1.0 && is_straight && left_over > going + 1.0 {
                        stops.push(Stop::passing(frame.at(-going, left), last.z));
                    }
                    if whole < 60.0 {
                        // No room for a rail between, so a post takes both.
                        prisms.extend(rails(&stops, HEIGHT, make));
                        stops.clear();
                    }
                }
                stops.push(foot);
                // Along its side, with posts as on a landing where that curves.
                let mut posted = 0.0;
                let corners = side.len() - 1;
                for at in 1..corners {
                    let [before, here, after] = [at - 1, at, at + 1].map(|i| side[i]);
                    let ways = [(before, here), (here, after)].map(|(a, b)| (b.0 - a.0, b.1 - a.1));
                    let post = turned(ways[0], ways[1]).abs() > CORNER || after.0 - posted > APART;
                    if post {
                        posted = here.0;
                    }
                    let share = here.0 / length;
                    stops.push(Stop {
                        at: frame.at(here.0, here.1),
                        z: foot.z + (base + to - foot.z) * share,
                        post,
                    });
                }
                let head = frame.at(length, side[corners].1);
                stops.push(Stop::new(head, base + to));
            }
            prisms.extend(rails(&stops, HEIGHT, make));
        }
        prisms
    }
}
