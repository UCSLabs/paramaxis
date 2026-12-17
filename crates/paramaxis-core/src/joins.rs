//! How walls meet. Joins are worked out from the walls' positions, never stored.
//!
//! - Ends that share a point and have the same height are mitred, any number at once.
//! - An end that stops inside another wall is cut back to that wall's near face.
//! - Where a low wall meets the end of a taller one, the low wall stops at its
//!   face and the tall one runs past to make the corner.
//! - Where two walls cross, one runs through and the other stops on either side
//!   of it: the one chosen, or else the taller, or the thicker, or the older.
//! - A wall may also be told to make a corner by itself, or not to join.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use crate::WallJoin;
use crate::trim::Groove;
use crate::wall::WallGeometry;
use crate::{
    Category, Coat, ComponentShape, CurtainGrid, Design, Document, ElementId, Enclosure, Layers,
    Line2, Loop, Point2, Result, ShaftShape, SlabShape,
};

/// How close two points must be to count as the same.
const TOLERANCE: f64 = 1.0;
/// Walls meeting at less than this angle are left as they are.
const MIN_ANGLE: f64 = 15.0;
const CELL: f64 = 5_000.0;

/// A door or window in a wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallOpening {
    pub id: ElementId,
    pub category: Category,
    /// What is in it, if anything.
    pub design: Option<Design>,
    /// Where it starts and ends, along the wall's location line from its start.
    pub from: f64,
    pub to: f64,
    /// Elevations.
    pub bottom: f64,
    pub top: f64,
    pub opens_out: bool,
    pub hinge_far: bool,
    /// Its family has parts of its own, which are among the components.
    pub has_parts: bool,
    /// What it is made of, where its type says.
    pub coats: crate::OpeningCoats,
    /// The sizes of its frame.
    pub make: crate::OpeningMake,
}

/// A length of wall between the edges of its openings.
#[derive(Debug, Clone, PartialEq)]
pub struct WallPiece {
    /// Points across the wall at each end, from the exterior to the interior.
    pub near: Vec<Point2>,
    pub far: Vec<Point2>,
    /// Elevations between which it is solid, from the bottom up.
    pub solid: Vec<(f64, f64)>,
    /// Elevation of the wall's top at each end. Any solid part that reaches
    /// the higher of these follows the slope between them.
    pub top: [f64; 2],
    /// The same for its foot, and the lower of these.
    pub foot: [f64; 2],
}

/// Part of a wall's top or foot where it follows a roof.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopSlope {
    /// Distances along the location line.
    pub along: [f64; 2],
    /// Elevation at each.
    pub height: [f64; 2],
}

impl WallPiece {
    /// Elevations at the near and far ends of the upper edge of a solid part.
    pub fn upper(&self, high: f64) -> [f64; 2] {
        let highest = self.top[0].max(self.top[1]);
        if high >= highest - 1e-6 {
            self.top
        } else {
            [high; 2]
        }
    }

    /// The same for the lower edge.
    pub fn lower(&self, low: f64) -> [f64; 2] {
        let lowest = self.foot[0].min(self.foot[1]);
        if low <= lowest + 1e-6 {
            self.foot
        } else {
            [low; 2]
        }
    }

    /// Whether it is solid at an elevation, half way along.
    fn is_solid(&self, elevation: f64) -> bool {
        let mut solid = self.solid.iter();
        solid.any(|(low, high)| {
            let [[a, b], [c, d]] = [self.lower(*low), self.upper(*high)];
            (a + b) / 2.0 <= elevation && elevation < (c + d) / 2.0
        })
    }

    /// Outline in plan: along the exterior, round the far end, and back.
    pub fn outline(&self) -> Vec<Point2> {
        outline(&self.near, &self.far)
    }
}

/// An outline with points on both faces between its ends.
fn bent_outline(near: &[Point2], sides: Vec<[Point2; 2]>, far: &[Point2]) -> Vec<Point2> {
    let mut points = vec![near[0]];
    points.extend(sides.iter().map(|[exterior, _]| *exterior));
    points.extend(far);
    points.extend(sides.iter().rev().map(|[_, interior]| *interior));
    points.extend(near[1..].iter().rev());
    points
}

fn outline(near: &[Point2], far: &[Point2]) -> Vec<Point2> {
    let back = near[1..].iter().rev();
    let (first, round) = (&near[..1], far.iter());
    first.iter().chain(round).chain(back).copied().collect()
}

/// Where another wall runs through this one.
#[derive(Debug, Clone, PartialEq)]
struct Crossing {
    by: ElementId,
    /// Points on the exterior and interior faces at each side of the other,
    /// in order along this one.
    sides: [[Point2; 2]; 2],
    /// Elevations between which the other fills the space.
    low: f64,
    high: f64,
}

/// How a wall is shown while some are taken apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Role {
    #[default]
    Whole,
    /// Its parts are shown in its place.
    Divided,
    Part,
}

/// A height of a wall with grooves in it, between which its thickness is the same.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Course {
    low: f64,
    high: f64,
    /// How far across the whole wall it is from and to.
    share: [f64; 2],
    /// Whether the exterior and interior go on without a step, below and above
    /// it. `None` where nothing is there.
    flush: [Option<[bool; 2]>; 2],
}

/// A wall's body after joining its neighbours.
#[derive(Debug, Clone, PartialEq)]
pub struct WallShape {
    /// The wall by itself, with square ends.
    pub geometry: WallGeometry,
    /// Corners of each end, from the exterior face to the interior one: two
    /// points, or three where several walls meet at the middle one.
    ends: [Vec<Point2>; 2],
    joined: [bool; 2],
    /// The wall whose side each end is against.
    ends_on: [Option<ElementId>; 2],
    openings: Vec<WallOpening>,
    /// The whole top in order, if it follows a roof. Otherwise empty.
    tops: Vec<TopSlope>,
    /// The same for its foot, if that stands on a roof or a floor.
    feet: Vec<TopSlope>,
    /// How it is divided up, if it is a curtain wall.
    pub curtain: Option<CurtainGrid>,
    /// The same if that was done by hand.
    pub glazing: Option<Box<crate::Glazing>>,
    /// What its panels that are of wall types are like.
    pub(crate) fillings: crate::curtain::Fillings,
    /// How far it leans towards its exterior for each millimetre of height.
    pub slant: f64,
    /// The same for the corners at each end, which follow what they meet.
    pub(crate) leans: [(f64, f64); 2],
    /// Where it starts and ends along its location line, if it is only a part.
    limits: Option<[f64; 2]>,
    /// Clear of each other, though not always of openings.
    crossings: Vec<Crossing>,
    pub(crate) role: Role,
    /// How its exterior and its interior look, where a material says.
    pub coats: [Option<Coat>; 2],
    pub layers: Layers,
    pub(crate) grooves: Vec<Groove>,
    course: Option<Course>,
}

impl WallShape {
    fn unjoined(geometry: WallGeometry) -> Self {
        let g = &geometry;
        Self {
            ends: [
                vec![g.exterior_face.start, g.interior_face.start],
                vec![g.exterior_face.end, g.interior_face.end],
            ],
            joined: [false; 2],
            ends_on: [None; 2],
            openings: vec![],
            tops: vec![],
            feet: vec![],
            curtain: None,
            glazing: None,
            fillings: Default::default(),
            slant: 0.0,
            leans: [(0.0, 0.0); 2],
            limits: None,
            crossings: vec![],
            role: Role::Whole,
            coats: [None; 2],
            layers: Layers::default(),
            grooves: vec![],
            course: None,
            geometry,
        }
    }

    /// Exterior face between its joins.
    pub fn exterior_face(&self) -> Line2 {
        self.face(
            self.geometry.exterior_face,
            self.ends[0][0],
            self.ends[1][0],
        )
    }

    /// The part of a face between two corners.
    fn face(&self, whole: Line2, from: Point2, to: Point2) -> Line2 {
        if !whole.is_arc() {
            return Line2::new(from, to);
        }
        let part = whole.part(whole.distance_along(from), whole.distance_along(to));
        Line2::arc(from, to, part.bulge)
    }

    /// Where to divide it so that each part is nearly straight, as distances
    /// along the location line. None if it is straight, and none within its joins.
    pub(crate) fn facets(&self) -> Vec<f64> {
        let line = self.geometry.location_line;
        let g = &self.geometry;
        let end = |i: usize, longest: fn(f64, f64) -> f64| {
            let corners = [
                (g.exterior_face, self.ends[i][0]),
                (g.interior_face, self.ends[i][self.ends[i].len() - 1]),
            ];
            let shares = corners.map(|(f, p)| f.distance_along(p) / f.length());
            longest(shares[0], shares[1]) * line.length()
        };
        let mut facets = line.facets();
        if !facets.is_empty() {
            let (from, to) = (end(0, f64::max), end(1, f64::min));
            facets.retain(|f| *f > from + TOLERANCE && *f < to - TOLERANCE);
        }
        facets
    }

    /// Interior face between its joins, in the same direction.
    pub fn interior_face(&self) -> Line2 {
        let last = |end: &Vec<Point2>| end[end.len() - 1];
        let (from, to) = (last(&self.ends[0]), last(&self.ends[1]));
        self.face(self.geometry.interior_face, from, to)
    }

    /// Outline in plan, ignoring openings.
    pub fn outline(&self) -> Vec<Point2> {
        let sides = self.facets().into_iter().map(|f| self.across(f));
        bent_outline(&self.ends[0], sides.collect(), &self.ends[1])
    }

    pub fn openings(&self) -> &[WallOpening] {
        &self.openings
    }

    /// Points on the exterior and interior faces, a distance along the
    /// location line from its start.
    pub fn across(&self, along: f64) -> [Point2; 2] {
        if self.geometry.location_line.is_arc() {
            let g = &self.geometry;
            let share = along / g.length();
            let faces = [
                (g.exterior_face, self.exterior_face()),
                (g.interior_face, self.interior_face()),
            ];
            return faces.map(|(whole, face)| {
                let limits = [face.start, face.end].map(|p| whole.distance_along(p));
                whole.at((whole.length() * share).clamp(limits[0], limits[1].max(limits[0])))
            });
        }
        let at = Ray::of(self.geometry.location_line).at(along);
        [self.exterior_face(), self.interior_face()].map(|face| {
            // Kept on the face, in case an opening reaches into a join.
            let ray = Ray::of(face);
            ray.at(dot(sub(at, ray.0), ray.1).clamp(0.0, face.length()))
        })
    }

