//! Straight edges as they are seen on elevations and sections, whichever way
//! they run, and the curves that rows of them stand for. Angles, radii, places
//! and slopes there are about these, and say what is true of them now.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use serde::{Deserialize, Serialize};

use crate::drafting::{arc, away, in_survey, placed_at, said, steepness};
use crate::model::Shape;
use crate::upright_cut::cut_of;
use crate::{
    BuildingModel, Category, CurveSays, CutFace, Document, Drawn, ElementId, Error, Line2, Plane,
    Point2, Result, SectionStep, Side, Sight, SpotSays, WallPiece,
};

/// Which of the edges of something is meant. Nothing has a number for each, so
/// it is the one most like this.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SideEdge {
    pub element: ElementId,
    /// The way it ran, in radians anticlockwise from level, up to a quarter
    /// turn each way.
    pub way: f64,
    /// Where its middle was, as shares of how wide and how high all of the
    /// edges reach.
    pub at: [f64; 2],
}

impl SideEdge {
    pub(crate) fn check(&self) -> Result<()> {
        match self.way.is_finite() && self.at.iter().all(|v| v.is_finite()) {
            true => Ok(()),
            false => Err(Error::InvalidValue("that is no edge".into())),
        }
    }
}

/// An edge where it is seen, from its left to its right, or from its foot up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeenEdge {
    pub line: Line2,
    /// How far into the view each of its ends is, if it is at some place
    /// rather than going on for ever.
    pub depths: Option<[f64; 2]>,
}

/// Part of a circle, or all of one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeenCurve {
    pub centre: Point2,
    pub radius: f64,
    /// Where it starts, and how far it goes round from there.
    pub from: f64,
    pub sweep: f64,
}

/// Closer than this, in millimetres, is the same place.
const SAME: f64 = 0.05;
/// How far lines that go on for ever are drawn each way.
const FAR: f64 = 1.0e6;
/// Edges that turn by more than this are the corners of something, not a curve.
const MOST_TURN: f64 = 0.6;
/// As many edges as this in a row are a curve.
const FEWEST: usize = 3;

fn is_near(a: Point2, b: Point2) -> bool {
    away(a, b) < SAME
}

/// How far apart two directions are that can each be taken either way.
fn apart(a: f64, b: f64) -> f64 {
    let by = (a - b).rem_euclid(PI);
    by.min(PI - by)
}

impl SeenEdge {
    fn new(a: (Point2, f64), b: (Point2, f64)) -> Self {
        let is_turned = match (a.0.x - b.0.x).abs() < SAME {
            true => a.0.y > b.0.y,
            false => a.0.x > b.0.x,
        };
        let [a, b] = if is_turned { [b, a] } else { [a, b] };
        Self {
            line: Line2::new(a.0, b.0),
            depths: Some([a.1, b.1]),
        }
    }

    /// One that goes on for ever, through a place.
    fn endless(at: Point2, way: f64) -> Self {
        let (sin, cos) = way.sin_cos();
        let end = |by: f64| Point2::new(at.x + cos * by, at.y + sin * by);
        Self {
            line: Line2::new(end(-FAR), end(FAR)),
            depths: None,
        }
    }

    /// The way that it runs, up to a quarter turn each way from level.
    pub fn way(&self) -> f64 {
        let (a, b) = (self.line.start, self.line.end);
        if self.is_upright() {
            return FRAC_PI_2;
        }
        ((b.y - a.y) / (b.x - a.x)).atan()
    }

    pub fn is_upright(&self) -> bool {
        (self.line.end.x - self.line.start.x).abs() < SAME
    }

    pub fn is_level(&self) -> bool {
        (self.line.end.y - self.line.start.y).abs() < SAME
    }

    /// 0 if level, 1 if upright, and 2 and 3 for those that rise to each side.
    fn kind(&self) -> u8 {
        match () {
            () if self.is_level() => 0,
            () if self.is_upright() => 1,
            () if self.line.end.y > self.line.start.y => 2,
            () => 3,
        }
    }

    /// How much of the way along it a place is.
    pub fn share(&self, at: Point2) -> f64 {
        let length = self.line.length();
        (self.line.distance_along(at) / length).clamp(0.0, 1.0)
    }

    pub fn place(&self, share: f64) -> Point2 {
        self.line.at(self.line.length() * share)
    }

