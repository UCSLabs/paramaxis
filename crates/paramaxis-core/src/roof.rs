//! Works out the faces of a sloping roof from its footprint.
//!
//! The footprint's edges are imagined moving inwards as height increases, each
//! at a rate set by its slope, and gable edges not at all. What the corners
//! trace out are the hips, valleys and ridges (a weighted straight skeleton).

use crate::slab::{Loop, contains, edges, is_hole, signed_area};
use crate::{Error, Line2, Point2, Result};

/// A flat part of a roof, rising from one edge of the footprint.
#[derive(Debug, Clone, PartialEq)]
pub struct RoofFace {
    /// Corners in plan, each with its height above the eaves.
    pub corners: Vec<(Point2, f64)>,
    /// Height gained per unit of distance in from the edge.
    pub pitch: f64,
    /// The edge it rises from, with the face on its left.
    pub edge: Line2,
    /// Height above the eaves at that edge.
    pub base: f64,
    /// How far each corner of its top leans from the one under it, from 0 for
    /// upright to 1 for square to the slope. Empty if all are upright.
    pub leans: Vec<f64>,
}

impl RoofFace {
    pub(crate) fn outline(&self) -> Loop {
        self.corners.iter().map(|(p, _)| *p).collect()
    }

    /// How far a line square to the slope goes in plan on its way up through a
    /// thickness that is measured upright.
    pub(crate) fn lean(&self, thickness: f64) -> (f64, f64) {
        let (dx, dy) = self.edge.direction_at(0.0);
        let by = -self.pitch / (1.0 + self.pitch * self.pitch) * thickness;
        (-dy * by, dx * by)
    }

    /// Its corners as they are some way up through it, with heights that leave
    /// that out.
    pub fn corners_up(&self, rise: f64) -> Vec<(Point2, f64)> {
        if self.leans.is_empty() {
            return self.corners.clone();
        }
        let (x, y) = self.lean(rise);
        let corners = self.corners.iter().zip(&self.leans);
        let corners = corners.map(|((p, _), share)| {
            let p = Point2::new(p.x + x * share, p.y + y * share);
            (p, self.height_at(p))
        });
        corners.collect()
    }

    /// Whether a point in plan is under the face.
    pub fn covers(&self, p: Point2) -> bool {
        contains(&self.outline(), p)
    }

    /// Height above the eaves at a point in plan, as if the face went on for ever.
    pub fn height_at(&self, p: Point2) -> f64 {
        let Line2 {
            start: a, end: b, ..
        } = self.edge;
        let length = distance(a, b);
        ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) / length * self.pitch + self.base
    }

    /// Area measured along the slope.
    pub fn area(&self) -> f64 {
        signed_area(&self.outline()).abs() / self.pitch.atan().cos()
    }
}

/// Closer than this, in millimetres, is the same place.
const NEAR: f64 = 0.05;
/// The shallowest and steepest slopes, in degrees.
pub(crate) const SLOPES: std::ops::RangeInclusive<f64> = 1.0..=80.0;

/// An edge of the footprint: a line that moves to its left.
#[derive(Debug, Clone, Copy)]
struct Edge {
    at: Point2,
    along: (f64, f64),
    /// Distance moved per unit of height. Zero for a gable.
    speed: f64,
}

impl Edge {
    fn normal(&self) -> (f64, f64) {
        (-self.along.1, self.along.0)
    }

    /// How far left of the line, as it is at `height`, a point is.
    fn gap(&self, p: Point2, height: f64) -> f64 {
        let n = self.normal();
        (p.x - self.at.x) * n.0 + (p.y - self.at.y) * n.1 - self.speed * height
    }
}

/// A corner of the moving outline, between two edges.
#[derive(Debug, Clone, Copy)]
struct Corner {
    before: usize,
    after: usize,
    previous: usize,
    next: usize,
    /// Where it was at height zero, projected back, and how it moves with height.
    origin: Point2,
    motion: (f64, f64),
    /// Where this corner came into being.
    born: (Point2, f64),
    alive: bool,
}

impl Corner {
    fn at(&self, height: f64) -> Point2 {
        Point2::new(
            self.origin.x + self.motion.0 * height,
            self.origin.y + self.motion.1 * height,
        )
    }
}

fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn distance(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

struct Wavefront {
    edges: Vec<Edge>,
    corners: Vec<Corner>,
    /// Finished hips, valleys and ridges, for the face of each edge.
    arcs: Vec<Vec<[(Point2, f64); 2]>>,
}

fn too_complicated<T>() -> Result<T> {
    Err(Error::InvalidValue(
        "a roof with these slopes cannot be worked out".into(),
    ))
}

impl Wavefront {
    /// Where the lines of two edges cross, as a position at height zero and a
    /// motion. `None` if they are in line and part company.
    fn meeting(&self, a: usize, b: usize, near: (Point2, f64)) -> Option<(Point2, (f64, f64))> {
        let (e, f) = (&self.edges[a], &self.edges[b]);
        let sine = cross(e.along, f.along);
        let (p, height) = near;
        if sine.abs() < 1e-7 {
            if (e.speed - f.speed).abs() > 1e-9
                || e.along.0 * f.along.0 + e.along.1 * f.along.1 < 0.0
            {
                return None;
            }
            let n = e.normal();
            let motion = (n.0 * e.speed, n.1 * e.speed);
            let origin = Point2::new(p.x - motion.0 * height, p.y - motion.1 * height);
            return Some((origin, motion));
        }
        // Solves for the point that is on both lines, for height 0 and height 1.
        let solve = |height: f64| {
            let shift = |e: &Edge| {
                let n = e.normal();
                (
                    e.at.x + n.0 * e.speed * height,
                    e.at.y + n.1 * e.speed * height,
                )
            };
            let (u, v) = (shift(e), shift(f));
            let along = cross((v.0 - u.0, v.1 - u.1), f.along) / sine;
            Point2::new(u.0 + e.along.0 * along, u.1 + e.along.1 * along)
        };
        let (origin, later) = (solve(0.0), solve(1.0));
        Some((origin, (later.x - origin.x, later.y - origin.y)))
    }

    /// Ends a corner's travels, leaving a hip or valley behind it.
    fn retire(&mut self, id: usize, at: (Point2, f64)) {
        let corner = &mut self.corners[id];
        corner.alive = false;
        let (from, before, after) = (corner.born, corner.before, corner.after);
        self.add_arc(before, after, from, at);
    }

    fn add_arc(&mut self, a: usize, b: usize, from: (Point2, f64), to: (Point2, f64)) {
        if distance(from.0, to.0) > NEAR || (from.1 - to.1).abs() > NEAR {
            self.arcs[a].push([from, to]);
            if a != b {
                self.arcs[b].push([from, to]);
            }
        }
    }

    fn alive(&self) -> Vec<usize> {
        (0..self.corners.len())
            .filter(|i| self.corners[*i].alive)
            .collect()
    }

    /// Whether the outline turns right at a corner, so that it can run into
    /// the far side.
    fn is_reflex(&self, id: usize) -> bool {
        let c = &self.corners[id];
        cross(self.edges[c.before].along, self.edges[c.after].along) < -1e-7
    }

    /// The next height at which the outline changes, at or after `height`.
    fn next_event(&self, height: f64) -> Option<f64> {
        let mut soonest = f64::INFINITY;
        let mut offer = |h: f64| {
            if h >= height - 1e-6 && h < soonest {
                soonest = h.max(height);
            }
        };
        let alive = self.alive();
        for &i in &alive {
            let (c, d) = (&self.corners[i], &self.corners[self.corners[i].next]);
            // An edge shrinks to nothing.
            let along = self.edges[c.after].along;
            let length = |h: f64| {
                let (p, q) = (c.at(h), d.at(h));
                (q.x - p.x) * along.0 + (q.y - p.y) * along.1
            };
            let (now, rate) = (length(height), length(height + 1.0) - length(height));
            if rate < -1e-9 {
                offer(height + (now / -rate).max(0.0));
            }
            if !self.is_reflex(i) {
                continue;
            }
            // A corner runs into an edge across from it.
            for &j in &alive {
                let edge = self.corners[j].after;
                if edge == c.before || edge == c.after {
                    continue;
                }
                let e = &self.edges[edge];
                let gap = |h: f64| e.gap(c.at(h), h);
                let (now, rate) = (gap(height), gap(height + 1.0) - gap(height));
                if rate < -1e-9 && now > -NEAR {
                    let h = height + (now / -rate).max(0.0);
                    if self.reaches(j, c.at(h), h) {
                        offer(h);
                    }
                }
            }
        }
        soonest.is_finite().then_some(soonest)
    }

    /// Whether a point on the line of the edge after corner `j` is within the
    /// edge, as it is at a height.
    fn reaches(&self, j: usize, p: Point2, height: f64) -> bool {
        let c = &self.corners[j];
        let along = self.edges[c.after].along;
        let (a, b) = (c.at(height), self.corners[c.next].at(height));
        let part = |q: Point2| (q.x - a.x) * along.0 + (q.y - a.y) * along.1;
        part(p) >= -NEAR && part(p) <= part(b) + NEAR
    }

    /// Makes every change that happens at a height. Returns whether there were any.
    fn change(&mut self, height: f64) -> Result<bool> {
        for i in self.alive() {
            if !self.is_reflex(i) {
                continue;
            }
            let p = self.corners[i].at(height);
            let (before, after) = (self.corners[i].before, self.corners[i].after);
            let hit = self.alive().into_iter().find(|j| {
                let edge = self.corners[*j].after;
                let next = self.corners[*j].next;
                // Meeting the end of an edge is for shrinking edges to deal with.
                let clear = |k: usize| distance(self.corners[k].at(height), p) > NEAR;
                edge != before
                    && edge != after
                    && *j != i
                    && next != i
                    && self.edges[edge].gap(p, height).abs() <= NEAR
                    && self.reaches(*j, p, height)
                    && clear(*j)
                    && clear(next)
            });
            if let Some(j) = hit {
                self.split(i, j, height)?;
                return Ok(true);
            }
        }
        for i in self.alive().into_iter().filter(|i| self.is_reflex(*i)) {
            let c = self.corners[i];
            let p = c.at(height);
            let met = self.alive().into_iter().find(|k| {
                *k != i
                    && *k != c.previous
                    && *k != c.next
                    && distance(self.corners[*k].at(height), p) <= NEAR
            });
            if let Some(k) = met {
                self.swap(i, k, height)?;
                return Ok(true);
            }
        }
        for i in self.alive() {
            let next = self.corners[i].next;
            if next != i
                && distance(self.corners[i].at(height), self.corners[next].at(height)) <= NEAR
            {
                self.collapse(i, height)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Corner `i` has run into the edge after corner `j`.
    fn split(&mut self, i: usize, j: usize, height: f64) -> Result<()> {
        let at = (self.corners[i].at(height), height);
        self.retire(i, at);
        let (c, edge) = (self.corners[i], self.corners[j].after);
        let end = self.corners[j].next;
        self.link((c.before, edge), (c.previous, end), at)?;
        self.link((edge, c.after), (j, c.next), at)
    }

    /// Two corners that are not neighbours have met, so the outline parts
    /// there and each side joins up with the other.
    fn swap(&mut self, i: usize, k: usize, height: f64) -> Result<()> {
        let at = (self.corners[i].at(height), height);
        self.retire(i, at);
        self.retire(k, at);
        let (c, d) = (self.corners[i], self.corners[k]);
        self.link((c.before, d.after), (c.previous, d.next), at)?;
        // The first link may have used up the neighbours of the second.
        if self.corners[d.previous].alive && self.corners[c.next].alive {
            self.link((d.before, c.after), (d.previous, c.next), at)?;
        }
        Ok(())
    }

    /// The edge after corner `i` has shrunk to nothing.
    fn collapse(&mut self, i: usize, height: f64) -> Result<()> {
        let j = self.corners[i].next;
        let at = (self.corners[i].at(height), height);
        self.retire(i, at);
        self.retire(j, at);
        let (c, d) = (self.corners[i], self.corners[j]);
        if c.previous == j {
            return Ok(()); // the last two corners have met
        }
        if c.previous == d.next {
            // Three sides have come to a point, or two to a ridge.
            let last = c.previous;
            let end = (self.corners[last].at(height), height);
            self.retire(last, end);
            self.add_arc(c.before, d.after, at, end);
            return Ok(());
        }
        self.link((c.before, d.after), (c.previous, d.next), at)
    }

    /// Joins two edges at a new corner between two others.
    fn link(
        &mut self,
        (before, after): (usize, usize),
        (previous, next): (usize, usize),
        at: (Point2, f64),
    ) -> Result<()> {
        let finished = [previous, next]
            .into_iter()
            .find(|i| !self.corners[*i].alive);
        if let Some(i) = finished {
            // The ridge has come all the way round a courtyard.
            let end = (self.corners[i].at(at.1), at.1);
            self.add_arc(before, after, at, end);
            return Ok(());
        }
        if previous == next {
            // Only two edges are left, lying along each other: a ridge.
            let end = (self.corners[previous].at(at.1), at.1);
            self.retire(previous, end);
            self.add_arc(before, after, at, end);
            return Ok(());
        }
        let Some((origin, motion)) = self.meeting(before, after, at) else {
            return self.ridge((before, after), (previous, next), at);
        };
        self.corners.push(Corner {
            before,
            after,
            previous,
            next,
            origin,
            motion,
            born: at,
            alive: true,
        });
        let id = self.corners.len() - 1;
        self.corners[previous].next = id;
        self.corners[next].previous = id;
        Ok(())
    }

    /// Two edges facing each other have met. They share a ridge as far as the
    /// nearer of their far ends, where the outline carries on.
    fn ridge(
        &mut self,
        (before, after): (usize, usize),
        (previous, next): (usize, usize),
        at: (Point2, f64),
    ) -> Result<()> {
        let height = at.1;
        let (p, q) = (
            self.corners[previous].at(height),
            self.corners[next].at(height),
        );
        let facing = self.edges[before].along;
        let other = self.edges[after].along;
        if facing.0 * other.0 + facing.1 * other.1 > 0.0 {
            return too_complicated();
        }
        let (to_p, to_q) = (distance(at.0, p), distance(at.0, q));
        if (to_p - to_q).abs() <= NEAR {
            let end = (p, height);
            self.add_arc(before, after, at, end);
            self.retire(previous, end);
            self.retire(next, end);
            let (c, d) = (self.corners[previous], self.corners[next]);
            if c.previous == next || d.next == previous {
                return Ok(());
            }
            return self.link((c.before, d.after), (c.previous, d.next), end);
        }
        if to_p < to_q {
            let end = (p, height);
            self.add_arc(before, after, at, end);
            self.retire(previous, end);
            let c = self.corners[previous];
            self.link((c.before, after), (c.previous, next), end)
        } else {
            let end = (q, height);
            self.add_arc(before, after, at, end);
            self.retire(next, end);
            let d = self.corners[next];
            self.link((before, d.after), (previous, d.next), end)
        }
    }
}

/// The faces of a roof over some loops. `slopes` gives the angle of each edge
/// in radians, or `None` for a gable.
pub(crate) fn roof_faces(loops: &[Loop], slopes: &[Vec<Option<f64>>]) -> Result<Vec<RoofFace>> {
    let mut front = Wavefront {
        edges: vec![],
        corners: vec![],
        arcs: vec![],
    };
    let mut outlines: Vec<Line2> = vec![];
    for (i, points) in loops.iter().enumerate() {
        // The building is kept on the left: anticlockwise, or clockwise round a hole.
        let mut lines: Vec<(Line2, Option<f64>)> =
            edges(points).zip(slopes[i].iter().copied()).collect();
        if (signed_area(points) > 0.0) == is_hole(loops, i) {
            lines.reverse();
            for (line, _) in &mut lines {
                *line = Line2::new(line.end, line.start);
            }
        }
        let first = front.edges.len();
        let count = lines.len();
        for (line, slope) in &lines {
            let length = line.length();
            front.edges.push(Edge {
                at: line.start,
                along: (
                    (line.end.x - line.start.x) / length,
                    (line.end.y - line.start.y) / length,
                ),
                speed: slope.map_or(0.0, |angle| 1.0 / angle.tan()),
            });
            front.arcs.push(vec![]);
            outlines.push(*line);
        }
        for (k, (line, _)) in lines.iter().enumerate() {
            let (before, after) = (first + (k + count - 1) % count, first + k);
            let born = (line.start, 0.0);
            let Some((origin, motion)) = front.meeting(before, after, born) else {
                return Err(Error::InvalidValue(
                    "edges in line with each other need the same slope".into(),
                ));
            };
            front.corners.push(Corner {
                before,
                after,
                previous: before,
                next: first + (k + 1) % count,
                origin,
                motion,
                born,
                alive: true,
            });
        }
    }
    if front.edges.iter().all(|e| e.speed == 0.0) {
        return Err(Error::InvalidValue("no edge of the roof slopes".into()));
    }

    let mut height = 0.0;
    let mut steps = 0;
    let limit = front.edges.len() * front.edges.len() * 4 + 100;
    while !front.alive().is_empty() {
        let Some(next) = front.next_event(height) else {
            return too_complicated();
        };
        height = next;
        let mut changed = false;
        while front.change(height)? {
            changed = true;
            steps += 1;
            if steps > limit {
                return too_complicated();
            }
        }
        if !changed {
            return too_complicated();
        }
    }

    let mut faces = vec![];
    for (i, line) in outlines.iter().enumerate() {
        let edge = front.edges[i];
        if edge.speed == 0.0 {
            continue; // a gable is upright, and belongs to the wall below
        }
        let Some(corners) = trace(*line, &front.arcs[i]) else {
            return too_complicated();
        };
        faces.push(RoofFace {
            leans: vec![],
            edge: Line2::new(corners[0].0, corners[1].0),
            corners,
            pitch: 1.0 / edge.speed,
            base: 0.0,
        });
    }
    // The faces must cover the footprint exactly, or something went wrong.
    let footprint: f64 = (0..loops.len())
        .map(|i| {
            let area = signed_area(&loops[i]).abs();
            if is_hole(loops, i) { -area } else { area }
        })
        .sum();
    let covered: f64 = faces.iter().map(|f| signed_area(&f.outline()).abs()).sum();
    if (covered - footprint).abs() > footprint * 1e-4 + 1.0 {
        return too_complicated();
    }
    Ok(faces)
}

/// Follows arcs from the end of an eaves line back round to its start.
fn trace(eaves: Line2, arcs: &[[(Point2, f64); 2]]) -> Option<Vec<(Point2, f64)>> {
    let same = |a: (Point2, f64), b: (Point2, f64)| {
        distance(a.0, b.0) <= NEAR * 4.0 && (a.1 - b.1).abs() <= 1.0
    };
    let start = (eaves.start, 0.0);
    let mut corners = vec![start, (eaves.end, 0.0)];
    let mut left = arcs.to_vec();
    loop {
        let here = *corners.last()?;
        let i = left
            .iter()
            .position(|arc| same(arc[0], here) || same(arc[1], here))?;
        let arc = left.swap_remove(i);
        let there = if same(arc[0], here) { arc[1] } else { arc[0] };
        if same(there, start) {
            return Some(corners);
        }
        corners.push(there);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D45: Option<f64> = Some(std::f64::consts::FRAC_PI_4);

    fn points(list: &[(f64, f64)]) -> Loop {
        list.iter().map(|&(x, y)| Point2::new(x, y)).collect()
    }

    /// Highest point, and the number of faces, checking each face is flat.
    fn solve(loops: &[Loop], slopes: &[Vec<Option<f64>>]) -> Result<(f64, usize)> {
        let faces = roof_faces(loops, slopes)?;
        for face in &faces {
            let (a, b) = (face.corners[0].0, face.corners[1].0);
            let length = distance(a, b);
            for (p, z) in &face.corners {
                let inwards = ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) / length;
                assert!((inwards.abs() * face.pitch - z).abs() < 0.5, "{face:?}");
            }
        }
        let heights = faces.iter().flat_map(|f| f.corners.iter().map(|c| c.1));
        Ok((heights.fold(0.0, f64::max), faces.len()))
    }

    #[track_caller]
    fn check(loops: &[Loop], slopes: &[Vec<Option<f64>>], height: f64, faces: usize) {
        let (top, count) = solve(loops, slopes).unwrap();
        assert!((top - height).abs() < 0.5, "height {top}");
        assert_eq!(count, faces);
    }

    fn hipped(list: &[(f64, f64)]) -> (Vec<Loop>, Vec<Vec<Option<f64>>>) {
        (vec![points(list)], vec![vec![D45; list.len()]])
    }

    const BOX: [(f64, f64); 4] = [(0.0, 0.0), (10e3, 0.0), (10e3, 6e3), (0.0, 6e3)];

    #[test]
    fn hips_gables_and_lean_tos() {
        let outline = [points(&BOX)];
        check(&outline, &[vec![D45; 4]], 3000.0, 4);
        check(&outline, &[vec![D45, None, D45, None]], 3000.0, 2);
        check(&outline, &[vec![D45, None, D45, D45]], 3000.0, 3);
        check(&outline, &[vec![D45, None, None, None]], 6000.0, 1);
        check(&outline, &[vec![None, D45, None, D45]], 5000.0, 2);
        // A pyramid, where everything meets at once.
        let square = [(0.0, 0.0), (6e3, 0.0), (6e3, 6e3), (0.0, 6e3)];
        check(&[points(&square)], &[vec![D45; 4]], 3000.0, 4);
    }

    #[test]
    fn unequal_slopes_move_the_ridge() {
        let steep = Some(2f64.atan());
        let slopes = [vec![D45, None, steep, None]];
        // Up 1 in 1 for 4 m from one side, and 2 in 1 for 2 m from the other.
        check(&[points(&BOX)], &slopes, 4000.0, 2);
    }

    #[test]
    fn concave_footprints_have_valleys() {
        let l = [
            (0.0, 0.0),
            (12e3, 0.0),
            (12e3, 5e3),
            (6e3, 5e3),
            (6e3, 11e3),
            (0.0, 11e3),
        ];
        let (loops, slopes) = hipped(&l);
        check(&loops, &slopes, 3000.0, 6);
        let t = [
            (0.0, 0.0),
            (12e3, 0.0),
            (12e3, 5e3),
            (8e3, 5e3),
            (8e3, 11e3),
            (4e3, 11e3),
            (4e3, 5e3),
            (0.0, 5e3),
        ];
        let (loops, slopes) = hipped(&t);
        check(&loops, &slopes, 2500.0, 8);
        let u = [
            (0.0, 0.0),
            (14e3, 0.0),
            (14e3, 10e3),
            (10e3, 10e3),
            (10e3, 4e3),
            (4e3, 4e3),
            (4e3, 10e3),
            (0.0, 10e3),
        ];
        let (loops, slopes) = hipped(&u);
        check(&loops, &slopes, 2000.0, 8);
        // Gables on both ends of an L.
        let ends = [D45, None, D45, D45, None, D45];
        let loops = [points(&l)];
        assert!(solve(&loops, &[ends.to_vec()]).is_ok());
    }

    #[test]
    fn courtyards_slope_both_ways() {
        let outer = points(&[(0.0, 0.0), (16e3, 0.0), (16e3, 16e3), (0.0, 16e3)]);
        let inner = points(&[(5e3, 5e3), (11e3, 5e3), (11e3, 11e3), (5e3, 11e3)]);
        check(&[outer, inner], &[vec![D45; 4], vec![D45; 4]], 2500.0, 8);
    }

    #[test]
    fn direction_and_position_do_not_matter() {
        let l = [
            (0.0, 0.0),
            (12e3, 0.0),
            (12e3, 5e3),
            (6e3, 5e3),
            (6e3, 11e3),
            (0.0, 11e3),
        ];
        for turn in 0..24 {
            let angle = f64::from(turn) * 0.27;
            let (sin, cos) = angle.sin_cos();
            let mut moved: Loop = l
                .iter()
                .map(|(x, y)| Point2::new(4e6 + x * cos - y * sin, -7e6 + x * sin + y * cos))
                .collect();
            if turn % 2 == 0 {
                moved.reverse();
            }
            check(&[moved], &[vec![D45; 6]], 3000.0, 6);
        }
    }

    #[test]
    fn irregular_footprints() {
        // Convex and concave shapes with no parallels, found by a fixed sequence.
        let mut seed = 12345u64;
        let mut random = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let (mut solved, mut total) = (0, 0);
        for _ in 0..300 {
            let count = 3 + (random() * 8.0) as usize;
            let outline: Loop = (0..count)
                .map(|i| {
                    let angle = (i as f64 + random() * 0.8) / count as f64 * std::f64::consts::TAU;
                    let reach = 3000.0 + random() * 6000.0;
                    Point2::new(angle.cos() * reach, angle.sin() * reach)
                })
                .collect();
            let slopes = (0..count).map(|_| Some(0.3 + random() * 0.7)).collect();
            if crate::slab::check_loops(std::slice::from_ref(&outline)).is_err() {
                continue;
            }
            total += 1;
            // Any answer given must be right. Not having one must be rare.
            solved += usize::from(solve(&[outline], &[slopes]).is_ok());
        }
        assert!(total > 200, "{total}");
        assert!(solved * 100 >= total * 95, "{solved} of {total}");
    }

    #[test]
    fn impossible_slopes_are_explained() {
        assert!(solve(&[points(&BOX)], &[vec![None; 4]]).is_err());
        let split = [(0.0, 0.0), (5e3, 0.0), (10e3, 0.0), (10e3, 6e3), (0.0, 6e3)];
        let mut slopes = vec![D45; 5];
        assert!(solve(&[points(&split)], &[slopes.clone()]).is_ok());
        slopes[0] = None;
        assert!(solve(&[points(&split)], &[slopes]).is_err());
    }
}