    /// How far along the location line two points across the wall are.
    fn reach(&self, across: &[Point2]) -> [f64; 2] {
        let line = Ray::of(self.geometry.location_line);
        let along = across.iter().map(|p| dot(sub(*p, line.0), line.1));
        along.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)])
    }

    /// Whether one is between the wall's ends, with some wall on either side.
    fn is_within(&self, crossing: &Crossing) -> bool {
        let [from, to] = self.reach(crossing.sides.as_flattened());
        from > self.reach(&self.ends[0])[1] + TOLERANCE
            && to < self.reach(&self.ends[1])[0] - TOLERANCE
    }

    /// Those that divide it. An opening keeps the wall around it whole.
    fn divisions(&self) -> Vec<&Crossing> {
        let divides = |c: &&Crossing| {
            let [from, to] = self.reach(c.sides.as_flattened());
            let mut openings = self.openings.iter();
            self.is_within(c) && openings.all(|o| o.to <= from || o.from >= to)
        };
        self.crossings.iter().filter(divides).collect()
    }

    /// Whether another wall runs through it, so that it is in several lengths.
    pub fn is_crossed(&self) -> bool {
        !self.divisions().is_empty()
    }

    /// The wall divided at the edges of its openings and where other walls run
    /// through it, from start to end.
    pub fn pieces(&self) -> Vec<WallPiece> {
        self.pieces_cut(None)
    }

    /// Where its top or its foot passes an elevation, and where they meet.
    fn slope_cuts(&self, elevation: Option<f64>) -> Vec<f64> {
        if self.tops.is_empty() && self.feet.is_empty() {
            return vec![];
        }
        let slopes = self.tops.iter().chain(&self.feet);
        let mut cuts: Vec<f64> = slopes.flat_map(|t| t.along).collect();
        cuts.sort_by(f64::total_cmp);
        let mut more = vec![];
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if b - a < 1e-6 {
                continue;
            }
            let (top, foot) = (self.top_between(a, b), self.foot_between(a, b));
            let level = elevation.map(|z| [z; 2]);
            let pairs = [
                (!self.feet.is_empty()).then_some((top, foot)),
                level.map(|z| (top, z)),
                level.map(|z| (foot, z)),
            ];
            for (p, q) in pairs.into_iter().flatten() {
                let gaps = [p[0] - q[0], p[1] - q[1]];
                if gaps[0] * gaps[1] < 0.0 {
                    more.push(a + (b - a) * gaps[0] / (gaps[0] - gaps[1]));
                }
            }
        }
        cuts.extend(more);
        cuts
    }

    /// The same, divided as well where a slope passes an elevation.
    fn pieces_cut(&self, elevation: Option<f64>) -> Vec<WallPiece> {
        let openings = self.openings.iter().flat_map(|o| [o.from, o.to]);
        let slopes = self.slope_cuts(elevation).into_iter();
        let [first, last] = self.limits.unwrap_or([0.0, self.geometry.length()]);
        let mut cuts: Vec<f64> = openings.chain(slopes).chain(self.facets()).collect();
        // Where each side of a crossing is along the middle, and across the wall.
        let crossings = self.divisions();
        let middle = |side: &[Point2; 2]| self.reach(side).iter().sum::<f64>() / 2.0;
        let sides = crossings.iter().flat_map(|c| &c.sides);
        let sides: Vec<_> = sides.map(|side| (middle(side), side)).collect();
        // A cut square across would meet one that is not.
        cuts.retain(|c| {
            let mut met = sides.iter().map(|(_, side)| self.reach(*side));
            !met.any(|[a, b]| *c > a - TOLERANCE && *c < b + TOLERANCE)
        });
        cuts.extend(sides.iter().map(|(at, _)| *at));
        let across = |at: f64| {
            let side = sides.iter().find(|(along, _)| *along == at);
            side.map_or_else(|| self.across(at).to_vec(), |(_, side)| side.to_vec())
        };
        cuts.retain(|c| *c > first + TOLERANCE && *c < last - TOLERANCE);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| *a - *b < 1e-6);

        let mut pieces = vec![];
        for i in 0..=cuts.len() {
            let start = if i == 0 { first } else { cuts[i - 1] };
            let end = cuts.get(i).copied().unwrap_or(last);
            let middle = (start + end) / 2.0;
            let tops = self.top_between(start, end);
            let top = tops[0].max(tops[1]);
            let foot = self.foot_between(start, end);
            let is_there = foot[0] + foot[1] < tops[0] + tops[1];
            let base = foot[0].min(foot[1]);
            let mut holes: Vec<_> = self
                .openings
                .iter()
                .filter(|o| o.from < middle && middle < o.to)
                .map(|o| (o.bottom, o.top))
                .collect();
            let filled = crossings.iter().filter(|c| {
                let [from, to] = [0, 1].map(|i| self.reach(&c.sides[i]));
                from[0] < middle && middle < to[1]
            });
            holes.extend(filled.map(|c| (c.low, c.high)));
            holes.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut solid = vec![];
            let mut from = base;
            for (bottom, head) in holes {
                if bottom > from {
                    solid.push((from, bottom.min(top)));
                }
                from = from.max(head);
            }
            if from < top {
                solid.push((from, top));
            }
            if !is_there {
                solid.clear();
            }
            if let Some(course) = self.course {
                for (low, high) in &mut solid {
                    (*low, *high) = (low.max(course.low), high.min(course.high));
                }
                solid.retain(|(low, high)| low < high);
            }
            pieces.push(WallPiece {
                near: match i {
                    0 => self.ends[0].clone(),
                    _ => across(start),
                },
                far: match cuts.get(i) {
                    Some(cut) => across(*cut),
                    None => self.ends[1].clone(),
                },
                solid,
                top: tops,
                foot,
            });
        }
        pieces
    }

    /// Elevation of the top at two places with no change of slope between them.
    fn top_between(&self, start: f64, end: f64) -> [f64; 2] {
        between(&self.tops, start, end).unwrap_or([self.geometry.top_elevation; 2])
    }

    /// The same for its foot.
    fn foot_between(&self, start: f64, end: f64) -> [f64; 2] {
        between(&self.feet, start, end).unwrap_or([self.geometry.base_elevation; 2])
    }

    /// Elevation of the top at a distance along the wall.
    pub fn top_at(&self, along: f64) -> f64 {
        height_along(&self.tops, along).unwrap_or(self.geometry.top_elevation)
    }

    /// Elevation of its foot at a distance along the wall.
    pub fn foot_at(&self, along: f64) -> f64 {
        height_along(&self.feet, along).unwrap_or(self.geometry.base_elevation)
    }

    /// Whether its foot follows something that it stands on.
    pub fn has_sloping_foot(&self) -> bool {
        !self.feet.is_empty()
    }

    /// Whether its top is at its full height all the way along.
    pub fn has_level_top(&self) -> bool {
        let mut tops = self.tops.iter().flat_map(|t| t.height);
        tops.all(|z| (z - self.geometry.top_elevation).abs() < 1e-6)
    }

    /// Elevation of the highest point.
    pub fn highest(&self) -> f64 {
        let tops = self.tops.iter().flat_map(|t| t.height);
        tops.reduce(f64::max).unwrap_or(self.geometry.top_elevation)
    }

    /// However thin the wall, some of it is left.
    fn add_groove(&mut self, groove: Groove) {
        let depth = groove.depth.min(self.geometry.width - crate::trim::LEFT);
        if depth > 0.0 {
            self.grooves.push(Groove { depth, ..groove });
        }
    }

    /// If it has reveals, the wall without them as a stack of parts from the
    /// bottom up, each as thick as it is there.
    pub fn courses(&self) -> Option<Vec<Self>> {
        if self.grooves.is_empty() || self.curtain.is_some() || self.is_leaning() {
            return None;
        }
        let (base, top) = (self.geometry.base_elevation, self.highest());
        let width = self.geometry.width;
        let grooves = self.grooves.iter();
        let mut breaks: Vec<f64> = grooves
            .flat_map(|g| [base + g.low, base + g.high])
            .filter(|z| *z > base + TOLERANCE && *z < top - TOLERANCE)
            .collect();
        breaks.sort_by(f64::total_cmp);
        breaks.dedup_by(|a, b| *a - *b < TOLERANCE);
        let share = |z: f64| {
            let deepest = |interior: bool| {
                let here = self
                    .grooves
                    .iter()
                    .filter(|g| g.interior == interior && base + g.low < z && z < base + g.high);
                here.map(|g| g.depth / width).fold(0.0, f64::max).min(1.0)
            };
            [deepest(false), 1.0 - deepest(true)]
        };
        let mut courses: Vec<Course> = vec![];
        for i in 0..=breaks.len() {
            let low = if i == 0 { base } else { breaks[i - 1] };
            let high = breaks.get(i).copied().unwrap_or(top);
            let share = share((low + high) / 2.0);
            match courses.last_mut() {
                Some(last) if last.share == share => last.high = high,
                _ => courses.push(Course {
                    low,
                    high,
                    share,
                    flush: [None; 2],
                }),
            }
        }
        for i in 0..courses.len() {
            let beside = |j: Option<usize>| {
                let next = courses.get(j?)?;
                let is_there = next.share[0] < next.share[1] - 1e-9;
                let same = |k: usize| (next.share[k] - courses[i].share[k]).abs() < 1e-9;
                is_there.then(|| [same(0), same(1)])
            };
            let flush = [beside(i.checked_sub(1)), beside(Some(i + 1))];
            courses[i].flush = flush;
        }
        // The top can slope, and the lowest goes down as far as there is wall.
        if let Some(last) = courses.last_mut() {
            last.high = f64::INFINITY;
        }
        courses[0].low = f64::NEG_INFINITY;
        let span = self.limits.unwrap_or([0.0, self.geometry.length()]);
        let solid = courses
            .into_iter()
            .filter(|c| c.share[0] < c.share[1] - 1e-9);
        let parts = solid.map(|course| Self {
            grooves: vec![],
            course: Some(course),
            ..self.sliced(course.share, span)
        });
        Some(parts.collect())
    }

    /// Whether the line along the lower or upper edge of one of its faces, at an
    /// elevation, is only where one part of it stops and the next goes on.
    pub fn is_seam(&self, elevation: f64, interior: bool) -> bool {
        self.course.is_some_and(|c| {
            let ends = [(c.low, c.flush[0]), (c.high, c.flush[1])];
            let mut met = ends.iter().filter(|(z, _)| (z - elevation).abs() < 1e-6);
            met.any(|(_, flush)| flush.is_some_and(|f| f[usize::from(interior)]))
        })
    }

    /// Whether another part of the same wall is against it at an elevation.
    pub fn is_met(&self, elevation: f64) -> bool {
        self.course.is_some_and(|c| {
            let ends = [(c.low, c.flush[0]), (c.high, c.flush[1])];
            let mut met = ends.iter().filter(|(z, _)| (z - elevation).abs() < 1e-6);
            met.any(|(_, flush)| flush.is_some())
        })
    }

    /// Elevation of the lowest point, for one of [`Self::courses`].
    pub fn lowest(&self) -> f64 {
        let feet = self.feet.iter().flat_map(|t| t.height);
        let base = feet.reduce(f64::min);
        let base = base.unwrap_or(self.geometry.base_elevation);
        let course = self.course.map_or(f64::NEG_INFINITY, |c| c.low);
        course.max(base)
    }

    /// The wall whose side each end runs into, if it does.
    pub fn ends_on(&self) -> [Option<ElementId>; 2] {
        self.ends_on
    }

    /// Corners of each end, on its exterior and interior faces.
    pub fn end_corners(&self) -> [[Point2; 2]; 2] {
        [0, 1].map(|i| [self.ends[i][0], self.ends[i][self.ends[i].len() - 1]])
    }

    /// Cuts it to an outline of its own.
    fn cut_to(&mut self, profile: &crate::wall_profile::WallProfile) {
        let g = &mut self.geometry;
        let base = g.base_elevation;
        let spans = profile.fitted(g.length(), g.height());
        let slope = |along, height: [f64; 2]| TopSlope {
            along,
            height: height.map(|z| base + z),
        };
        self.tops = spans.iter().map(|s| slope(s.along, s.top)).collect();
        if spans.iter().any(|s| s.foot != [0.0; 2]) {
            self.feet = spans.iter().map(|s| slope(s.along, s.foot)).collect();
            let feet = self.feet.iter().flat_map(|t| t.height);
            g.base_elevation = feet.fold(base, f64::min);
        }
    }

    /// Makes the top follow the underside of a slab, judged along the middle
    /// of the wall.
    fn follow(&mut self, slab: &SlabShape) {
        let (top, base) = (self.geometry.top_elevation, self.geometry.base_elevation);
        self.tops = self.slopes_along(slab, top, |_| 0.0);
        // Never below its own foot.
        for height in self.tops.iter_mut().flat_map(|t| &mut t.height) {
            *height = height.max(base);
        }
    }

    /// Makes the foot follow the top of a slab, up or down, wherever that is
    /// under it or through it.
    fn stand_on(&mut self, slab: &SlabShape) {
        let base = self.geometry.base_elevation;
        // Low enough to meet a slope all the way across, but not to come out
        // underneath.
        let (x, y) = self.normal();
        let half = self.geometry.width / 2.0;
        let up = |face: Option<&crate::RoofFace>| {
            let across = face.map_or(0.0, |f| {
                let (along, up) = f.edge.direction_at(0.0);
                f.pitch * (up * x - along * y).abs()
            });
            slab.thickness - (across * half).min(slab.thickness)
        };
        self.feet = self.slopes_along(slab, base, up);
        let feet = self.feet.iter().flat_map(|t| t.height);
        self.geometry.base_elevation = feet.fold(base, f64::min);
    }

    /// The underside of a slab along the middle of the wall, or so far above
    /// each part of that, and a height for where there is none.
    fn slopes_along(
        &self,
        slab: &SlabShape,
        otherwise: f64,
        up: impl Fn(Option<&crate::RoofFace>) -> f64,
    ) -> Vec<TopSlope> {
        let mut found = vec![];
        let g = &self.geometry;
        let length = g.centerline.length();
        // Everywhere the line passes from one part of the slab to another.
        let outlines: Vec<Vec<Point2>> = if slab.faces.is_empty() {
            slab.loops.clone()
        } else {
            let faces = slab.faces.iter();
            faces
                .map(|f| f.corners.iter().map(|(p, _)| *p).collect())
                .collect()
        };
        // An arc is judged as the straight parts it is built from.
        let mut bends = vec![0.0];
        bends.extend(g.centerline.facets());
        bends.push(length);
        let mut cuts = bends.clone();
        for bend in bends.windows(2) {
            let (from, to) = (g.centerline.at(bend[0]), g.centerline.at(bend[1]));
            let line = Ray::of(Line2::new(from, to));
            for edge in outlines.iter().flat_map(|o| crate::slab::edges(o)) {
                let side = Ray::of(edge);
                if let Some(p) = line.crossing(side) {
                    let along = bend[0] + dot(sub(p, line.0), line.1);
                    let on_edge = dot(sub(p, side.0), side.1);
                    if (-1.0..=edge.length() + 1.0).contains(&on_edge)
                        && along > bend[0]
                        && along < bend[1]
                    {
                        cuts.push(along);
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| *a - *b < TOLERANCE);
        // Its middle and its location line differ in length if it bends.
        let scale = g.length() / length;
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let middle = g.centerline.at((a + b) / 2.0);
            let face = slab.faces.iter().find(|f| f.covers(middle));
            let up = up(face);
            let top = if slab.faces.is_empty() {
                slab.covers(middle).then_some([slab.bottom; 2])
            } else {
                face.map(|f| [a, b].map(|x| slab.bottom + f.height_at(g.centerline.at(x))))
            };
            let height = top.map_or([otherwise; 2], |t| t.map(|z| z + up));
            found.push(TopSlope {
                along: [a * scale, b * scale],
                height,
            });
        }
        found
    }

    /// Outlines of the wall where it is cut at an elevation: one, or several
    /// if openings divide it there.
    pub fn outlines_at(&self, elevation: f64) -> Vec<Vec<Point2>> {
        if self.is_leaning() {
            return self.leaning_outlines(elevation);
        }
        if let Some(courses) = self.courses() {
            let outlines = courses.iter().map(|c| c.outlines_at(elevation));
            return outlines.flatten().collect();
        }
        let pieces = self.pieces_cut(Some(elevation));
        let is_solid = |p: &WallPiece| p.is_solid(elevation);
        let mut outlines = vec![];
        for run in pieces.chunk_by(|a, b| is_solid(a) == is_solid(b)) {
            if let ([first, ..], [.., last]) = (run, run)
                && is_solid(first)
            {
                let bends = self.geometry.location_line.is_arc();
                let between = run[1..].iter().filter(|_| bends);
                let sides = between.map(|p| [p.near[0], p.near[p.near.len() - 1]]);
                outlines.push(bent_outline(&first.near, sides.collect(), &last.far));
            }
        }
        outlines
    }

    /// What of it keeps rooms apart at an elevation: all of it, doors and
    /// windows too, but for where its own outline leaves nothing there.
    pub(crate) fn barrier(&self, elevation: f64) -> Vec<Vec<Point2>> {
        let over = self.feet.iter().flat_map(|f| f.height);
        let under = self.tops.iter().flat_map(|t| t.height);
        let is_whole = over.fold(f64::MIN, f64::max) <= elevation
            && under.fold(f64::MAX, f64::min) >= elevation;
        if is_whole || self.is_leaning() {
            return vec![self.outline()];
        }
        let solid = Self {
            openings: vec![],
            grooves: vec![],
            ..self.clone()
        };
        solid.outlines_at(elevation)
    }

    /// Lines along the wall where it is cut at an elevation, each some share of
    /// the way from its exterior to its interior.
    pub fn lines_at(&self, elevation: f64, shares: &[f64]) -> Vec<Line2> {
        if let Some(courses) = self.courses() {
            let lines = courses.iter().flat_map(|part| {
                let [from, to] = part.course.map_or([0.0, 1.0], |c| c.share);
                let within = shares.iter().filter(|s| **s > from && **s < to);
                let within: Vec<_> = within.map(|s| (s - from) / (to - from)).collect();
                part.lines_at(elevation, &within)
            });
            return lines.collect();
        }
        let up = elevation - self.geometry.base_elevation;
        let pieces = self.pieces_cut(Some(elevation));
        let mut lines: Vec<Line2> = vec![];
        for share in shares {
            let first = lines.len();
            for (i, piece) in pieces.iter().enumerate() {
                if !piece.is_solid(elevation) {
                    continue;
                }
                let leans = self.leans(i, pieces.len(), [1, 1]);
                let ends = [(&piece.near, leans[0]), (&piece.far, leans[1])];
                let [a, b] = ends.map(|(across, lean)| {
                    let p = self.share_across(across, *share);
                    Point2::new(p.x + lean.0 * up, p.y + lean.1 * up)
                });
                // As long as it is whole, it is one line.
                match lines[first..].last_mut() {
                    Some(last)
                        if distance(last.end, a) < 1e-6
                            && !self.geometry.location_line.is_arc() =>
                    {
                        last.end = b;
                    }
                    _ => lines.push(Line2::new(a, b)),
                }
            }
        }
        lines
    }

    /// Where a line so far across the wall meets one of its ends, which may
    /// have a corner in it.
    fn share_across(&self, end: &[Point2], share: f64) -> Point2 {
        let depth = |p: Point2| self.depth_across(end, p);
        for pair in end.windows(2) {
            let [a, b] = [depth(pair[0]), depth(pair[1])];
            if a <= share && share <= b && b > a {
                let t = (share - a) / (b - a);
                let by = sub(pair[1], pair[0]);
                return Point2::new(pair[0].x + by.0 * t, pair[0].y + by.1 * t);
            }
        }
        end[end.len() - 1]
    }

    /// How far across the wall a point on one of its ends is.
    fn depth_across(&self, end: &[Point2], p: Point2) -> f64 {
        let g = &self.geometry;
        let (first, last) = (end[0], end[end.len() - 1]);
        let across = match g.location_line.is_arc() {
            true => sub(last, first),
            false => sub(g.interior_face.start, g.exterior_face.start),
        };
        dot(sub(p, first), across) / dot(across, across).max(1e-9)
    }

    /// Only what is between two shares of the way across it, and two distances
    /// along its location line. Openings are only holes in it.
    pub(crate) fn sliced(&self, [from, to]: [f64; 2], span: [f64; 2]) -> Self {
        let mut part = self.clone();
        for (i, at) in span.into_iter().enumerate() {
            let whole = [0.0, self.geometry.length()][i];
            if (at - whole).abs() > TOLERANCE {
                part.ends[i] = self.across(at).to_vec();
                part.joined[i] = false;
                part.limits = Some(span);
            }
        }
        for i in 0..2 {
            let end = &part.ends[i];
            let mut cut = vec![part.share_across(end, from)];
            let corners = end[1..end.len() - 1].iter().copied();
            cut.extend(corners.filter(|p| {
                let depth = part.depth_across(end, *p);
                depth > from + 1e-6 && depth < to - 1e-6
            }));
            cut.push(part.share_across(end, to));
            part.ends[i] = cut;
        }
        for crossing in &mut part.crossings {
            crossing.sides = crossing
                .sides
                .map(|side| [from, to].map(|share| self.share_across(&side, share)));
        }
        let g = self.geometry;
        let face = |share: f64| {
            let between = |a: Point2, b: Point2| {
                Point2::new(a.x + (b.x - a.x) * share, a.y + (b.y - a.y) * share)
            };
            Line2 {
                start: between(g.exterior_face.start, g.interior_face.start),
                end: between(g.exterior_face.end, g.interior_face.end),
                ..g.exterior_face
            }
        };
        part.geometry.exterior_face = face(from);
        part.geometry.interior_face = face(to);
        part.geometry.centerline = face((from + to) / 2.0);
        part.geometry.width = g.width * (to - from);
        for opening in &mut part.openings {
            opening.design = None;
            opening.has_parts = false;
        }
        part.role = Role::Part;
        for groove in &mut part.grooves {
            let before = if groove.interior { 1.0 - to } else { from };
            groove.depth = (groove.depth - before * g.width).min(part.geometry.width);
        }
        part.grooves.retain(|groove| groove.depth > 1e-6);
        part.layers = Layers::default();
        part
    }

    /// Its layers by themselves, from the exterior, with how each looks. None
    /// if there is only one and no material for it.
    pub fn each_layer(&self) -> Vec<(Self, Option<Coat>)> {
        if self.is_in_parts() && !self.is_leaning() {
            return vec![];
        }
        // Parts of a wall may be only some of its length already.
        let span = self.limits.unwrap_or([0.0, self.geometry.length()]);
        crate::material::each_layer(&self.layers, |part| self.sliced(part, span))
    }

    /// The same for a wall that leans, a piece at a time.
    fn leaning_outlines(&self, elevation: f64) -> Vec<Vec<Point2>> {
        let up = elevation - self.geometry.base_elevation;
        let pieces = self.pieces();
        let count = pieces.len();
        let solid = pieces.iter().enumerate().filter(|(_, p)| {
            let mut ranges = p.solid.iter();
            ranges.any(|(a, b)| *a <= elevation && elevation < *b)
        });
        let outlines = solid.map(|(i, p)| {
            let leans = self.leans(i, count, [p.near.len(), p.far.len()]);
            let corners = p.outline().into_iter().zip(leans);
            corners
                .map(|(q, l)| Point2::new(q.x + l.0 * up, q.y + l.1 * up))
                .collect()
        });
        outlines.collect()
    }

    /// Whether its top follows a roof.
    pub(crate) fn has_sloping_top(&self) -> bool {
        !self.tops.is_empty()
    }

    /// Whether the start and the end meet another wall.
    pub fn joined(&self) -> [bool; 2] {
        self.joined
    }

    pub fn volume(&self) -> f64 {
        if let Some(courses) = self.courses() {
            return courses.iter().map(Self::volume).sum();
        }
        if self.course.is_none()
            && self.openings.is_empty()
            && self.tops.is_empty()
            && self.feet.is_empty()
            && !self.is_crossed()
        {
            return plan_area(&self.outline()) * self.geometry.height();
        }
        let pieces = self.pieces();
        let volume = |p: &WallPiece| {
            let height = p.solid.iter().map(|(low, high)| {
                let [[a, b], [c, d]] = [p.upper(*high), p.lower(*low)];
                (a + b - c - d) / 2.0
            });
            let height: f64 = height.sum();
            plan_area(&p.outline()) * height
        };
        pieces.iter().map(volume).sum()
    }

    /// Face area, less openings: the volume over the thickness, so both faces count equally.
    pub fn area(&self) -> f64 {
        // Reveals make no difference to how much there is to paint or lay.
        if !self.grooves.is_empty() {
            let plain = Self {
                grooves: vec![],
                ..self.clone()
            };
            return plain.area();
        }
        // A face that leans is longer than it is high.
        self.volume() / self.geometry.width * self.slant.hypot(1.0)
    }
}

/// Heights at two places along some slopes, with no change between them.
fn between(slopes: &[TopSlope], start: f64, end: f64) -> Option<[f64; 2]> {
    let middle = (start + end) / 2.0;
    let mut slopes = slopes.iter();
    let part = slopes.find(|t| t.along[0] <= middle && middle <= t.along[1])?;
    Some([start, end].map(|x| part.height_at(x)))
}

fn height_along(slopes: &[TopSlope], along: f64) -> Option<f64> {
    let part = slopes.iter().find(|t| along <= t.along[1]);
    Some(part.or(slopes.last())?.height_at(along))
}

impl TopSlope {
    fn height_at(&self, along: f64) -> f64 {
        let [a, b] = self.along;
        let share = ((along - a) / (b - a)).clamp(0.0, 1.0);
        self.height[0] + (self.height[1] - self.height[0]) * share
    }
}

fn plan_area(outline: &[Point2]) -> f64 {
    // Measured from the first corner, so that large coordinates lose nothing.
    let origin = outline[0];
    let twice: f64 = outline
        .windows(2)
        .map(|w| {
            let (a, b) = (sub(w[0], origin), sub(w[1], origin));
            cross(a, b)
        })
        .sum();
    twice.abs() / 2.0
}

type Vector = (f64, f64);

fn sub(a: Point2, b: Point2) -> Vector {
    (a.x - b.x, a.y - b.y)
}

fn cross(a: Vector, b: Vector) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn distance(a: Point2, b: Point2) -> f64 {
    let d = sub(a, b);
    d.0.hypot(d.1)
}

/// An endless line, as a point on it and a unit direction.
#[derive(Clone, Copy)]
struct Ray(Point2, Vector);

impl Ray {
    fn of(line: Line2) -> Self {
        let (d, length) = (sub(line.end, line.start), line.length());
        Self(line.start, (d.0 / length, d.1 / length))
    }

    /// Along a line as it is at some distance from its start.
    fn tangent(line: Line2, along: f64) -> Self {
        match line.is_arc() {
            true => Self(line.at(along), line.direction_at(along)),
            false => Self::of(line),
        }
    }

    fn at(self, along: f64) -> Point2 {
        Point2::new(self.0.x + self.1.0 * along, self.0.y + self.1.1 * along)
    }

    fn nearest(self, p: Point2) -> Point2 {
        self.at(dot(sub(p, self.0), self.1))
    }

    fn crossing(self, other: Self) -> Option<Point2> {
        let sine = cross(self.1, other.1);
        (sine.abs() > 1e-9).then(|| self.at(cross(sub(other.0, self.0), other.1) / sine))
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    id: ElementId,
    g: WallGeometry,
    /// What its top follows.
    attached: Option<ElementId>,
    /// The same, in full, if that is a roof that stops at another. Where one
    /// is inside the other, the wall is not there to go any higher.
    over: Option<Box<SlabShape>>,
    /// What its foot stands on, without any openings.
    standing: Option<Box<SlabShape>>,
    profile: Option<Box<crate::wall_profile::WallProfile>>,
    /// Whether rooms stop at it.
    bounding: bool,
    curtain: Option<CurtainGrid>,
    glazing: Option<Box<crate::Glazing>>,
    fillings: crate::curtain::Fillings,
    joins: [WallJoin; 2],
    /// Walls that it was chosen to run through.
    through: BTreeSet<ElementId>,
    coats: [Option<Coat>; 2],
    layers: Layers,
    /// The tangent of its slant.
    slant: f64,
    /// Whether it is taken down, or only put up, in the phase being shown.
    leaving: bool,
    arriving: bool,
}

impl Candidate {
    /// Towards the exterior.
    fn normal(&self) -> Vector {
        let g = &self.g;
        let across = sub(g.exterior_face.start, g.interior_face.start);
        let length = across.0.hypot(across.1).max(1e-9);
        (across.0 / length, across.1 / length)
    }

    fn leaning(&self) -> Vector {
        let (x, y) = self.normal();
        (x * self.slant, y * self.slant)
    }

    /// How the corners at an end lean, to stay on the wall that it meets.
    fn lean<'a>(&self, i: usize, near: &impl Fn(Point2) -> Vec<&'a Candidate>) -> Vector {
        let line = self.g.location_line;
        let at = if i == 0 { line.start } else { line.end };
        // Nearly every wall is upright, and so is all that it meets.
        if self.joins[i] == WallJoin::Free {
            return self.leaning();
        }
        let others = near(at);
        if self.slant == 0.0 && others.iter().all(|o| o.slant == 0.0) {
            return (0.0, 0.0);
        }
        let others = others
            .into_iter()
            .filter(|o| o.id != self.id && !o.g.location_line.is_arc());
        let meets = |o: &&Candidate| {
            let ends = [o.g.location_line.start, o.g.location_line.end];
            let ends = ends.iter().zip(o.joins);
            let mut joining = ends.filter(|(_, join)| *join != WallJoin::Free);
            joining.any(|(e, _)| distance(*e, at) <= TOLERANCE) || o.holds(at)
        };
        let mut met: Vec<_> = others.filter(meets).collect();
        match (met.pop(), met.is_empty()) {
            (Some(other), true) => {
                crate::slant::corner([(self.normal(), self.slant), (other.normal(), other.slant)])
            }
            _ => self.leaning(),
        }
    }

    /// Whether it runs through another that it crosses.
    fn outranks(&self, other: &Self) -> bool {
        if self.through.contains(&other.id) != other.through.contains(&self.id) {
            return self.through.contains(&other.id);
        }
        match (
            self.contains_height_of(other),
            other.contains_height_of(self),
        ) {
            (true, false) => true,
            (false, true) => false,
            _ => {
                let wider = self.g.width.total_cmp(&other.g.width);
                wider.then(other.id.cmp(&self.id)).is_gt()
            }
        }
    }

    /// Where another runs through this one. Walls that curve, lean or are made
    /// of panels are left to overlap.
    fn crossed_by(&self, other: &Self) -> Option<Crossing> {
        let plain = |w: &Self| !w.g.location_line.is_arc() && w.slant == 0.0 && w.curtain.is_none();
        // Where the foot of one is depends on what it stands on.
        if other.standing.is_some()
            || other.profile.is_some()
            || other.id == self.id
            || !plain(self)
            || !plain(other)
            || !self.heeds(other)
        {
            return None;
        }
        // The one that stays is not divided by one that is taken down.
        if other.heeds(self) && !other.outranks(self) {
            return None;
        }
        let high = match (self.attached, other.attached) {
            (_, None) => other.g.top_elevation,
            (Some(a), Some(b)) if a == b => f64::INFINITY,
            // How high a roof leaves it is not known here.
            _ => return None,
        };
        let faces = |w: &Self| [w.g.exterior_face, w.g.interior_face].map(Ray::of);
        let (own, theirs) = (faces(self), faces(other));
        if !is_steep(own[0].1, theirs[0].1) {
            return None;
        }
        let side = |face: Ray| Some([own[0].crossing(face)?, own[1].crossing(face)?]);
        let mut sides = [side(theirs[0])?, side(theirs[1])?];
        let along = |p: Point2, line: Ray| dot(sub(p, line.0), line.1);
        if along(sides[0][0], own[0]) > along(sides[1][0], own[0]) {
            sides.reverse();
        }
        // The other has to come out on both sides.
        let line = other.g.location_line;
        let passes = sides.as_flattened().iter().all(|p| {
            let along = along(*p, Ray::of(line));
            along > TOLERANCE && along < line.length() - TOLERANCE
        });
        passes.then_some(Crossing {
            by: other.id,
            sides,
            low: other.g.base_elevation,
            high,
        })
    }

    /// Whether another wall shapes the ends of this one. What stays is shaped
    /// as if what is taken down had gone, but not the other way about.
    fn heeds(&self, other: &Self) -> bool {
        match self.leaving {
            true => !other.arriving,
            false => !other.leaving,
        }
    }
}

/// One end of a wall, seen looking away from that end along the wall.
#[derive(Clone, Copy)]
struct End {
    at: Point2,
    away: Vector,
    left: Ray,
    right: Ray,
    width: f64,
}

impl Candidate {
    fn end(&self, i: usize) -> End {
        let g = &self.g;
        let end_of = |line: Line2| Ray::tangent(line, if i == 0 { 0.0 } else { line.length() });
        let direction = end_of(g.location_line).1;
        let (at, away) = if i == 0 {
            (g.location_line.start, direction)
        } else {
            (g.location_line.end, (-direction.0, -direction.1))
        };
        let (a, b) = (end_of(g.exterior_face), end_of(g.interior_face));
        let exterior_is_left = cross(away, sub(a.0, b.0)) > 0.0;
        let (left, right) = if exterior_is_left { (a, b) } else { (b, a) };
        End {
            at,
            away,
            left,
            right,
            width: g.width,
        }
    }

    fn direction_by(&self, p: Point2) -> Vector {
        let line = self.g.centerline;
        Ray::tangent(line, line.distance_along(p)).1
    }

    fn contains_height_of(&self, other: &Self) -> bool {
        self.g.base_elevation <= other.g.base_elevation + TOLERANCE
            && self.g.top_elevation >= other.g.top_elevation - TOLERANCE
    }

    /// Whether `p` is within the wall's body, clear of its ends.
    fn holds(&self, p: Point2) -> bool {
        let centre = self.g.centerline;
        let along = centre.distance_along(p);
        centre.left_of(p).abs() <= self.g.width / 2.0 + TOLERANCE
            && along > TOLERANCE
            && along < self.g.centerline.length() - TOLERANCE
            && distance(p, self.g.location_line.start) > TOLERANCE
            && distance(p, self.g.location_line.end) > TOLERANCE
    }

    /// The face turned towards `direction`, or the one turned away from it,
    /// as it is beside a point.
    fn face(&self, direction: Vector, towards: bool, by: Point2) -> Ray {
        let beside = |line: Line2| Ray::tangent(line, line.distance_along(by));
        let (a, b) = (beside(self.g.exterior_face), beside(self.g.interior_face));
        let exterior_faces_it = dot(sub(a.0, b.0), direction) > 0.0;
        if exterior_faces_it == towards { a } else { b }
    }
}

fn is_steep(a: Vector, b: Vector) -> bool {
    cross(a, b).abs() >= MIN_ANGLE.to_radians().sin()
}

/// Both sides of `end`, cut along `line`. Left side first.
fn cut(end: &End, line: Ray) -> Option<Vec<Point2>> {
    if !is_steep(end.away, line.1) {
        return None;
    }
    Some(vec![end.left.crossing(line)?, end.right.crossing(line)?])
}

/// The wall whose side one end runs into.
fn host_at<'a>(wall: &Candidate, i: usize, near: &[&'a Candidate]) -> Option<&'a Candidate> {
    let end = wall.end(i);
    near.iter()
        .copied()
        .filter(|o| o.id != wall.id && wall.joins[i] != WallJoin::Free)
        .filter(|o| o.contains_height_of(wall) && o.holds(end.at))
        .filter(|o| is_steep(end.away, o.direction_by(end.at)))
        .min_by_key(|o| o.id)
}