    /// How far from it a place is.
    pub fn gap(&self, at: Point2) -> f64 {
        away(self.line.nearest(at), at)
    }

    fn depth(&self) -> f64 {
        self.depths.map_or(0.0, |[a, b]| a.min(b))
    }

    /// What is left of it past some depth.
    fn behind(self, least: f64) -> Option<Self> {
        let Some([a, b]) = self.depths else {
            return Some(self);
        };
        let (over, under) = (a >= least - SAME, b >= least - SAME);
        match (over, under) {
            (true, true) => Some(self),
            (false, false) => None,
            _ => {
                let cut = self.place((least - a) / (b - a));
                let kept = if over {
                    Self::new((self.line.start, a), (cut, least))
                } else {
                    Self::new((cut, least), (self.line.end, b))
                };
                (kept.line.length() > SAME).then_some(kept)
            }
        }
    }
}

/// Makes one edge of those that go on where another stops, and leaves out
/// those that are behind others just like them.
fn tidied(edges: Vec<SeenEdge>) -> Vec<SeenEdge> {
    type Key = [i64; 3];
    let round = |v: f64| (v / SAME).round() as i64;
    let key = |p: Point2, depth: f64| [round(p.x), round(p.y), round(depth)];
    let ends = |e: &SeenEdge| {
        let [a, b] = e.depths.unwrap_or_default();
        [key(e.line.start, a), key(e.line.end, b)]
    };
    let mut seen = BTreeSet::new();
    let mut edges = edges;
    edges.retain(|e| e.line.length() > SAME && seen.insert(ends(e)));
    let mut starts: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, edge) in edges.iter().enumerate() {
        starts.entry(ends(edge)[0]).or_default().push(i);
    }
    let goes_on = |a: &SeenEdge, b: &SeenEdge| {
        let slope = |e: &SeenEdge| {
            let [from, to] = e.depths.unwrap_or_default();
            (to - from) / e.line.length()
        };
        apart(a.way(), b.way()) < 1e-5 && (slope(a) - slope(b)).abs() < 1e-5
    };
    let next: Vec<Option<usize>> = edges
        .iter()
        .map(|e| {
            let after = starts.get(&ends(e)[1])?;
            after.iter().copied().find(|j| goes_on(e, &edges[*j]))
        })
        .collect();
    let follows: BTreeSet<usize> = next.iter().flatten().copied().collect();
    let firsts = (0..edges.len()).filter(|i| !follows.contains(i));
    let mut joined: Vec<_> = firsts
        .map(|i| {
            let mut last = i;
            while let Some(after) = next[last] {
                last = after;
            }
            let (first, last) = (edges[i], edges[last]);
            let [a, _] = first.depths.unwrap_or_default();
            let [_, b] = last.depths.unwrap_or_default();
            SeenEdge {
                line: Line2::new(first.line.start, last.line.end),
                depths: Some([a, b]),
            }
        })
        .collect();
    joined.sort_by(|a, b| a.depth().total_cmp(&b.depth()));
    let mut flat = BTreeSet::new();
    joined.retain(|e| flat.insert([key(e.line.start, 0.0), key(e.line.end, 0.0)]));
    joined
}

/// What a view sees: the plane it is drawn on, and the parts of it that cut.
struct Seen<'a> {
    plane: Plane,
    steps: &'a [SectionStep],
    sight: Sight,
}

impl Seen<'_> {
    fn at(&self, (p, z): (Point2, f64)) -> (Point2, f64) {
        (Point2::new(self.plane.across(p), z), self.plane.beyond(p))
    }

    fn edge(&self, a: (Point2, f64), b: (Point2, f64)) -> SeenEdge {
        SeenEdge::new(self.at(a), self.at(b))
    }

    /// The part of an edge that is not in front of where a section cuts.
    fn behind(&self, edge: SeenEdge) -> Option<SeenEdge> {
        let middle = edge.place(0.5).x;
        let within = |s: &&SectionStep| middle >= s.from - SAME && middle <= s.to + SAME;
        match self.steps.iter().find(within) {
            Some(step) => edge.behind(step.beyond),
            // Past the end of a section nothing is seen.
            None if !self.steps.is_empty() => None,
            None => Some(edge),
        }
    }
}

/// The edges round a solid, from the corners of its bottom and of its top.
fn round(low: &[(Point2, f64)], high: &[(Point2, f64)], uprights: bool) -> Vec<[(Point2, f64); 2]> {
    let count = low.len().min(high.len());
    let sides = (0..count).flat_map(|i| {
        let next = (i + 1) % count;
        let up = uprights.then_some([low[i], high[i]]);
        [[low[i], low[next]], [high[i], high[next]]]
            .into_iter()
            .chain(up)
    });
    sides.collect()
}

/// The edges of a part of a wall, on both of its faces.
fn piece_edges(piece: &WallPiece) -> Vec<[(Point2, f64); 2]> {
    let highest = piece.top[0].max(piece.top[1]);
    let lowest = piece.foot[0].min(piece.foot[1]);
    let faces = [
        [piece.near.first(), piece.far.first()],
        [piece.near.last(), piece.far.last()],
    ];
    let faces = faces.into_iter().filter_map(|[a, b]| Some([*a?, *b?]));
    let lines = faces.flat_map(|[a, b]| {
        piece.solid.iter().flat_map(move |(low, high)| {
            let top = match *high >= highest - 1e-6 {
                true => piece.top,
                false => [*high; 2],
            };
            let foot = match *low <= lowest + 1e-6 {
                true => piece.foot,
                false => [*low; 2],
            };
            [top, foot].map(|[p, q]| [(a, p), (b, q)])
        })
    });
    lines.collect()
}

impl BuildingModel {
    /// The edges of something built, as a view sees them.
    fn edges_seen(&self, id: ElementId, seen: &Seen<'_>, cut: &[CutFace]) -> Vec<SeenEdge> {
        let mut solid: Vec<[(Point2, f64); 2]> = vec![];
        if let Some(wall) = self.walls().get(&id) {
            solid.extend(wall.pieces().iter().flat_map(piece_edges));
            let length = wall.geometry.location_line.length();
            for along in [0.0, length] {
                let (low, high) = (wall.foot_at(along), wall.top_at(along));
                let outline = wall.across(along);
                solid.extend(outline.map(|p| [(p, low), (p, high)]));
            }
        }
        let holes = self.walls().values().flat_map(|w| {
            let own = w.openings().iter().filter(|o| o.id == id);
            own.map(move |o| (w, o))
        });
        for (wall, hole) in holes {
            let [from, to] = [hole.from, hole.to].map(|x| wall.across(x));
            for (a, b) in from.into_iter().zip(to) {
                let corner = |p, z| (p, z);
                let around = [
                    corner(a, hole.bottom),
                    corner(b, hole.bottom),
                    corner(b, hole.top),
                    corner(a, hole.top),
                ];
                solid.extend((0..4).map(|i| [around[i], around[(i + 1) % 4]]));
            }
        }
        if let Some(slab) = self.slabs().get(&id) {
            for face in &slab.faces {
                let raised = |up: f64| {
                    let corners = face.corners_up(up).into_iter();
                    let corners = corners.map(|(p, z)| (p, slab.bottom + z + up));
                    corners.collect::<Vec<_>>()
                };
                solid.extend(round(&raised(0.0), &raised(slab.thickness), true));
            }
            if slab.faces.is_empty() {
                for outline in &slab.loops {
                    let at = |z: f64| outline.iter().map(|p| (*p, z)).collect::<Vec<_>>();
                    solid.extend(round(&at(slab.bottom), &at(slab.top), true));
                }
            }
        }
        // The ground is too rough to have edges, other than where it is cut.
        let component = self.components().get(&id);
        let component = component.filter(|c| c.category != Category::Topography);
        for part in component.iter().flat_map(|c| c.parts_at(seen.sight)) {
            if part.is_bare {
                continue;
            }
            let low = part
                .outline
                .iter()
                .map(|p| (*p, part.low + part.rise_at(*p)));
            let high = part.top_outline().iter().zip(&part.outline);
            let high = high.map(|(p, under)| (*p, part.high + part.rise_at(*under)));
            let (low, high): (Vec<_>, Vec<_>) = (low.collect(), high.collect());
            solid.extend(round(&low, &high, !part.is_round));
        }
        for stroke in component.iter().flat_map(|c| &c.strokes) {
            solid.push(*stroke);
        }
        let solid = solid.into_iter();
        let solid = solid.filter_map(|[a, b]| seen.behind(seen.edge(a, b)));
        let cut = cut.iter().filter(|f| f.id == id).flat_map(|f| {
            let corner = |i: usize| {
                let (x, z) = f.outline[i % f.outline.len()];
                (Point2::new(x, z), f.beyond)
            };
            (0..f.outline.len()).map(move |i| SeenEdge::new(corner(i), corner(i + 1)))
        });
        tidied(solid.chain(cut).collect())
    }
}