/// New corners for one end, left side first, or `None` to leave it square.
fn join(wall: &Candidate, i: usize, near: &[&Candidate]) -> Option<Vec<Point2>> {
    if wall.joins[i] == WallJoin::Free {
        return None;
    }
    let end = wall.end(i);
    let others = || near.iter().copied().filter(|o| o.id != wall.id);

    // Running into the side of another wall.
    if let Some(host) = host_at(wall, i, near) {
        return cut(&end, host.face(end.away, true, end.at));
    }

    let mates: Vec<(&Candidate, End, WallJoin)> = others()
        .flat_map(|o| [0, 1].map(|i| (o, o.end(i), o.joins[i])))
        .filter(|(_, e, join)| *join != WallJoin::Free && distance(e.at, end.at) <= TOLERANCE)
        .collect();
    // One that was chosen to make the corner does, however high it is.
    let chosen = wall.joins[i].leads() || mates.iter().any(|(.., join)| join.leads());
    let equals: Vec<_> = mates
        .iter()
        .filter(|(o, ..)| chosen || o.contains_height_of(wall) && wall.contains_height_of(o))
        .collect();
    let same_height: Vec<&End> = equals.iter().map(|(_, e, _)| e).collect();
    if same_height.is_empty() {
        let [(mate, ..)] = mates[..] else {
            return None;
        };
        return if mate.contains_height_of(wall) {
            cut(&end, mate.face(end.away, true, end.at))
        } else if wall.contains_height_of(mate) {
            cut(&end, mate.face(end.away, false, end.at))
        } else {
            None
        };
    }

    // Anticlockwise angle from this wall round to another.
    let turn = |e: &End| {
        let angle = cross(end.away, e.away).atan2(dot(end.away, e.away));
        angle.rem_euclid(std::f64::consts::TAU)
    };
    let by_angle = |a: &&&End, b: &&&End| turn(a).total_cmp(&turn(b));
    let next = same_height.iter().min_by(by_angle)?;
    let previous = same_height.iter().max_by(by_angle)?;
    let sharp = MIN_ANGLE.to_radians();
    if turn(next) < sharp || turn(previous) > std::f64::consts::TAU - sharp {
        return None;
    }
    // One that makes the corner by itself. There is only meant to be one.
    let own = (wall, &end, wall.joins[i]);
    let all = equals.iter().map(|(o, e, join)| (*o, e, *join));
    let leads = all.chain([own]).filter(|(.., join)| join.leads());
    if let Some((leader, led, join)) = leads.min_by_key(|(o, ..)| o.id) {
        let square = |p: Point2| vec![end.left.nearest(p), end.right.nearest(p)];
        let in_line = |e: &End| !is_steep(led.away, e.away);
        if leader.id != wall.id {
            return match in_line(&end) {
                true => Some(square(end.at)),
                false => cut(&end, leader.face(end.away, true, end.at)),
            };
        }
        // Another that goes straight on leaves no room to run past.
        if same_height.iter().any(|e| in_line(e)) {
            return Some(square(end.at));
        }
        let beyond = |p: &Point2| dot(sub(end.at, *p), end.away);
        let reach = |ends: &Vec<Point2>| ends.iter().map(beyond).fold(f64::MIN, f64::max);
        let cuts = equals.iter();
        let cuts = cuts.filter_map(|(o, ..)| cut(&end, o.face(end.away, false, end.at)));
        let furthest = cuts.max_by(|a, b| reach(a).total_cmp(&reach(b)))?;
        return Some(match join {
            WallJoin::Square => {
                let by = reach(&furthest);
                let (x, y) = end.away;
                square(Point2::new(end.at.x - x * by, end.at.y - y * by))
            }
            _ => furthest,
        });
    }
    // Where neighbouring faces meet, or square if they are parallel or nearly so.
    let corner = |own: Ray, theirs: Ray, other: &End| {
        let limit = 3.0 * (end.width + other.width);
        own.crossing(theirs)
            .filter(|p| distance(*p, end.at) <= limit)
            .unwrap_or_else(|| own.nearest(end.at))
    };
    let left = corner(end.left, next.right, next);
    let right = corner(end.right, previous.left, previous);
    Some(if same_height.len() == 1 {
        vec![left, right]
    } else {
        vec![left, end.at, right]
    })
}

/// Where others run through a wall. Of those that meet each other there, only
/// the first counts.
fn crossings<'a>(
    wall: &Candidate,
    shape: &WallShape,
    beside: impl Iterator<Item = &'a Candidate>,
) -> Vec<Crossing> {
    let found = beside.filter_map(|o| wall.crossed_by(o));
    let mut found: Vec<_> = found.filter(|c| shape.is_within(c)).collect();
    found.sort_by_key(|c| c.by);
    found.dedup_by_key(|c| c.by);
    let mut kept: Vec<Crossing> = vec![];
    for crossing in found {
        let [from, to] = shape.reach(crossing.sides.as_flattened());
        let is_clear = |k: &Crossing| {
            let [a, b] = shape.reach(k.sides.as_flattened());
            to + TOLERANCE < a || from - TOLERANCE > b
        };
        if kept.iter().all(is_clear) {
            kept.push(crossing);
        }
    }
    kept
}

fn shape<'a>(wall: &Candidate, near: impl Fn(Point2) -> Vec<&'a Candidate>) -> WallShape {
    let mut shape = WallShape::unjoined(wall.g);
    shape.curtain = wall.curtain;
    shape.glazing = wall.glazing.clone();
    shape.fillings = wall.fillings.clone();
    shape.slant = wall.slant;
    shape.coats = wall.coats;
    shape.layers = wall.layers.clone();
    shape.leans = [0, 1].map(|i| wall.lean(i, &near));
    let line = wall.g.location_line;
    for (i, at) in [line.start, line.end].into_iter().enumerate() {
        let near = near(at);
        let Some(mut corners) = join(wall, i, &near) else {
            continue;
        };
        shape.ends_on[i] = host_at(wall, i, &near).map(|o| o.id);
        // Stored exterior first, which is on the left only from one end.
        let end = wall.end(i);
        let faces = [wall.g.exterior_face, wall.g.interior_face];
        let [a, b] = faces.map(|f| if i == 0 { f.start } else { f.end });
        let exterior = sub(a, b);
        if cross(end.away, exterior) < 0.0 {
            corners.reverse();
        }
        shape.ends[i] = corners;
        shape.joined[i] = true;
    }
    let along = |whole: Line2, ends: [Point2; 2]| match whole.is_arc() {
        true => whole.distance_along(ends[1]) - whole.distance_along(ends[0]),
        false => dot(sub(ends[1], ends[0]), Ray::of(line).1),
    };
    let corners = |last: bool| {
        let corner = |end: &Vec<Point2>| end[if last { end.len() - 1 } else { 0 }];
        [corner(&shape.ends[0]), corner(&shape.ends[1])]
    };
    // A wall too short for its joins would turn inside out.
    if along(wall.g.exterior_face, corners(false)) <= 0.0
        || along(wall.g.interior_face, corners(true)) <= 0.0
    {
        return WallShape {
            curtain: wall.curtain,
            glazing: wall.glazing.clone(),
            fillings: wall.fillings.clone(),
            slant: wall.slant,
            coats: wall.coats,
            layers: wall.layers.clone(),
            leans: [wall.leaning(); 2],
            ..WallShape::unjoined(wall.g)
        };
    }
    shape
}