/// The lowest and the highest, to the left and to the right, of some edges.
fn reach(edges: &[SeenEdge]) -> [Point2; 2] {
    let ends = edges.iter().flat_map(|e| [e.line.start, e.line.end]);
    let empty = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let [a, b, c, d] = ends.fold(empty, |[a, b, c, d], p| {
        [a.min(p.x), b.min(p.y), c.max(p.x), d.max(p.y)]
    });
    [Point2::new(a, b), Point2::new(c, d)]
}

fn shares(at: Point2, [low, high]: [Point2; 2]) -> [f64; 2] {
    let share = |v: f64, a: f64, b: f64| match b - a > SAME {
        true => (v - a) / (b - a),
        false => 0.5,
    };
    [share(at.x, low.x, high.x), share(at.y, low.y, high.y)]
}

/// The edges of one thing on a view.
#[derive(Debug, Clone)]
pub struct SeenEdges {
    pub element: ElementId,
    pub all: Vec<SeenEdge>,
}

impl SeenEdges {
    /// What to remember one of them by.
    pub fn named(&self, edge: &SeenEdge) -> SideEdge {
        SideEdge {
            element: self.element,
            way: edge.way(),
            at: match edge.depths {
                Some(_) => shares(edge.place(0.5), reach(&self.all)),
                None => [0.5; 2],
            },
        }
    }

    /// The one that is remembered: of those that run the same way, or else as
    /// near to it as any do, the one nearest to where it was.
    fn find(&self, was: &SideEdge) -> Option<usize> {
        let reach = reach(&self.all);
        let kind = match was.way {
            way if way.abs() < 1e-6 => 0,
            way if FRAC_PI_2 - way.abs() < 1e-6 => 1,
            way if way > 0.0 => 2,
            _ => 3,
        };
        let score = |e: &SeenEdge| {
            let [x, y] = shares(e.place(0.5), reach);
            let gap = (x - was.at[0]).hypot(y - was.at[1]);
            // By the degree, as those that run alike are hardly ever the same.
            let turn = apart(e.way(), was.way).to_degrees().round();
            (e.kind() != kind, turn, gap)
        };
        let scored = self.all.iter().enumerate().map(|(i, e)| (i, score(e)));
        let best = scored.min_by(|(_, a), (_, b)| {
            let order = a.0.cmp(&b.0).then(a.1.total_cmp(&b.1));
            order.then(a.2.total_cmp(&b.2))
        });
        best.map(|(i, _)| i)
    }