/// Walls by the parts of the plan they pass through.
#[derive(Debug, Clone, Default)]
struct Index {
    cells: HashMap<(i64, i64), Vec<Entry>>,
}

/// Heights sit beside the reference because most entries are on other floors,
/// and this rules them out without fetching the wall.
#[derive(Debug, Clone)]
struct Entry {
    base: f64,
    top: f64,
    wall: Arc<Candidate>,
}

impl Index {
    fn cell(p: Point2) -> (i64, i64) {
        ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64)
    }

    /// Every cell a wall passes through.
    fn cells_of(wall: &Candidate) -> Vec<(i64, i64)> {
        let g = &wall.g;
        let lines = [g.exterior_face, g.interior_face, g.location_line];
        let corners = lines.iter().flat_map(|l| l.points());
        let (mut low, mut high) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for p in corners {
            low = (low.0.min(p.x - TOLERANCE), low.1.min(p.y - TOLERANCE));
            high = (high.0.max(p.x + TOLERANCE), high.1.max(p.y + TOLERANCE));
        }
        let low = Self::cell(Point2::new(low.0, low.1));
        let high = Self::cell(Point2::new(high.0, high.1));
        let centre = Ray::of(g.centerline);
        // Skips the empty corners around a long diagonal wall.
        let is_near = |&(x, y): &(i64, i64)| {
            if g.centerline.is_arc() {
                return true;
            }
            let middle = Point2::new((x as f64 + 0.5) * CELL, (y as f64 + 0.5) * CELL);
            let gap = cross(centre.1, sub(middle, centre.0)).abs();
            gap <= CELL * 0.71 + g.width + TOLERANCE
        };
        let columns = low.0..=high.0;
        columns
            .flat_map(|x| (low.1..=high.1).map(move |y| (x, y)))
            .filter(is_near)
            .collect()
    }

    fn insert(&mut self, wall: &Arc<Candidate>) {
        for cell in Self::cells_of(wall) {
            self.cells.entry(cell).or_default().push(Entry {
                base: wall.g.base_elevation,
                top: wall.g.top_elevation,
                wall: wall.clone(),
            });
        }
    }

    fn remove(&mut self, wall: &Candidate) {
        for cell in Self::cells_of(wall) {
            if let Some(entries) = self.cells.get_mut(&cell) {
                entries.retain(|e| e.wall.id != wall.id);
            }
        }
    }

    fn near(&self, p: Point2, wall: &Candidate) -> Vec<&Candidate> {
        let found = self.cells.get(&Self::cell(p)).into_iter().flatten();
        let (base, top) = (wall.g.base_elevation, wall.g.top_elevation);
        let level = found.filter(|e| e.base < top && base < e.top);
        let there = level.map(|e| &*e.wall);
        there.filter(|other| wall.heeds(other)).collect()
    }

    /// Walls that may cross `wall`, some of them more than once.
    fn beside(&self, wall: &Candidate) -> impl Iterator<Item = &Candidate> {
        let cells = Self::cells_of(wall).into_iter();
        let (base, top) = (wall.g.base_elevation, wall.g.top_elevation);
        cells
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .filter(move |e| e.base < top && base < e.top)
            .map(|e| &*e.wall)
    }

    /// Walls that could be joined to `wall`.
    fn around(&self, wall: &Candidate) -> impl Iterator<Item = ElementId> {
        let cells = Self::cells_of(wall).into_iter();
        let (base, top) = (wall.g.base_elevation, wall.g.top_elevation);
        cells
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .filter(move |e| e.base < top && base < e.top)
            .map(|e| e.wall.id)
    }
}

fn overlaps(a: &Candidate, b: &Candidate) -> bool {
    a.g.base_elevation < b.g.top_elevation && b.g.base_elevation < a.g.top_elevation
}

/// Everything built, worked out from the document and kept up to date as it
/// changes: walls after joining, with their openings, and slabs.
#[derive(Debug, Clone, Default)]
pub struct BuildingModel {
    walls: BTreeMap<ElementId, Arc<Candidate>>,
    index: Index,
    openings: BTreeMap<ElementId, (ElementId, WallOpening)>,
    grooves: BTreeMap<ElementId, (ElementId, Groove)>,
    shapes: BTreeMap<ElementId, WallShape>,
    slabs: BTreeMap<ElementId, SlabShape>,
    rooms: BTreeMap<ElementId, RoomShape>,
    shafts: BTreeMap<ElementId, ShaftShape>,
    components: BTreeMap<ElementId, ComponentShape>,
    /// What each footing, bar and plate that depends on something depends on.
    supports: BTreeMap<ElementId, ElementId>,
    /// What ground was last dug out for, and how much of each was.
    diggers: Vec<crate::dig::Digger>,
    dug: BTreeMap<ElementId, f64>,
    moment: Option<crate::Moment>,
    era: crate::phase::Era,
    patterns: crate::Patterns,
}

/// A room as it is enclosed.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomShape {
    pub id: ElementId,
    pub name: String,
    pub number: String,
    pub level: ElementId,
    pub position: Point2,
    /// The scheme of an area. A room has none.
    pub scheme: Option<ElementId>,
    pub space: RoomSpace,
    /// Elevations of its floor, and of the highest that it goes.
    pub bottom: f64,
    pub top: f64,
    /// Where something over it keeps it lower than that. Empty if nothing does.
    pub lids: Vec<crate::Lid>,
    /// The edges that its area is measured to, if not the faces of the walls.
    pub measured: Option<Enclosure>,
    volume: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RoomSpace {
    Enclosed(Enclosure),
    /// There is a gap in what surrounds it, or it is inside a wall.
    Open,
    /// Another room already has this space.
    Taken,
}

impl RoomShape {
    pub fn enclosure(&self) -> Option<&Enclosure> {
        match &self.space {
            RoomSpace::Enclosed(e) => Some(e),
            _ => None,
        }
    }

    /// Area as the project measures it, or nothing if it is not enclosed.
    pub fn area(&self) -> f64 {
        let space = self.measured.as_ref().or(self.enclosure());
        space.map_or(0.0, Enclosure::area)
    }

    /// What plans and tags say of it, line by line.
    pub fn says(&self) -> [String; 3] {
        let area = format!("{:.1} m²", self.area() / 1e6);
        [self.name.clone(), self.number.clone(), area]
    }

    /// Area within the faces of the walls, however the project measures it.
    pub fn floor_area(&self) -> f64 {
        self.enclosure().map_or(0.0, Enclosure::area)
    }

    pub fn perimeter(&self) -> f64 {
        let space = self.measured.as_ref().or(self.enclosure());
        space.map_or(0.0, Enclosure::perimeter)
    }

    /// Within the faces of the walls, and under whatever is over it.
    pub fn volume(&self) -> f64 {
        self.volume
    }
}

/// Height above its level at which rooms look for walls.
const ROOM_HEIGHT: f64 = 100.0;

impl BuildingModel {
    pub fn new(doc: &Document) -> Self {
        let mut model = Self::default();
        model.update(doc, None);
        model
    }

    /// The patterns that faces can have.
    pub fn patterns(&self) -> &crate::Patterns {
        &self.patterns
    }

    pub(crate) fn for_moment(moment: Option<crate::Moment>) -> Self {
        Self {
            moment,
            ..Self::default()
        }
    }

    /// How something stands at the moment this is of, if phases concern it.
    pub fn status_of(&self, doc: &Document, id: ElementId) -> Option<crate::PhaseStatus> {
        self.era.status(doc, id)
    }

    /// Whether an element is there at all, in this phase and these options.
    pub fn includes(&self, doc: &Document, id: ElementId) -> bool {
        self.era.includes(doc, id)
    }

    /// The same for one that is already to hand.
    pub(crate) fn includes_instance(
        &self,
        doc: &Document,
        id: ElementId,
        instance: &crate::model::Instance,
    ) -> bool {
        self.era.includes_instance(doc, id, instance)
    }

    pub fn walls(&self) -> &BTreeMap<ElementId, WallShape> {
        &self.shapes
    }

    /// Floors, roofs and ceilings.
    /// Everything placed from a family with parts, doors and windows included.
    pub fn components(&self) -> &BTreeMap<ElementId, ComponentShape> {
        &self.components
    }

    pub fn shafts(&self) -> &BTreeMap<ElementId, ShaftShape> {
        &self.shafts
    }

    pub fn slabs(&self) -> &BTreeMap<ElementId, SlabShape> {
        &self.slabs
    }

    pub fn rooms(&self) -> &BTreeMap<ElementId, RoomShape> {
        &self.rooms
    }

    /// The outside of the walls on a level, as separate loops round each part.
    pub fn footprint(&self, doc: &Document, level: ElementId) -> Vec<Loop> {
        let Ok(elevation) = doc.elevation(level) else {
            return vec![];
        };
        let height = elevation + ROOM_HEIGHT;
        let walls = self
            .shapes
            .values()
            .filter(|s| s.lowest() <= height && height < s.highest());
        crate::cut::outsides(walls.flat_map(|s| s.barrier(height)))
    }

    /// Every region on a level that a room could fill: those enclosed by walls
    /// and separators, but not the insides of walls. Given a scheme, the same
    /// for its areas, which only their own boundaries enclose.
    pub fn regions_on(
        &self,
        doc: &Document,
        level: ElementId,
        scheme: Option<ElementId>,
    ) -> Vec<Enclosure> {
        if scheme.is_some() {
            let lines = doc.separators(level, scheme).into_iter();
            let lines: Vec<_> = lines.map(|(_, line)| line).collect();
            return crate::regions::enclosures(&lines);
        }
        let Ok(elevation) = doc.elevation(level) else {
            return vec![];
        };
        let height = elevation + ROOM_HEIGHT;
        let walls = self.shapes.iter().filter(|(id, s)| {
            s.lowest() <= height
                && height < s.highest()
                && self.walls.get(id).is_some_and(|w| w.bounding)
        });
        let outlines: Vec<_> = walls.flat_map(|(_, s)| s.barrier(height)).collect();
        let mut lines: Vec<Line2> = outlines
            .iter()
            .flat_map(|o| crate::slab::edges(o))
            .collect();
        lines.extend(
            doc.separators(level, None)
                .into_iter()
                .map(|(_, line)| line),
        );
        let mut found = crate::regions::enclosures(&lines);
        // Where each is, as most are nowhere near.
        let bounds = outlines.iter().map(|o| {
            let grow = |[a, b, c, d]: [f64; 4], p: &Point2| {
                [a.min(p.x), b.min(p.y), c.max(p.x), d.max(p.y)]
            };
            let none = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            o.iter().fold(none, grow)
        });
        let outlines: Vec<_> = bounds.zip(&outlines).collect();
        found.retain(|e| {
            // A point just inside its first edge, which is in a wall if it all is.
            let edge = Line2::new(e.outline[0], e.outline[1]);
            let middle = edge.at(edge.length() / 2.0);
            let (dx, dy) = Ray::of(edge).1;
            let inside = Point2::new(middle.x - dy * 2.0, middle.y + dx * 2.0);
            !outlines.iter().any(|([west, south, east, north], o)| {
                let near =
                    (*west..=*east).contains(&inside.x) && (*south..=*north).contains(&inside.y);
                near && crate::slab::contains(o, inside)
            })
        });
        found
    }