    /// The curve that one of its edges is a part of.
    pub fn curve(&self, edge: &SeenEdge) -> Option<SeenCurve> {
        let start = edge.line;
        // On from an end of it for as long as each turns a little the same way.
        let follow = |from: Point2, mut at: Point2| {
            let mut points = vec![from, at];
            let mut left: Vec<_> = self.all.iter().map(|e| e.line).collect();
            left.retain(|l| *l != start);
            let mut turns: Option<f64> = None;
            loop {
                let before = points[points.len() - 2];
                let heading = (at.y - before.y).atan2(at.x - before.x);
                let next = left.iter().enumerate().filter_map(|(i, l)| {
                    let to = match () {
                        () if is_near(l.start, at) => l.end,
                        () if is_near(l.end, at) => l.start,
                        () => return None,
                    };
                    let turn = (to.y - at.y).atan2(to.x - at.x) - heading;
                    let turn = (turn + PI).rem_euclid(TAU) - PI;
                    let is_alike = turns.is_none_or(|t| t.signum() == turn.signum());
                    (turn.abs() > 1e-4 && turn.abs() < MOST_TURN && is_alike)
                        .then_some((i, to, turn))
                });
                let gentlest = next.min_by(|a, b| a.2.abs().total_cmp(&b.2.abs()));
                let Some((i, to, turn)) = gentlest else {
                    break;
                };
                // All on one circle, or it is not that curve any more.
                if points.len() >= 3
                    && let Some((centre, radius)) = circle(&points)
                    && (away(centre, to) - radius).abs() > 0.5_f64.max(radius * 2e-4)
                {
                    break;
                }
                left.swap_remove(i);
                turns = Some(turn);
                at = to;
                points.push(to);
                if is_near(to, points[0]) {
                    break;
                }
            }
            points
        };
        let ahead = follow(start.start, start.end);
        let is_closed =
            |points: &[Point2]| points.len() > 3 && is_near(points[0], points[points.len() - 1]);
        let mut points = ahead;
        if !is_closed(&points) {
            let mut back = follow(start.end, start.start);
            back.reverse();
            // Each has the edge that it began with.
            back.truncate(back.len() - 2);
            let alone = points.clone();
            back.append(&mut points);
            points = match circle(&back) {
                Some((centre, radius))
                    if back.iter().all(|p| {
                        (away(centre, *p) - radius).abs() < 0.5_f64.max(radius * 2e-4)
                    }) =>
                {
                    back
                }
                _ => alone,
            };
        }
        if points.len() <= FEWEST {
            return None;
        }
        let (centre, radius) = circle(&points)?;
        let angle = |p: Point2| (p.y - centre.y).atan2(p.x - centre.x);
        let steps = points.windows(2).map(|w| {
            let by = angle(w[1]) - angle(w[0]);
            (by + PI).rem_euclid(TAU) - PI
        });
        let sweep: f64 = steps.sum();
        let from = if sweep < 0.0 {
            angle(points[points.len() - 1])
        } else {
            angle(points[0])
        };
        Some(SeenCurve {
            centre,
            radius,
            from,
            sweep: sweep.abs(),
        })
    }
}

/// The circle that points in order go round.
fn circle(points: &[Point2]) -> Option<(Point2, f64)> {
    let (first, last) = (points.first()?, points.last()?);
    // Going all the way round, a third and two thirds of it.
    let (b, c) = match is_near(*first, *last) {
        true => (points[points.len() / 3], points[points.len() * 2 / 3]),
        false => (points[points.len() / 2], *last),
    };
    Line2::through(*first, b, c).circle()
}

impl From<Line2> for SeenCurve {
    /// For an arc. A straight line is one with no radius.
    fn from(line: Line2) -> Self {
        let (centre, radius) = line.circle().unwrap_or((line.start, 0.0));
        let angle = |p: Point2| (p.y - centre.y).atan2(p.x - centre.x);
        let sweep = line.sweep();
        Self {
            centre,
            radius,
            from: angle(if sweep < 0.0 { line.end } else { line.start }),
            sweep: sweep.abs(),
        }
    }
}

impl SeenCurve {
    fn at(&self, turn: f64, out: f64) -> Point2 {
        let (sin, cos) = (self.from + turn).sin_cos();
        Point2::new(self.centre.x + cos * out, self.centre.y + sin * out)
    }

    /// What is measured of it, and what that has in front.
    pub fn length(&self, says: CurveSays) -> (&'static str, f64) {
        match says {
            CurveSays::Radius => ("R ", self.radius),
            CurveSays::Diameter => ("Ø ", self.radius * 2.0),
            CurveSays::Length => ("", self.radius * self.sweep),
        }
    }

    /// How far round it the place nearest to a point is.
    fn turn_to(&self, p: Point2) -> f64 {
        let way = (p.y - self.centre.y).atan2(p.x - self.centre.x);
        let turn = (way - self.from).rem_euclid(TAU);
        match turn <= self.sweep {
            true => turn,
            false if turn - self.sweep < TAU - turn => self.sweep,
            false => 0.0,
        }
    }