    /// The regions of many levels. Each is worked out by itself, so they are
    /// shared between cores.
    fn regions_by_level(
        &self,
        doc: &Document,
        wanted: Vec<(ElementId, Option<ElementId>)>,
    ) -> BTreeMap<(ElementId, Option<ElementId>), Vec<Enclosure>> {
        let find = |(level, scheme)| ((level, scheme), self.regions_on(doc, level, scheme));
        // Not worth it for a few walls.
        if wanted.len() < 2 || self.shapes.len() < 500 {
            return wanted.into_iter().map(find).collect();
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let share = wanted.len().div_ceil(cores);
        std::thread::scope(|scope| {
            let parts = wanted.chunks(share);
            let parts = parts.map(|part| {
                scope.spawn(move || part.iter().copied().map(find).collect::<Vec<_>>())
            });
            let parts = parts.collect::<Vec<_>>().into_iter();
            parts
                .flat_map(|p| p.join().expect("finding rooms does not panic"))
                .collect()
        })
    }

    /// Works out the rooms on some levels, or on all if `None`.
    fn refresh_rooms(&mut self, doc: &Document, levels: Option<&BTreeSet<ElementId>>) {
        let mut by_level: BTreeMap<_, Vec<ElementId>> = BTreeMap::new();
        for (id, i) in doc.instances() {
            if let crate::model::Shape::Room(room) = &i.shape
                && self.era.includes(doc, id)
            {
                by_level
                    .entry((room.level, room.scheme))
                    .or_default()
                    .push(id);
            }
        }
        let era = &self.era;
        self.rooms
            .retain(|id, _| doc.room(*id).is_ok() && era.includes(doc, *id));
        let sums = doc.room_sums();
        let covers: Vec<_> = match sums.areas_only {
            true => vec![],
            false => self
                .slabs
                .values()
                .map(crate::measure::Cover::new)
                .collect(),
        };
        by_level.retain(|(level, _), _| levels.is_none_or(|l| l.contains(level)));
        let mut regions = self.regions_by_level(doc, by_level.keys().copied().collect());
        for ((level, scheme), rooms) in by_level {
            let inwards = sums.edge != crate::RoomEdge::Finish && scheme.is_none();
            let walls = inwards
                .then(|| crate::loads::barriers(self, doc.elevation(level).unwrap_or_default()));
            let here = regions.remove(&(level, scheme)).unwrap_or_default();
            let mut regions: Vec<_> = here.into_iter().map(Some).collect();
            for id in rooms {
                let (Ok(room), Ok(elevation)) = (doc.room(id), doc.elevation(level)) else {
                    continue;
                };
                let around =
                    |r: &Option<Enclosure>| r.as_ref().is_some_and(|r| r.contains(room.position));
                let held = || {
                    self.rooms.values().any(|other| {
                        other.level == level
                            && other.scheme == scheme
                            && other.id < id
                            && other.enclosure().is_some_and(|e| e.contains(room.position))
                    })
                };
                let space = match regions
                    .iter_mut()
                    .find(|r| around(r))
                    .and_then(Option::take)
                {
                    Some(region) => RoomSpace::Enclosed(region),
                    None if held() => RoomSpace::Taken,
                    None => RoomSpace::Open,
                };
                let bottom = elevation + room.base_offset;
                let top = doc.room_top(room).unwrap_or(elevation);
                let (lids, volume) = match &space {
                    RoomSpace::Enclosed(e) if scheme.is_none() => {
                        crate::measure::lids(e, [bottom, top], &covers)
                    }
                    RoomSpace::Enclosed(e) => (vec![], e.area() * (top - bottom)),
                    _ => (vec![], 0.0),
                };
                let measured = match (&space, &walls) {
                    (RoomSpace::Enclosed(e), Some(walls)) => {
                        Some(self.measured(doc, walls, e, sums.edge))
                    }
                    _ => None,
                };
                let shape = RoomShape {
                    lids,
                    measured,
                    volume,
                    id,
                    name: room.name.clone(),
                    number: room.number.clone(),
                    level,
                    position: room.position,
                    scheme,
                    space,
                    bottom,
                    top,
                };
                self.rooms.insert(id, shape);
            }
        }
    }

    /// The lowest roof above a wall, or failing that the lowest floor or
    /// ceiling, for its top to be attached to.
    pub fn slab_over(&self, wall: ElementId) -> Option<ElementId> {
        let g = &self.walls.get(&wall)?.g;
        let points = [0.25, 0.5, 0.75].map(|part| g.centerline.at(g.length() * part));
        let above = self.slabs.values().filter(|s| {
            s.bottom > g.base_elevation + TOLERANCE
                && points.iter().any(|p| s.underside(*p).is_some())
        });
        above
            .min_by(|a, b| {
                let other = |s: &SlabShape| s.category != Category::Roofs;
                other(a).cmp(&other(b)).then(a.bottom.total_cmp(&b.bottom))
            })
            .map(|s| s.id)
    }

    /// Brings the model up to date and returns the walls and slabs whose shape
    /// may have changed, including any that are gone.
    ///
    /// `changed` is what [`Document::take_changes`] reported, or `None` to
    /// compare everything.
    pub fn update(
        &mut self,
        doc: &Document,
        changed: Option<&BTreeSet<ElementId>>,
    ) -> BTreeSet<ElementId> {
        let era = crate::phase::Era::new(doc, self.moment.as_ref());
        let same = era == self.era;
        self.era = era;
        // Levels, types and the like can reach any wall.
        let contained = changed.filter(|_| same).filter(|ids| {
            ids.iter().all(|id| {
                doc.schedule(*id).is_ok()
                    || doc.view_kind(*id).is_ok()
                    || doc.template(*id).is_ok()
                    || doc.sheet(*id).is_ok()
                    || doc.filter(*id).is_ok()
                    || doc.group(*id).is_ok()
                    || doc.assembly(*id).is_ok()
                    || doc.circuit(*id).is_ok()
                    || doc.workset(*id).is_ok()
                    || doc.is_for_analysis(*id)
                    || doc
                        .instance(*id)
                        .is_ok_and(|i| !matches!(i.shape, crate::model::Shape::Level(_)))
                    || (doc.record(*id).is_err()
                        && (self.walls.contains_key(id)
                            || self.rooms.contains_key(id)
                            || self.shafts.contains_key(id)
                            || self.components.contains_key(id)
                            || self.openings.contains_key(id)
                            || self.grooves.contains_key(id)
                            || self.slabs.contains_key(id)))
            })
        });
        if contained.is_none() {
            self.patterns = doc.patterns();
        }
        let era = self.era.clone();
        let candidate = |id: ElementId| {
            let status = era.includes(doc, id).then(|| era.status(doc, id))?;
            let mut wall = doc.wall_candidate(id)?;
            use crate::PhaseStatus::{Demolished, New};
            wall.leaving = status == Some(Demolished);
            wall.arriving = status == Some(New);
            wall.bounding &= !wall.leaving;
            Some(wall)
        };
        let opening = |id: ElementId| doc.wall_opening(id).filter(|_| era.includes(doc, id));
        let (walls, openings): (Vec<_>, Vec<_>) = match contained {
            Some(ids) => (
                {
                    // What stands on something goes up and down with it.
                    let on = |w: &&std::sync::Arc<Candidate>| {
                        let slabs = [w.attached, w.standing.as_ref().map(|s| s.id)];
                        slabs.into_iter().flatten().any(|id| ids.contains(&id))
                    };
                    let standing = self.walls.values().filter(on).map(|w| w.id);
                    let all: BTreeSet<_> = ids.iter().copied().chain(standing).collect();
                    all.into_iter().map(|id| (id, candidate(id))).collect()
                },
                ids.iter().map(|id| (*id, opening(*id))).collect(),
            ),
            None => {
                let gone = self.walls.keys().filter(|id| doc.wall(**id).is_err());
                let lost = self.openings.keys().filter(|id| doc.opening(**id).is_err());
                let walls = doc.walls().map(|id| (id, candidate(id)));
                let openings = doc.openings().map(|(id, _)| (id, opening(id)));
                (
                    walls.chain(gone.map(|id| (*id, None))).collect(),
                    openings.chain(lost.map(|id| (*id, None))).collect(),
                )
            }
        };

        let mut touched = BTreeSet::new();
        for (id, new) in walls {
            let old = self.walls.get(&id);
            let state = |w: &Candidate| {
                (
                    (w.g, w.slant, w.joins, w.through.clone()),
                    (w.attached, w.over.clone(), w.standing.clone()),
                    w.bounding,
                    (w.curtain, w.glazing.clone(), w.coats, w.layers.clone()),
                    w.fillings.clone(),
                    w.profile.clone(),
                    w.leaving,
                    w.arriving,
                )
            };
            if old.map(|w| state(w)) == new.as_ref().map(state) {
                continue;
            }
            touched.insert(id);
            if let Some(old) = self.walls.remove(&id) {
                touched.extend(self.index.around(&old));
                self.index.remove(&old);
            }
            if let Some(new) = new {
                let new = Arc::new(new);
                self.index.insert(&new);
                self.walls.insert(id, new);
            }
        }
        // A wall that moves near others affects them too, wherever it was before.
        let here: Vec<_> = touched.iter().filter_map(|id| self.walls.get(id)).collect();
        if here.len() < self.walls.len() {
            let around: BTreeSet<_> = here.iter().flat_map(|w| self.index.around(w)).collect();
            touched.extend(around);
        }
        for (id, new) in openings {
            let old = self.openings.get(&id);
            if old == new.as_ref() {
                continue;
            }
            touched.extend(old.map(|(host, _)| *host));
            touched.extend(new.map(|(host, _)| host));
            match new {
                Some(new) => self.openings.insert(id, new),
                None => self.openings.remove(&id),
            };
        }
        let groove = |id: ElementId| doc.wall_groove(id).filter(|_| era.includes(doc, id));
        let grooves: Vec<_> = match contained {
            Some(ids) => ids.iter().map(|id| (*id, groove(*id))).collect(),
            None => {
                let gone = self.grooves.keys().map(|id| (*id, groove(*id)));
                let all = doc.trims().map(|(id, _)| (id, groove(id)));
                gone.chain(all).collect()
            }
        };
        for (id, new) in grooves {
            let old = self.grooves.get(&id);
            if old == new.as_ref() {
                continue;
            }
            touched.extend(old.map(|(host, _)| *host));
            touched.extend(new.map(|(host, _)| host));
            match new {
                Some(new) => self.grooves.insert(id, new),
                None => self.grooves.remove(&id),
            };
        }
        // A shaft can reach any slab.
        let is_in = |id: &ElementId| {
            let through = self.shafts.values().filter_map(|s| s.through);
            through.into_iter().any(|t| t.host == *id)
        };
        let is_shaft =
            |id: &ElementId| self.shafts.contains_key(id) || doc.shaft(*id).is_ok() || is_in(id);
        // Stairs can cut what they go up through.
        let is_shaft = |id: &ElementId| is_shaft(id) || doc.stair(*id).is_ok();
        let holed = contained.is_none_or(|ids| ids.iter().any(is_shaft));
        if holed {
            let shafts = doc.shafts().filter(|s| era.includes(doc, s.id));
            self.shafts = shafts.map(|s| (s.id, s)).collect();
        }
        let slabs: Vec<_> = match contained {
            Some(ids) if !holed => {
                let stop = |s: &&SlabShape| s.joined.is_some_and(|to| ids.contains(&to));
                let joined = self.slabs.values().filter(stop).map(|s| s.id);
                ids.iter().copied().chain(joined).collect()
            }
            _ => {
                let now = doc.instances().map(|(id, _)| id);
                now.filter(|id| doc.slab(*id).is_ok())
                    .chain(self.slabs.keys().copied())
                    .collect()
            }
        };
        let mut covered = false;
        for id in slabs {
            let mut new = doc.trimmed_slab(id).ok().filter(|_| era.includes(doc, id));
            if let Some(slab) = &mut new {
                slab.cut(self.shafts.values());
            }
            if self.slabs.get(&id) == new.as_ref() {
                continue;
            }
            covered = true;
            touched.insert(id);
            match new {
                Some(new) => self.slabs.insert(id, new),
                None => self.slabs.remove(&id),
            };
            let under = self.walls.values().filter(|w| w.attached == Some(id));
            touched.extend(under.map(|w| w.id));
        }
        // Where walls were, and where they are now, are both levels to look at again.
        let heights = |model: &Self| -> Vec<(f64, f64)> {
            let walls = touched.iter().filter_map(|id| model.shapes.get(id));
            let range = |w: &WallShape| (w.lowest(), w.highest());
            walls.map(range).collect()
        };
        let mut ranges = heights(self);
        self.reshape(&touched);
        ranges.extend(heights(self));
        self.refresh_components(doc, contained, &mut touched);
        self.refresh_ground(doc, &mut touched);
        match contained {
            None => self.refresh_rooms(doc, None),
            Some(ids) => {
                let is_room = |id: &&ElementId| {
                    self.rooms.contains_key(id)
                        || doc.instance(**id).is_ok_and(|i| {
                            use crate::model::Shape::{Room, Separator};
                            matches!(i.shape, Room(_) | Separator(_))
                        })
                };
                // What is over a room can be on any level.
                let covered = covered && !self.rooms.is_empty() && !doc.room_sums().areas_only;
                let all = covered || ids.iter().any(|id| is_room(&id));
                let near = |level: &ElementId| {
                    let height = doc.elevation(*level).unwrap_or(f64::NAN) + ROOM_HEIGHT;
                    ranges.iter().any(|(a, b)| *a <= height && height < *b)
                };
                let levels: BTreeSet<_> = doc
                    .levels()
                    .into_iter()
                    .filter(|l| all || near(l))
                    .collect();
                if !levels.is_empty() {
                    self.refresh_rooms(doc, Some(&levels));
                }
            }
        }
        touched
    }

    /// Works out what has been placed from families again, adding what differs
    /// to `touched`.
    fn refresh_components(
        &mut self,
        doc: &Document,
        changed: Option<&BTreeSet<ElementId>>,
        touched: &mut BTreeSet<ElementId>,
    ) {
        let ids: Vec<_> = match changed {
            Some(ids) => {
                // Doors and windows go with their walls.
                let openings = self.openings.iter();
                let hosted = openings.filter(|(_, (host, _))| touched.contains(host));
                let hosted = hosted.map(|(id, _)| *id);
                let walls = touched.iter().copied();
                let mut all: BTreeSet<_> = ids.iter().copied().chain(hosted).chain(walls).collect();
                let mut trimmed: Vec<ElementId> = vec![];
                for id in ids {
                    let was_trim = self.components.get(id).is_some_and(|c| {
                        matches!(c.category, Category::WallSweeps | Category::WallReveals)
                    });
                    trimmed.extend(self.supports.get(id).filter(|_| was_trim));
                    trimmed.extend(doc.trimmed_wall(*id).map(|(wall, _)| wall));
                    let structural = doc.structural(*id).ok();
                    let railed = || doc.railing_host(*id).ok().flatten();
                    match structural.and_then(|s| s.host()).or_else(railed) {
                        Some(host) => self.supports.insert(*id, host),
                        None => self.supports.remove(id),
                    };
                }
                // Those that go on round a corner meet each other there.
                if !trimmed.is_empty() {
                    let beside = doc.trims().filter(|(_, t)| {
                        let mut walls = trimmed.iter();
                        walls.any(|w| *w == t.wall || doc.walls_may_meet(*w, t.wall))
                    });
                    all.extend(beside.map(|(id, _)| id));
                }
                let datum = |id: &ElementId| {
                    use crate::model::Shape::{Grid, Plane};
                    let found = doc.instance(*id);
                    found.is_ok_and(|i| matches!(i.shape, Grid(_) | Plane(_)))
                };
                if ids.iter().any(datum) {
                    let lines = doc.model_lines().map(|(id, _)| id);
                    let lines = lines.chain(doc.model_texts().map(|(id, _)| id));
                    let on =
                        |id: &ElementId| doc.datum_under(*id).is_some_and(|d| ids.contains(&d));
                    all.extend(lines.filter(on));
                }
                // Beams stop at columns and at each other.
                let holds = |id: &ElementId| {
                    use crate::structure::Structural::{Beam, Connection, Post};
                    let was = self.components.get(id).is_some_and(|c| {
                        matches!(
                            c.category,
                            Category::StructuralFraming
                                | Category::StructuralColumns
                                | Category::Connections
                        )
                    });
                    let now = doc.structural(*id);
                    was || now.is_ok_and(|s| matches!(s, Beam(_) | Post(_) | Connection(_)))
                };
                if ids.iter().any(holds) {
                    let held = self.components.values().filter(|c| {
                        matches!(
                            c.category,
                            Category::StructuralFraming | Category::BeamSystems
                        )
                    });
                    all.extend(held.map(|c| c.id));
                }
                if !self.supports.is_empty() {
                    loop {
                        let resting = self.supports.iter();
                        let resting =
                            resting.filter(|(id, h)| all.contains(h) && !all.contains(id));
                        let more: Vec<_> = resting.map(|(id, _)| *id).collect();
                        if more.is_empty() {
                            break;
                        }
                        all.extend(more);
                    }
                }
                // Fittings are where runs meet, so one that changes can alter others.
                let was_run = |id: &ElementId| {
                    let old = self.components.get(id);
                    old.is_some_and(|c| c.category.is_run()) || doc.run(*id).is_ok()
                };
                if ids.iter().any(was_run) {
                    let runs = self.components.values().filter(|c| c.category.is_run());
                    all.extend(runs.map(|c| c.id));
                }
                all.into_iter().collect()
            }
            None => {
                self.supports = doc.supported().chain(doc.railed()).collect();
                let placed = doc.instances().filter(|(_, i)| {
                    use crate::model::Shape::{
                        Component, Line, Opening, Railing, Run, Site, Stair, Structural, Text, Wall,
                    };
                    matches!(
                        i.shape,
                        Component(_)
                            | Line(_)
                            | Opening(_)
                            | Railing(_)
                            | Stair(_)
                            | Structural(_)
                            | Run(_)
                            | Site(_)
                            | Text(_)
                            | Wall(_)
                    )
                });
                let placed = placed.map(|(id, _)| id);
                placed.chain(self.components.keys().copied()).collect()
            }
        };
        // Most edits touch nothing that came from a family.
        let mut built = None;
        let mut network = None;
        for id in ids {
            let new = match self.shapes.get(&id) {
                None if doc.run(id).is_ok() => {
                    let network = network.get_or_insert_with(|| {
                        crate::services::Network::new(doc, |id| self.era.includes(doc, id))
                    });
                    let there = self.era.includes(doc, id);
                    there.then(|| doc.run_shape(id, network)).flatten()
                }
                Some(wall) if wall.is_leaning() => Some(crate::slant::slanted(id, wall)),
                Some(wall) => wall
                    .curtain
                    .map(|grid| crate::curtain::curtain(id, wall, &grid, doc.frame_coat(id))),
                None if let Some((host, o)) = self.openings.get(&id)
                    && !o.has_parts =>
                {
                    let wall = self.shapes.get(host).filter(|w| w.is_leaning());
                    let filling = wall.and_then(|w| crate::slant::filling(w, o));
                    // Its family may say how plans show it, and no more.
                    let family = doc.family_of(id).ok();
                    match family.is_some_and(|f| doc.has_own_symbol(f)) {
                        true => {
                            let built = built.get_or_insert_with(|| crate::family::Built::new(doc));
                            let there = self.era.includes(doc, id);
                            let drawn = there.then(|| doc.component_shape(id, built)).flatten();
                            drawn.map(|drawn| ComponentShape {
                                prisms: filling.map_or(vec![], |f| f.prisms),
                                ..drawn
                            })
                        }
                        false => filling,
                    }
                }
                None if doc.trim(id).is_ok() => {
                    let there = self.era.includes(doc, id);
                    let wall = |id: ElementId| self.shapes.get(&id).cloned();
                    there.then(|| doc.trim_shape(id, &wall)).flatten()
                }
                None => {
                    let built = built.get_or_insert_with(|| crate::family::Built::new(doc));
                    let there = self.era.includes(doc, id);
                    there.then(|| doc.component_shape(id, built)).flatten()
                }
            };
            if self.components.get(&id) == new.as_ref() {
                continue;
            }
            touched.insert(id);
            match new {
                Some(new) => self.components.insert(id, new),
                None => self.components.remove(&id),
            };
        }
    }

    /// Digs all ground out again if there is any, and what it is dug out for or
    /// the ground itself has changed.
    fn refresh_ground(&mut self, doc: &Document, touched: &mut BTreeSet<ElementId>) {
        let ground = |c: &&ComponentShape| {
            matches!(c.category, Category::Topography | Category::GroundAreas)
        };
        let all: Vec<_> = self
            .components
            .values()
            .filter(ground)
            .map(|c| c.id)
            .collect();
        self.dug.retain(|id, _| self.components.contains_key(id));
        if all.is_empty() {
            return;
        }
        let diggers = self.diggers();
        let same = diggers == self.diggers;
        self.diggers = diggers;
        for id in all {
            // Areas of ground follow the ground.
            let under = doc.site(id).ok().and_then(|s| s.terrain());
            if same && !touched.contains(&id) && !under.is_some_and(|t| touched.contains(&t)) {
                continue;
            }
            let Some((shape, dug)) = doc.site_shape(id, &self.diggers) else {
                continue;
            };
            self.dug.insert(id, dug);
            if self.components.get(&id) != Some(&shape) {
                self.components.insert(id, shape);
                touched.insert(id);
            }
        }
    }

    /// Takes out whatever is to be hidden, noting what that was.
    pub(crate) fn leave_out(
        &mut self,
        hides: &dyn Fn(&ElementId) -> bool,
        gone: &mut BTreeSet<ElementId>,
    ) {
        let mut keep = |id: &ElementId| {
            let hidden = hides(id);
            if hidden {
                gone.insert(*id);
            }
            !hidden
        };
        self.shapes.retain(|id, _| keep(id));
        self.slabs.retain(|id, _| keep(id));
        self.components.retain(|id, _| keep(id));
        for (id, wall) in &mut self.shapes {
            for opening in wall.openings.iter_mut().filter(|o| hides(&o.id)) {
                // The hole stays, with nothing in it.
                if opening.design.take().is_some() {
                    gone.insert(*id);
                }
            }
        }
    }

    pub(crate) fn set_divided(&mut self, host: ElementId) {
        self.slabs.remove(&host);
        if let Some(wall) = self.shapes.get_mut(&host) {
            wall.role = Role::Divided;
        }
    }

    pub(crate) fn add_wall_part(&mut self, id: ElementId, wall: WallShape) {
        self.shapes.insert(id, wall);
    }

    pub(crate) fn add_slab_part(&mut self, id: ElementId, slab: SlabShape) {
        self.slabs.insert(id, slab);
    }

    /// How much of some ground was dug out, in cubic millimetres.
    pub fn dug_from(&self, terrain: ElementId) -> f64 {
        self.dug.get(&terrain).copied().unwrap_or_default()
    }

    fn reshape(&mut self, touched: &BTreeSet<ElementId>) {
        let walls: Vec<_> = touched.iter().filter_map(|id| self.walls.get(id)).collect();
        let join = |walls: &[&Arc<Candidate>]| -> Vec<_> {
            let shape = |wall: &Candidate| {
                let mut shape = shape(wall, |p| self.index.near(p, wall));
                shape.crossings = crossings(wall, &shape, self.index.beside(wall));
                shape
            };
            walls.iter().map(|wall| (wall.id, shape(wall))).collect()
        };
        // Each wall is worked out by itself, so large models are shared between cores.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let share = walls.len().div_ceil(cores).max(500);
        let mut made: BTreeMap<_, WallShape> = if walls.len() <= share {
            join(&walls).into_iter().collect()
        } else {
            std::thread::scope(|scope| {
                let parts = walls.chunks(share).map(|part| scope.spawn(|| join(part)));
                let parts = parts.collect::<Vec<_>>().into_iter();
                parts
                    .flat_map(|p| p.join().expect("joining walls does not panic"))
                    .collect()
            })
        };
        for (id, shape) in &mut made {
            let wall = &self.walls[id];
            if let Some(profile) = &wall.profile {
                shape.cut_to(profile);
            }
            let whole = wall.over.as_deref();
            if let Some(slab) = whole.or_else(|| self.slabs.get(&wall.attached?)) {
                shape.follow(slab);
            }
            if let Some(slab) = &self.walls[id].standing {
                shape.stand_on(slab);
            }
        }
        for (host, opening) in self.openings.values() {
            if let Some(shape) = made.get_mut(host) {
                shape.openings.push(*opening);
            }
        }
        for (host, groove) in self.grooves.values() {
            if let Some(shape) = made.get_mut(host) {
                shape.add_groove(*groove);
            }
        }
        for id in touched {
            match made.remove(id) {
                Some(shape) => self.shapes.insert(*id, shape),
                None => self.shapes.remove(id),
            };
        }
    }
}

impl Document {
    /// A door or window with the wall it is in.
    fn wall_opening(&self, id: ElementId) -> Option<(ElementId, WallOpening)> {
        let o = self.opening(id).ok()?;
        let size = self.size_of(id).ok()?;
        let bottom = self.elevation(id).ok()?;
        let opening = WallOpening {
            id,
            category: self.category(id).ok()?,
            design: self.design_of(self.family_of(id).ok()?),
            from: o.along - size.width / 2.0,
            to: o.along + size.width / 2.0,
            bottom,
            top: bottom + size.height,
            opens_out: o.opens_out,
            hinge_far: o.hinge_far,
            has_parts: self.has_solids(self.family_of(id).ok()?),
            coats: self.opening_coats(self.type_of(id).ok()?),
            make: self.opening_make(self.type_of(id).ok()?),
        };
        Some((o.host, opening))
    }

    pub(crate) fn walls(&self) -> impl Iterator<Item = ElementId> {
        self.instances()
            .filter(|(_, i)| matches!(i.shape, crate::model::Shape::Wall(_)))
            .map(|(id, _)| id)
    }

    /// What the top of a wall follows, if that is a roof that stops at another.
    fn roof_over(&self, wall: ElementId) -> Option<Box<SlabShape>> {
        let roof = self.wall(wall).ok()?.attached?;
        self.slab(roof).ok()?.joined?;
        self.uncut_slab(roof).ok().map(Box::new)
    }

    /// What a wall's foot follows: a roof, floor or ceiling, or the ground.
    fn standing_shape(&self, id: ElementId) -> Option<SlabShape> {
        self.uncut_slab(id).ok().or_else(|| self.ground_slab(id))
    }

    fn wall_candidate(&self, id: ElementId) -> Option<Candidate> {
        let layers = self.made_of(self.type_of(id).ok()?);
        let standing = self.wall(id).ok()?.standing;
        let standing = standing.and_then(|s| self.standing_shape(s));
        Some(Candidate {
            coats: crate::material::coats(&layers),
            layers,
            standing: standing.map(Box::new),
            over: self.roof_over(id),
            ..self.plain_candidate(id)?
        })
    }

    /// Without what it is made of, which makes no difference to its neighbours.
    fn plain_candidate(&self, id: ElementId) -> Option<Candidate> {
        let g = self.wall_geometry(id).ok()?;
        // Mid-transaction, a wall may be briefly impossible.
        let wall = self.wall(id).ok()?;
        let type_id = self.type_of(id).ok()?;
        let (attached, bounding) = (wall.attached, wall.room_bounding);
        (g.length() > 0.0).then_some(Candidate {
            id,
            g,
            attached,
            over: None,
            standing: None,
            profile: wall.profile.clone(),
            bounding,
            joins: wall.joins,
            through: wall.through.clone(),
            curtain: self.curtain_grid(type_id),
            glazing: wall.glazing.clone(),
            fillings: self.fillings(wall.glazing.as_deref()),
            coats: [None; 2],
            layers: Layers::default(),
            slant: wall.slant.tan(),
            leaving: false,
            arriving: false,
        })
    }

    /// Which of two walls runs through the other, if they cross so that one does.
    pub fn runs_through(&self, [a, b]: [ElementId; 2]) -> Option<ElementId> {
        let [a, b] = [self.wall_candidate(a)?, self.wall_candidate(b)?];
        match (a.crossed_by(&b), b.crossed_by(&a)) {
            (None, Some(_)) => Some(a.id),
            (Some(_), None) => Some(b.id),
            _ => None,
        }
    }

    /// Every wall after joining. Use this rather than [`Self::wall_shape`] for
    /// more than a few walls, or a [`BuildingModel`] to follow changes.
    pub fn wall_shapes(&self) -> BTreeMap<ElementId, WallShape> {
        BuildingModel::new(self).shapes
    }

    /// One wall after joining its neighbours.
    pub fn wall_shape(&self, wall: ElementId) -> Result<WallShape> {
        let layers = self.made_of(self.type_of(wall)?);
        let wall = Candidate {
            id: wall,
            g: self.wall_geometry(wall)?,
            attached: self.attached_to(wall)?,
            over: self.roof_over(wall),
            standing: self
                .stands_on(wall)?
                .and_then(|s| Some(Box::new(self.standing_shape(s)?))),
            profile: self.wall(wall)?.profile.clone(),
            bounding: self.wall(wall)?.room_bounding,
            coats: crate::material::coats(&layers),
            layers,
            joins: self.wall(wall)?.joins,
            through: self.wall(wall)?.through.clone(),
            curtain: self.curtain_grid(self.type_of(wall)?),
            glazing: self.wall(wall)?.glazing.clone(),
            fillings: self.fillings(self.wall(wall)?.glazing.as_deref()),
            slant: self.wall(wall)?.slant.tan(),
            leaving: false,
            arriving: false,
        };
        let mut near: Vec<_> = self
            .walls()
            .filter_map(|id| self.plain_candidate(id))
            .collect();
        near.retain(|o| overlaps(o, &wall));
        let mut shape = shape(&wall, |_| near.iter().collect());
        shape.crossings = crossings(&wall, &shape, near.iter());
        if let Some(profile) = &wall.profile {
            shape.cut_to(profile);
        }
        let over = wall.over.as_deref().cloned();
        let over = over.or_else(|| self.slab_shape(wall.attached?).ok());
        if let Some(slab) = over {
            shape.follow(&slab);
        }
        if let Some(slab) = &wall.standing {
            shape.stand_on(slab);
        }
        let own = self.openings().filter(|(_, o)| o.host == wall.id);
        let own = own.filter_map(|(id, _)| self.wall_opening(id));
        shape.openings = own.map(|(_, opening)| opening).collect();
        let own = self.trims().filter(|(_, t)| t.wall == wall.id);
        let own = own.filter_map(|(id, _)| self.wall_groove(id));
        own.for_each(|(_, groove)| shape.add_groove(groove));
        Ok(shape)
    }
}