    /// The lines and the writing of a radius and the like, with the writing at
    /// a place. `paper` is how many millimetres each one on paper stands for.
    pub fn measured(&self, at: Point2, says: CurveSays, paper: f64) -> Drawn {
        let (before, length) = self.length(says);
        let text = format!("{before}{length:.0}");
        if says == CurveSays::Length {
            // Alongside it, as far out as it was put.
            let out = away(self.centre, at).max(paper * 3.0);
            let along = arc(self.centre, out, self.from, self.from + self.sweep);
            let past = paper * 2.0 * (out - self.radius).signum();
            let ends = [0.0, self.sweep].map(|turn| {
                let ends = [self.radius, out + past].map(|out| self.at(turn, out));
                (ends.to_vec(), false)
            });
            let label = self.at(self.sweep / 2.0, out + paper * 3.5);
            return Drawn {
                lines: [(along, false)].into_iter().chain(ends).collect(),
                label: Some((label, text)),
                ..Drawn::default()
            };
        }
        let turn = self.turn_to(at);
        let on = self.at(turn, self.radius);
        let from = match says {
            // Right across, from the other side.
            CurveSays::Diameter => self.at(turn, -self.radius),
            _ => self.centre,
        };
        let mut lines = vec![(vec![from, on], false)];
        // Short of the writing.
        let out = Line2::new(on, at);
        let short = out.length() - paper * 7.0;
        if short > 1.0 {
            lines.push((vec![on, out.at(short)], false));
        }
        Drawn {
            lines,
            label: Some((at, text)),
            ..Drawn::default()
        }
    }
}

/// The angle between two lines, in whichever of their corners a point is.
/// `None` if they run alike.
pub fn angle_between([a, b]: [Line2; 2], at: Point2, paper: f64) -> Option<Drawn> {
    let corner = a.crossing(b, at)?;
    let radius = away(corner, at).max(paper * 3.0);
    let angle = |(x, y): (f64, f64)| y.atan2(x).rem_euclid(TAU);
    let turned = |l: Line2| {
        let (x, y) = l.direction_at(0.0);
        [angle((x, y)), angle((-x, -y))]
    };
    let mut ways: Vec<_> = turned(a).into_iter().chain(turned(b)).collect();
    ways.sort_by(f64::total_cmp);
    let here = angle((at.x - corner.x, at.y - corner.y));
    let after = ways.iter().position(|w| *w > here).unwrap_or(0);
    let (mut from, to) = (ways[(after + 3) % 4], ways[after]);
    if from > to {
        from -= TAU;
    }
    let mut lines = vec![(arc(corner, radius, from, to), false)];
    for way in [from, to] {
        let end = arc(corner, radius + paper * 2.0, way, way)[0];
        // From the nearer end of whichever line goes that way.
        let reach = [a, b].into_iter().flat_map(|l| [l.start, l.end]);
        let on = |p: &Point2| {
            let off = angle((p.x - corner.x, p.y - corner.y)) - way;
            away(corner, *p) > 1.0 && off.sin().abs() < 1e-6 && off.cos() > 0.0
        };
        let far = reach.filter(on).map(|p| away(corner, p));
        let far = far.fold(0.0, f64::max);
        if far < radius {
            let start = arc(corner, far, way, way)[0];
            lines.push((vec![start, end], false));
        }
    }
    let label = arc(corner, radius + paper * 7.0, (from + to) / 2.0, to)[0];
    let text = format!("{:.1}°", (to - from).to_degrees());
    Some(Drawn {
        lines,
        label: Some((label, text.replace(".0°", "°"))),
        ..Drawn::default()
    })
}

/// How far from an edge the arrow or triangle of a new slope is, on paper.
const OFF_EDGE: f64 = 3.0;

impl SeenEdge {
    /// Where the arrow of a slope goes, over a place on the edge.
    pub fn over(&self, to: Point2, paper: f64) -> Point2 {
        let (x, y) = self.line.direction_at(0.0);
        let by = OFF_EDGE * paper;
        Point2::new(to.x - y * by, to.y + x * by)
    }

    /// What is written about a place on it, with the writing at another, on a
    /// view that is drawn on some plane. `None` if that cannot be said of such an edge.
    pub fn told(
        &self,
        (to, at): (Point2, Point2),
        says: SpotSays,
        (plane, survey): (&Plane, &crate::Survey),
        paper: f64,
    ) -> Option<Drawn> {
        let place = || {
            let [a, b] = self.depths?;
            let share = self.share(to);
            Some(plane.point(to.x, a + (b - a) * share))
        };
        match says {
            SpotSays::Height => Some(crate::drafting::flagged((at, to), said(to.y), paper, true)),
            SpotSays::SurveyHeight => {
                let says = in_survey(survey.height(to.y));
                Some(crate::drafting::flagged((at, to), says, paper, true))
            }
            SpotSays::Coordinates | SpotSays::Survey => {
                let place = place()?;
                let says = placed_at(match says {
                    SpotSays::Survey => survey.of(place),
                    _ => place,
                });
                Some(crate::drafting::flagged((at, to), says, paper, false))
            }
            SpotSays::Slope | SpotSays::Triangle if self.is_upright() => None,
            SpotSays::Slope => Some(self.arrow(at, paper)),
            SpotSays::Triangle => Some(self.triangle(at, paper)),
        }
    }

    fn arrow(&self, at: Point2, paper: f64) -> Drawn {
        let (x, y) = self.line.direction_at(0.0);
        let over = |by: f64| Point2::new(at.x - y * by * paper, at.y + x * by * paper);
        if self.is_level() {
            return Drawn {
                label: Some((over(0.5), "Level".into())),
                ..Drawn::default()
            };
        }
        let text = steepness((y / x).abs());
        // Down the slope.
        let down = -y.signum();
        let place = |along: f64, up: f64| {
            let along = along * down;
            Point2::new(
                at.x + (x * along - y * up) * paper,
                at.y + (y * along + x * up) * paper,
            )
        };
        // Clear of it however long that is, as it is level and that is not.
        let wide = text.chars().count() as f64 * 0.75;
        Drawn {
            lines: vec![
                (vec![place(-6.0, 0.0), place(6.0, 0.0)], false),
                (
                    vec![place(3.5, 1.0), place(6.0, 0.0), place(3.5, -1.0)],
                    false,
                ),
            ],
            label: Some((over(2.5 + wide * y.abs()), text)),
            ..Drawn::default()
        }
    }

    /// With how far it rises for every hundred along.
    fn triangle(&self, at: Point2, paper: f64) -> Drawn {
        if self.is_level() {
            return self.arrow(at, paper);
        }
        let (x, y) = self.line.direction_at(0.0);
        let end = |by: f64| Point2::new(at.x + x * by * paper, at.y + y * by * paper);
        let (left, right) = (end(-6.0), end(6.0));
        let (low, high) = if y > 0.0 {
            (left, right)
        } else {
            (right, left)
        };
        let corner = Point2::new(low.x, high.y);
        let rise = format!("{:.0}", (y / x).abs() * 100.0);
        let wide = rise.chars().count() as f64 * 0.9 + 1.0;
        let out = if low.x < high.x { -wide } else { wide };
        Drawn {
            lines: vec![(vec![low, corner, high, low], false)],
            numbers: vec![
                (
                    Point2::new((low.x + high.x) / 2.0, corner.y + paper * 2.0),
                    "100".into(),
                ),
                (
                    Point2::new(corner.x + out * paper, (low.y + high.y) / 2.0),
                    rise,
                ),
            ],
            ..Drawn::default()
        }
    }
}

/// The edges of the things that are written about on one view.
#[derive(Debug, Default)]
pub(crate) struct EdgesOn {
    pub plane: Option<Plane>,
    all: BTreeMap<ElementId, SeenEdges>,
}

impl EdgesOn {
    pub fn edge(&self, was: &SideEdge) -> Option<SeenEdge> {
        let of = self.all.get(&was.element)?;
        of.find(was).map(|i| of.all[i])
    }

    pub fn curve(&self, was: &SideEdge) -> Option<SeenCurve> {
        let of = self.all.get(&was.element)?;
        of.curve(&of.all[of.find(was)?])
    }
}

impl Document {
    /// What an elevation or a section is drawn on.
    pub fn side_plane(&self, side: Side) -> Option<Plane> {
        match side {
            Side::Facing(facing) => Some(Plane::facing(facing)),
            Side::Section(id) if self.is_drafting_view(id) => None,
            Side::Section(id) => Some(Plane::section(self.section_cut(id).ok()?.0)),
            Side::Model(_) | Side::Sheet(_) => None,
        }
    }

    /// The edges of some things on an upright view, of which those that go on
    /// for ever are drawn each way from `near`.
    pub fn side_edges(
        &self,
        side: Side,
        ids: &[ElementId],
        near: Point2,
        model: &BuildingModel,
    ) -> Vec<SeenEdges> {
        let Some(plane) = self.side_plane(side) else {
            return vec![];
        };
        let steps = match self.whole_side(side) {
            Side::Section(id) => self.section_steps(id).unwrap_or_default(),
            _ => vec![],
        };
        let sight = Sight::along(self.upright(Some(side)).detail_level(), plane.forward());
        let seen = Seen {
            plane,
            steps: &steps,
            sight,
        };
        let cut = match steps.is_empty() {
            true => vec![],
            false => cut_of(model, &plane, &steps, sight, ids),
        };
        let found = ids.iter().map(|id| SeenEdges {
            element: *id,
            all: match self.datum_edge(*id, &plane, near) {
                Some(edge) => vec![edge],
                None => model.edges_seen(*id, &seen, &cut),
            },
        });
        found.filter(|f| !f.all.is_empty()).collect()
    }

    /// A level, a grid or a reference plane that is seen edge on.
    fn datum_edge(&self, id: ElementId, plane: &Plane, near: Point2) -> Option<SeenEdge> {
        let (fx, fy) = plane.forward();
        let end_on = |line: Line2| {
            let (x, y) = line.direction_at(0.0);
            let is_seen = !line.is_arc() && (x * fy - y * fx).abs() < 1e-4;
            let at = Point2::new(plane.across(line.start), near.y);
            is_seen.then(|| SeenEdge::endless(at, FRAC_PI_2))
        };
        match &self.instance(id).ok()?.shape {
            Shape::Level(_) => {
                let z = self.elevation(id).ok()?;
                Some(SeenEdge::endless(Point2::new(near.x, z), 0.0))
            }
            Shape::Grid(grid) => end_on(grid.straight()?),
            Shape::Plane(of) => match of.heights {
                None => end_on(of.line),
                Some([a, b]) if a == b => Some(SeenEdge::endless(Point2::new(near.x, a), 0.0)),
                Some([a, b]) => {
                    let (x, y) = of.line.direction_at(0.0);
                    if (x * fx + y * fy).abs() > 1e-4 {
                        return None;
                    }
                    let [from, to] = [of.line.start, of.line.end].map(|p| plane.across(p));
                    let way = ((b - a) / (to - from)).atan();
                    Some(SeenEdge::endless(Point2::new(from, a), way))
                }
            },
            _ => None,
        }
    }

    /// Whether it is a level, a grid or a reference plane.
    pub(crate) fn is_datum(&self, id: ElementId) -> bool {
        let shape = self.instance(id).map(|i| &i.shape);
        matches!(
            shape,
            Ok(Shape::Level(_) | Shape::Grid(_) | Shape::Plane(_))
        )
    }

    /// The edges among some things that are near a place on an upright view,
    /// the nearest first, and of those that are as near the one in front.
    pub fn edges_near(
        &self,
        side: Side,
        ids: &[ElementId],
        (at, reach): (Point2, f64),
        model: &BuildingModel,
    ) -> Vec<NearEdge> {
        let all = self.side_edges(side, ids, at, model);
        let near = all.iter().flat_map(|of| {
            let near = of.all.iter().filter(|e| e.gap(at) <= reach);
            near.map(|e| NearEdge {
                of: of.named(e),
                seen: *e,
                curve: of.curve(e),
            })
        });
        let mut near: Vec<_> = near.collect();
        near.sort_by(|a, b| {
            // What is built rather than a level or a grid that is there too.
            let order = |e: &NearEdge| (e.seen.gap(at).round(), e.seen.depths.is_none());
            let (p, q) = (order(a), order(b));
            let first = p.0.total_cmp(&q.0).then(p.1.cmp(&q.1));
            first.then(a.seen.depth().total_cmp(&b.seen.depth()))
        });
        near
    }

    /// All that is needed to draw what is written about edges.
    pub(crate) fn edges_on(
        &self,
        side: Side,
        ids: &BTreeSet<ElementId>,
        model: &BuildingModel,
    ) -> EdgesOn {
        if ids.is_empty() {
            return EdgesOn::default();
        }
        let ids: Vec<_> = ids.iter().copied().collect();
        let found = self.side_edges(side, &ids, Point2::new(0.0, 0.0), model);
        EdgesOn {
            plane: self.side_plane(side),
            all: found.into_iter().map(|of| (of.element, of)).collect(),
        }
    }
}

/// An edge that a click on an upright view could be about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearEdge {
    pub of: SideEdge,
    pub seen: SeenEdge,
    /// The curve that it is part of, if it is.
    pub curve: Option<SeenCurve>,
}
