//! The ground that a building stands on, the edge of its land, and ways to
//! walk through it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use serde::{Deserialize, Serialize};

use crate::dig::Digger;
use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::link::Link;
use crate::model::Shape;
use crate::slab::{check_loops, contains, edges, signed_area};
use crate::stair::prism;
use crate::transaction::{Transaction, check_points};
use crate::transform::Transform;
use crate::{
    BuildingModel, BuiltIn, Category, Color, ComponentShape, Document, ElementId, Error, Line2,
    LocationLine, Loop, Point2, Prism, Result, Texture, Value, WallExtent, WallPlacement,
};

/// Ground: an outline with heights measured here and there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Terrain {
    pub level: ElementId,
    /// Added to every height.
    pub offset: f64,
    pub outline: Loop,
    /// Places with their heights above the level.
    pub spots: Vec<(Point2, f64)>,
    pub depth: f64,
    /// Height between one contour and the next.
    pub interval: f64,
    /// Whether floors and foundations in it are dug out.
    #[serde(default = "yes")]
    pub dug: bool,
}

fn yes() -> bool {
    true
}

/// A plain block, for trying out the shape of a building.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Mass {
    pub level: ElementId,
    pub offset: f64,
    pub outline: Loop,
    pub height: f64,
    /// How wide the top is beside the bottom, about the middle.
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    pub top: f64,
}

fn whole() -> f64 {
    1.0
}

fn is_whole(top: &f64) -> bool {
    *top == 1.0
}

impl Mass {
    /// Its outline some way up, from 0 at the foot to 1 at the top.
    fn outline_at(&self, share: f64) -> Loop {
        let o = crate::dig::centre(&self.outline);
        let by = 1.0 + (self.top - 1.0) * share.clamp(0.0, 1.0);
        let scaled = |p: &Point2| Point2::new(o.x + (p.x - o.x) * by, o.y + (p.y - o.y) * by);
        self.outline.iter().map(scaled).collect()
    }

    fn volume(&self) -> f64 {
        let area = signed_area(&self.outline).abs();
        area * self.height * (1.0 + self.top + self.top * self.top) / 3.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Site {
    Terrain(Terrain),
    Mass(Mass),
    /// Another project, shown as it is in its own file.
    Link(Link),
    /// The edge of the land that belongs to the project.
    Property {
        level: ElementId,
        outline: Loop,
        /// The sides it was made from, if it was made from a table of them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sides: Vec<Course>,
    },
    /// The shortest way to walk between two places.
    Travel {
        level: ElementId,
        points: Vec<Point2>,
    },
    /// Part of some ground that is of another material.
    Region {
        terrain: ElementId,
        level: ElementId,
        outline: Loop,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<ElementId>,
    },
    /// A line across some ground, by which the height of each contour that it
    /// crosses is written.
    Labels {
        terrain: ElementId,
        level: ElementId,
        /// Its two ends.
        ends: Vec<Point2>,
    },
}

const BLOCK: Color = Color {
    r: 205,
    g: 190,
    b: 225,
};

/// Areas of ground of no material in particular.
const REGION: Color = Color {
    r: 200,
    g: 180,
    b: 140,
};

const EARTH: Color = Color {
    r: 150,
    g: 160,
    b: 110,
};

pub(crate) const GROUND_BUILT_INS: &[BuiltIn] = &[
    BuiltIn::Level,
    BuiltIn::HeightOffset,
    BuiltIn::GroundDepth,
    BuiltIn::Excavated,
    BuiltIn::Excavation,
    BuiltIn::ContourInterval,
    BuiltIn::Area,
    BuiltIn::Volume,
    BuiltIn::Mark,
    BuiltIn::Comments,
    BuiltIn::PhaseCreated,
    BuiltIn::PhaseDemolished,
];
pub(crate) const AREA_BUILT_INS: &[BuiltIn] = &[
    BuiltIn::GroundMaterial,
    BuiltIn::Area,
    BuiltIn::Perimeter,
    BuiltIn::Mark,
    BuiltIn::Comments,
];
pub(crate) const LABEL_BUILT_INS: &[BuiltIn] = &[BuiltIn::Comments];
pub(crate) const LINK_BUILT_INS: &[BuiltIn] = &[
    BuiltIn::Level,
    BuiltIn::HeightOffset,
    BuiltIn::Rotation,
    BuiltIn::Comments,
];
pub(crate) const MASS_BUILT_INS: &[BuiltIn] = &[
    BuiltIn::Level,
    BuiltIn::HeightOffset,
    BuiltIn::MassHeight,
    BuiltIn::TopSize,
    BuiltIn::Area,
    BuiltIn::GrossFloorArea,
    BuiltIn::Volume,
    BuiltIn::Perimeter,
    BuiltIn::Mark,
    BuiltIn::Comments,
    BuiltIn::PhaseCreated,
    BuiltIn::PhaseDemolished,
];
pub(crate) const PROPERTY_BUILT_INS: &[BuiltIn] = &[
    BuiltIn::Level,
    BuiltIn::Area,
    BuiltIn::Perimeter,
    BuiltIn::Mark,
    BuiltIn::Comments,
];
pub(crate) const TRAVEL_BUILT_INS: &[BuiltIn] = &[
    BuiltIn::Level,
    BuiltIn::Length,
    BuiltIn::WalkingTime,
    BuiltIn::Comments,
];

/// Millimetres walked in a second.
const PACE: f64 = 1350.0;

type Corner = (Point2, f64);

/// Twice the area of a triangle, positive if it runs anticlockwise.
fn turn(a: Point2, b: Point2, c: Point2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Joins points up into triangles, none of which has another point in the
/// circle through its corners (Bowyer and Watson's method).
fn triangulate(points: &[Point2]) -> Vec<[usize; 3]> {
    let range = |of: fn(&Point2) -> f64| {
        let values = || points.iter().map(of);
        (
            values().fold(f64::MAX, f64::min),
            values().fold(f64::MIN, f64::max),
        )
    };
    let ((x0, x1), (y0, y1)) = (range(|p| p.x), range(|p| p.y));
    let size = (x1 - x0).max(y1 - y0).max(1.0);
    let middle = Point2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    // Measured from the middle, or the sums below lose their precision.
    let mut all: Vec<Point2> = points
        .iter()
        .map(|p| Point2::new((p.x - middle.x) / size, (p.y - middle.y) / size))
        .collect();
    let count = all.len();
    all.extend([(-30.0, -30.0), (30.0, -30.0), (0.0, 30.0)].map(|(x, y)| Point2::new(x, y)));
    let mut triangles = vec![[count, count + 1, count + 2]];
    for i in 0..count {
        let p = all[i];
        let inside = |t: &[usize; 3]| {
            let [a, b, c] = t.map(|i| (all[i].x - p.x, all[i].y - p.y));
            let square = |v: (f64, f64)| v.0 * v.0 + v.1 * v.1;
            let sum = square(a) * (b.0 * c.1 - c.0 * b.1) - square(b) * (a.0 * c.1 - c.0 * a.1)
                + square(c) * (a.0 * b.1 - b.0 * a.1);
            sum > 1e-14
        };
        let (bad, good): (Vec<_>, Vec<_>) = triangles.into_iter().partition(inside);
        triangles = good;
        let sides: Vec<_> = bad
            .iter()
            .flat_map(|[a, b, c]| [(*a, *b), (*b, *c), (*c, *a)])
            .collect();
        for (a, b) in &sides {
            if !sides.contains(&(*b, *a)) && turn(all[*a], all[*b], p) > 1e-14 {
                triangles.push([*a, *b, i]);
            }
        }
    }
    triangles.retain(|t| t.iter().all(|i| *i < count));
    triangles
}

impl Terrain {
    /// Height at a place, going by the spots around it.
    fn estimate(&self, at: Point2) -> f64 {
        let (mut total, mut sum) = (0.0, 0.0);
        for (p, height) in &self.spots {
            let away = Line2::new(*p, at).length();
            if away < 1.0 {
                return *height;
            }
            let weight = 1.0 / (away * away);
            total += weight;
            sum += weight * height;
        }
        if total > 0.0 { sum / total } else { 0.0 }
    }

    /// The surface, as triangles with heights above the level.
    pub fn surface(&self) -> Vec<[Corner; 3]> {
        let length: f64 = edges(&self.outline).map(|e| e.length()).sum();
        // Closer together along the edge, so that triangles follow it.
        let step = (length / 80.0).max(500.0);
        let mut corners: Vec<Corner> = vec![];
        let mut add = |p: Point2, height: f64| {
            if !corners
                .iter()
                .any(|(q, _)| Line2::new(*q, p).length() < 10.0)
            {
                corners.push((p, height + self.offset));
            }
        };
        let within = self.spots.iter().filter(|(p, _)| {
            contains(&self.outline, *p)
                || edges(&self.outline).any(|e| Line2::new(e.nearest(*p), *p).length() < 10.0)
        });
        for (p, height) in within {
            add(*p, *height);
        }
        for edge in edges(&self.outline) {
            // Straight from one height to the next where they are on the edge.
            let on = self.spots.iter();
            let on = on.filter(|(p, _)| Line2::new(edge.nearest(*p), *p).length() < 10.0);
            let mut known: Vec<_> = on.map(|(p, z)| (edge.distance_along(*p), *z)).collect();
            known.sort_by(|a, b| a.0.total_cmp(&b.0));
            let count = (edge.length() / step).ceil().max(1.0);
            for i in 0..count as u32 {
                let along = edge.length() * f64::from(i) / count;
                let p = edge.at(along);
                let between = known
                    .windows(2)
                    .find(|w| w[0].0 - 1.0 <= along && along <= w[1].0 + 1.0);
                let height = match between {
                    Some([a, b]) if b.0 - a.0 > 1.0 => {
                        a.1 + (b.1 - a.1) * ((along - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
                    }
                    _ => self.estimate(p),
                };
                add(p, height);
            }
        }
        let points: Vec<_> = corners.iter().map(|(p, _)| *p).collect();
        let triangles = triangulate(&points).into_iter();
        let triangles = triangles.map(|t| t.map(|i| corners[i]));
        triangles
            .filter(|[a, b, c]| {
                let middle =
                    Point2::new((a.0.x + b.0.x + c.0.x) / 3.0, (a.0.y + b.0.y + c.0.y) / 3.0);
                contains(&self.outline, middle) && turn(a.0, b.0, c.0) > 1.0
            })
            .collect()
    }

    fn check(&self) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        check_loops(std::slice::from_ref(&self.outline))?;
        let places: Vec<_> = self.spots.iter().map(|(p, _)| *p).collect();
        check_points(&places)?;
        let heights = self.spots.iter().map(|(_, z)| *z);
        if !heights.chain([self.offset]).all(f64::is_finite) || self.spots.len() > 5000 {
            return invalid("ground needs real heights, and no more than 5000 of them");
        }
        let usable = |v: f64| v.is_finite() && v >= MIN_SIZE;
        match usable(self.depth) && usable(self.interval) {
            true => Ok(()),
            false => invalid("the depth of ground and its contours must be positive"),
        }
    }
}

/// The height of a triangle at a place, if it is over it.
fn height_on(triangle: &[Corner; 3], at: Point2) -> Option<f64> {
    let [a, b, c] = triangle;
    let whole = turn(a.0, b.0, c.0);
    let parts = [turn(b.0, c.0, at), turn(c.0, a.0, at), turn(a.0, b.0, at)];
    let inside = parts.iter().all(|p| *p >= -1e-9 * whole);
    inside.then(|| (parts[0] * a.1 + parts[1] * b.1 + parts[2] * c.1) / whole)
}

/// The height of the plane of a triangle at a place, over it or not.
fn height_on_plane(triangle: &[Corner; 3], at: Point2) -> Option<f64> {
    let [a, b, c] = triangle;
    let whole = turn(a.0, b.0, c.0);
    if whole.abs() < 1e-9 {
        return None;
    }
    let parts = [turn(b.0, c.0, at), turn(c.0, a.0, at), turn(a.0, b.0, at)];
    Some((parts[0] * a.1 + parts[1] * b.1 + parts[2] * c.1) / whole)
}

/// What of an outline is inside a triangle.
fn clip_to_triangle(outline: &[Point2], triangle: &[Point2; 3]) -> Vec<Point2> {
    let way = turn(triangle[0], triangle[1], triangle[2]).signum();
    let mut kept = outline.to_vec();
    for i in 0..3 {
        let (p, q) = (triangle[i], triangle[(i + 1) % 3]);
        let inside = |v: Point2| turn(p, q, v) * way >= 0.0;
        let all = std::mem::take(&mut kept);
        for (j, &v) in all.iter().enumerate() {
            let w = all[(j + 1) % all.len()];
            let (vi, wi) = (inside(v), inside(w));
            if vi {
                kept.push(v);
            }
            if vi != wi {
                let (dv, dw) = (turn(p, q, v), turn(p, q, w));
                let t = dv / (dv - dw);
                kept.push(Point2::new(v.x + (w.x - v.x) * t, v.y + (w.y - v.y) * t));
            }
        }
        if kept.is_empty() {
            break;
        }
    }
    kept
}

/// Where two lines cross, if they do.
fn crossing(one: Line2, other: Line2) -> Option<Point2> {
    let (p, r) = (
        one.start,
        (one.end.x - one.start.x, one.end.y - one.start.y),
    );
    let (q, s) = (
        other.start,
        (other.end.x - other.start.x, other.end.y - other.start.y),
    );
    let across = r.0 * s.1 - r.1 * s.0;
    if across.abs() < 1e-9 {
        return None;
    }
    let (dx, dy) = (q.x - p.x, q.y - p.y);
    let t = (dx * s.1 - dy * s.0) / across;
    let u = (dx * r.1 - dy * r.0) / across;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u))
        .then(|| Point2::new(p.x + r.0 * t, p.y + r.1 * t))
}

/// Lines where a surface is at whole multiples of an interval.
fn contours(surface: &[[Corner; 3]], interval: f64) -> Vec<Line2> {
    let mut lines = vec![];
    for triangle in surface {
        let heights = triangle.map(|(_, z)| z);
        let low = heights.iter().copied().fold(f64::MAX, f64::min);
        let high = heights.iter().copied().fold(f64::MIN, f64::max);
        let first = (low / interval).ceil() as i64;
        let last = (high / interval).floor() as i64;
        for n in first..=last.min(first + 500) {
            // A hair up, so that corners exactly on it are to one side.
            let z = n as f64 * interval + 1e-6;
            let mut ends = vec![];
            for i in 0..3 {
                let ((p, a), (q, b)) = (triangle[i], triangle[(i + 1) % 3]);
                if (a < z) != (b < z) {
                    let t = (z - a) / (b - a);
                    ends.push(Point2::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t));
                }
            }
            if let [a, b] = ends[..]
                && Line2::new(a, b).length() >= MIN_SIZE
            {
                lines.push(Line2::new(a, b));
            }
        }
    }
    lines
}

impl Site {
    pub fn level(&self) -> ElementId {
        match self {
            Self::Terrain(terrain) => terrain.level,
            Self::Mass(mass) => mass.level,
            Self::Link(link) => link.level,
            Self::Property { level, .. }
            | Self::Travel { level, .. }
            | Self::Region { level, .. }
            | Self::Labels { level, .. } => *level,
        }
    }

    /// The ground that it is part of, or on.
    pub fn terrain(&self) -> Option<ElementId> {
        match self {
            Self::Region { terrain, .. } | Self::Labels { terrain, .. } => Some(*terrain),
            _ => None,
        }
    }

    pub fn level_mut(&mut self) -> &mut ElementId {
        match self {
            Self::Terrain(terrain) => &mut terrain.level,
            Self::Mass(mass) => &mut mass.level,
            Self::Link(link) => &mut link.level,
            Self::Property { level, .. }
            | Self::Travel { level, .. }
            | Self::Region { level, .. }
            | Self::Labels { level, .. } => level,
        }
    }

    pub fn category(&self) -> Category {
        match self {
            Self::Terrain(_) => Category::Topography,
            Self::Mass(_) => Category::Mass,
            Self::Link(link) if crate::is_cloud(&link.path) => Category::PointClouds,
            Self::Link(_) => Category::Links,
            Self::Property { .. } => Category::PropertyLines,
            Self::Travel { .. } => Category::PathsOfTravel,
            Self::Region { .. } => Category::GroundAreas,
            Self::Labels { .. } => Category::ContourLabels,
        }
    }

    pub fn points(&self) -> &[Point2] {
        match self {
            Self::Terrain(terrain) => &terrain.outline,
            Self::Mass(mass) => &mass.outline,
            Self::Link(link) => std::slice::from_ref(&link.position),
            Self::Property { outline, .. } => outline,
            Self::Travel { points, .. } => points,
            Self::Region { outline, .. } => outline,
            Self::Labels { ends, .. } => ends,
        }
    }

    pub fn transform(&mut self, by: &Transform) {
        match self {
            Self::Terrain(terrain) => {
                let spots = terrain.spots.iter_mut().map(|(p, _)| p);
                for p in terrain.outline.iter_mut().chain(spots) {
                    *p = by.apply(*p);
                }
            }
            Self::Link(link) => {
                by.carry(&mut link.position, &mut link.rotation, &mut link.mirrored);
            }
            Self::Mass(Mass {
                outline: points, ..
            })
            | Self::Property {
                outline: points, ..
            }
            | Self::Region {
                outline: points, ..
            }
            | Self::Labels { ends: points, .. }
            | Self::Travel { points, .. } => {
                for p in points {
                    *p = by.apply(*p);
                }
            }
        }
    }

    pub fn check(&self) -> Result<()> {
        match self {
            Self::Terrain(terrain) => terrain.check(),
            Self::Mass(mass) => {
                check_loops(std::slice::from_ref(&mass.outline))?;
                if !(0.01..=10.0).contains(&mass.top) {
                    return Err(Error::InvalidValue(
                        "the top must be from 1% to 1000%".into(),
                    ));
                }
                match mass.offset.is_finite() && mass.height.is_finite() && mass.height >= MIN_SIZE
                {
                    true => Ok(()),
                    false => Err(Error::InvalidValue("a mass needs a height".into())),
                }
            }
            Self::Link(link) => {
                check_points(&[link.position])?;
                let sound = link.offset.is_finite() && link.rotation.is_finite();
                match sound && !link.path.is_empty() {
                    true => Ok(()),
                    false => Err(Error::InvalidValue(
                        "a link needs a file and a place".into(),
                    )),
                }
            }
            Self::Property { outline, .. } | Self::Region { outline, .. } => {
                check_loops(std::slice::from_ref(outline))
            }
            Self::Labels { ends, .. } => {
                check_points(ends)?;
                match ends.len() == 2 && Line2::new(ends[0], ends[1]).length() >= MIN_SIZE {
                    true => Ok(()),
                    false => Err(Error::InvalidValue(
                        "a line of labels needs two ends".into(),
                    )),
                }
            }
            Self::Travel { points, .. } => {
                check_points(points)?;
                match points.len() >= 2 {
                    true => Ok(()),
                    false => Err(Error::InvalidValue("that way leads nowhere".into())),
                }
            }
        }
    }

    /// Height above its level.
    pub fn offset(&self) -> f64 {
        match self {
            Self::Terrain(terrain) => terrain.offset,
            Self::Mass(mass) => mass.offset,
            Self::Link(link) => link.offset,
            _ => 0.0,
        }
    }
}

impl Document {
    pub(crate) fn site(&self, id: ElementId) -> Result<&Site> {
        match &self.instance(id)?.shape {
            Shape::Site(site) => Ok(site),
            _ => Err(wrong_kind(id, "part of the site")),
        }
    }

    fn terrain(&self, id: ElementId) -> Result<&Terrain> {
        match self.site(id)? {
            Site::Terrain(terrain) => Ok(terrain),
            _ => Err(wrong_kind(id, "piece of ground")),
        }
    }

    /// The highest ground at a place.
    pub fn ground_under(&self, at: Point2) -> Option<ElementId> {
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Site(Site::Terrain(_)) => Some((id, self.ground_at(id, at)?)),
            _ => None,
        });
        all.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id)
    }

    /// The sides of a property line, as made from a table of them; or, if it
    /// was drawn or has been changed since, the straight sides round it.
    pub fn property_sides(&self, id: ElementId) -> Result<Vec<Course>> {
        let Site::Property { outline, sides, .. } = self.site(id)? else {
            return Err(wrong_kind(id, "property line"));
        };
        let made = boundary_of(outline[0], sides).ok().map(|(made, _)| made);
        let same = made.is_some_and(|made| {
            made.len() == outline.len()
                && made
                    .iter()
                    .zip(outline)
                    .all(|(a, b)| Line2::new(*a, *b).length() < 1.0)
        });
        if same && !sides.is_empty() {
            return Ok(sides.clone());
        }
        let straight = edges(outline).map(|e| {
            let (dx, dy) = (e.end.x - e.start.x, e.end.y - e.start.y);
            Course::line(e.length(), dx.atan2(dy).rem_euclid(std::f64::consts::TAU))
        });
        Ok(straight.collect())
    }

    /// The outline of some ground.
    pub fn terrain_outline(&self, id: ElementId) -> Option<Loop> {
        self.terrain(id).ok().map(|t| t.outline.clone())
    }

    /// Property lines and ways to walk on a level, a straight part at a time.
    pub fn site_lines(&self, level: ElementId) -> Vec<(ElementId, Category, Line2)> {
        let sites = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Site(site) if site.level() == level => Some((id, site)),
            _ => None,
        });
        let lines = sites.flat_map(|(id, site)| {
            let lines: Vec<_> = match site {
                Site::Terrain(_) | Site::Mass(_) | Site::Link(_) => vec![],
                Site::Property { outline, .. } | Site::Region { outline, .. } => {
                    edges(outline).collect()
                }
                // Drawn with what they say instead.
                Site::Labels { .. } => vec![],
                Site::Travel { points, .. } => {
                    points.windows(2).map(|w| Line2::new(w[0], w[1])).collect()
                }
            };
            lines.into_iter().map(move |l| (id, site.category(), l))
        });
        lines.collect()
    }

    /// Ground or a mass as built, and how much was dug out of it.
    pub(crate) fn site_shape(
        &self,
        id: ElementId,
        diggers: &[Digger],
    ) -> Option<(ComponentShape, f64)> {
        if let Site::Link(link) = self.site(id).ok()? {
            let base = self.level(link.level).ok()?.elevation;
            return Some((link.shape(id, base, self.linked_to(id)?), 0.0));
        }
        if let Site::Mass(mass) = self.site(id).ok()? {
            let low = self.level(mass.level).ok()?.elevation + mass.offset;
            let (mut outline, mut top) = (mass.outline.clone(), mass.outline_at(1.0));
            if signed_area(&outline) < 0.0 {
                outline.reverse();
                top.reverse();
            }
            let top = (mass.top != 1.0).then_some(top);
            let shape = ComponentShape {
                id,
                category: Category::Mass,
                position: outline[0],
                prisms: vec![Prism {
                    top,
                    ..prism(outline, low, low + mass.height, BLOCK)
                }],
                symbol: vec![],
                strokes: vec![],
                lines: vec![],
                cloud: None,
            };
            return Some((shape, 0.0));
        }
        if let Site::Region {
            terrain,
            outline,
            material,
            ..
        } = self.site(id).ok()?
        {
            return Some((
                self.ground_area_shape(id, *terrain, outline, *material, diggers)?,
                0.0,
            ));
        }
        let terrain = self.terrain(id).ok()?;
        let base = self.level(terrain.level).ok()?.elevation;
        let surface = terrain.surface();
        let prisms = surface.iter().map(|[a, b, c]| {
            // The plane through three corners, as its rise east and north.
            let whole = turn(a.0, b.0, c.0);
            let rise = |of: fn(Point2) -> f64, sign: f64| {
                let d = |p: &Corner, q: &Corner| of(p.0) - of(q.0);
                sign * ((b.1 - a.1) * d(c, a) - (c.1 - a.1) * d(b, a)) / whole
            };
            let tilt = (rise(|p| p.y, 1.0), rise(|p| p.x, -1.0));
            let top = base + a.1;
            Prism {
                tilt,
                in_plan: false,
                // So that the edges between them are not drawn.
                is_round: true,
                texture: Texture::Grass,
                ..prism(vec![a.0, b.0, c.0], top - terrain.depth, top, EARTH)
            }
        });
        let mut symbol = contours(&surface, terrain.interval);
        let mut dug = 0.0;
        let prisms: Vec<_> = match terrain.dug && !diggers.is_empty() {
            false => prisms.collect(),
            true => {
                let dig = |p: Prism| {
                    let (left, taken) = crate::dig::dig(&p, diggers, EARTH);
                    dug += taken;
                    left
                };
                let left = prisms.flat_map(dig).collect();
                // Cut where they come to the edge of a hole.
                symbol = symbol
                    .iter()
                    .flat_map(|line| crate::dig::split(*line, diggers))
                    .collect();
                symbol.retain(|line| {
                    let middle = line.at(line.length() / 2.0);
                    let height = || {
                        let mut under = surface.iter().filter_map(|t| height_on(t, middle));
                        base + under.next().unwrap_or(f64::MIN)
                    };
                    let mut over = diggers.iter().filter(|d| d.covers(middle));
                    !over.any(|d| d.bottom < height())
                });
                left
            }
        };
        let shape = ComponentShape {
            id,
            category: Category::Topography,
            position: terrain.outline[0],
            prisms,
            symbol,
            strokes: vec![],
            lines: vec![],
            cloud: None,
        };
        Some((shape, dug))
    }

    /// Part of some ground, as a skin over it in the colour of its material.
    fn ground_area_shape(
        &self,
        id: ElementId,
        terrain: ElementId,
        outline: &Loop,
        material: Option<ElementId>,
        diggers: &[Digger],
    ) -> Option<ComponentShape> {
        let ground = self.terrain(terrain).ok()?;
        let base = self.level(ground.level).ok()?.elevation;
        let coat = material.and_then(|m| self.material(m).ok()).map(|m| m.coat);
        let color = coat.map_or(REGION, |c| c.color);
        let mut prisms = vec![];
        for triangle in ground.surface() {
            let [a, ..] = triangle;
            let corners = triangle.map(|(p, _)| p);
            let piece = clip_to_triangle(outline, &corners);
            if piece.len() < 3 || signed_area(&piece).abs() < 1.0 {
                continue;
            }
            let mut piece = piece;
            if signed_area(&piece) < 0.0 {
                piece.reverse();
            }
            let Some(height) = height_on_plane(&triangle, piece[0]) else {
                continue;
            };
            let whole = turn(corners[0], corners[1], corners[2]);
            let [b, c] = [triangle[1], triangle[2]];
            let rise = |of: fn(Point2) -> f64, sign: f64| {
                let d = |p: &Corner, q: &Corner| of(p.0) - of(q.0);
                sign * ((b.1 - a.1) * d(&c, &a) - (c.1 - a.1) * d(&b, &a)) / whole
            };
            let top = base + height;
            let made = Prism {
                tilt: (rise(|p| p.y, 1.0), rise(|p| p.x, -1.0)),
                in_plan: false,
                is_round: true,
                // Its pieces are one surface.
                is_bare: true,
                texture: Texture::Grass,
                ..prism(piece, top - 20.0, top + 20.0, color)
            };
            match diggers.is_empty() {
                true => prisms.push(made),
                false => prisms.extend(crate::dig::dig(&made, diggers, color).0),
            }
        }
        Some(ComponentShape {
            id,
            category: Category::GroundAreas,
            position: outline[0],
            prisms,
            symbol: vec![],
            strokes: vec![],
            lines: vec![],
            cloud: None,
        })
    }

    /// Where a line of labels crosses the contours of its ground: the place,
    /// which way the contour runs there, and its elevation.
    pub fn contour_labels(&self, id: ElementId) -> Vec<(Point2, f64, f64)> {
        let Ok(Site::Labels { terrain, ends, .. }) = self.site(id) else {
            return vec![];
        };
        let Ok(ground) = self.terrain(*terrain) else {
            return vec![];
        };
        let Ok(base) = self.level(ground.level).map(|l| l.elevation) else {
            return vec![];
        };
        let across = Line2::new(ends[0], ends[1]);
        let surface = ground.surface();
        let mut found = vec![];
        for contour in contours(&surface, ground.interval) {
            if let Some(at) = crossing(across, contour) {
                let middle = surface.iter().find_map(|t| height_on(t, at));
                let Some(z) = middle else { continue };
                // The nearest whole contour, as the line is a hair up.
                let z = (z / ground.interval).round() * ground.interval;
                let (x, y) = contour.direction_at(0.0);
                let near = |q: &(Point2, f64, f64)| Line2::new(q.0, at).length() < 1.0;
                if !found.iter().any(near) {
                    found.push((at, y.atan2(x), base + z));
                }
            }
        }
        found.sort_by(|a, b| {
            let along = |q: Point2| Line2::new(ends[0], q).length();
            along(a.0).total_cmp(&along(b.0))
        });
        found
    }

    /// A line of labels as a plan shows it: the heights where it crosses
    /// contours, along them, or the line itself if it crosses none.
    pub(crate) fn contour_drawn(&self, id: ElementId, ends: &[Point2]) -> crate::Drawn {
        let words = self.contour_labels(id).into_iter().map(|(at, angle, z)| {
            // Read from below or from the right.
            let angle = match angle.rem_euclid(std::f64::consts::PI) {
                a if a > std::f64::consts::FRAC_PI_2 + 1e-6 => a - std::f64::consts::PI,
                a => a,
            };
            crate::Words {
                at,
                height: 2.0,
                angle,
                says: format!("{}", z.round()),
            }
        });
        let words: Vec<_> = words.collect();
        let lines = match words.is_empty() {
            true => vec![(ends.to_vec(), true)],
            false => vec![],
        };
        crate::Drawn {
            words,
            lines,
            ..crate::Drawn::default()
        }
    }

    pub(crate) fn site_value(&self, id: ElementId, b: BuiltIn) -> Result<Option<Value>> {
        use BuiltIn as B;
        let site = self.site(id)?;
        let outline = || site.points();
        Ok(Some(match (b, site) {
            (B::Level, _) => Value::Element(Some(site.level())),
            (B::HeightOffset, Site::Terrain(t)) => Value::Length(t.offset),
            (B::GroundDepth, Site::Terrain(t)) => Value::Length(t.depth),
            (B::Excavated, Site::Terrain(t)) => Value::YesNo(t.dug),
            (B::HeightOffset, Site::Mass(m)) => Value::Length(m.offset),
            (B::MassHeight, Site::Mass(m)) => Value::Length(m.height),
            (B::GrossFloorArea, Site::Mass(_)) => {
                let floors = self.mass_floors(id)?.into_iter();
                Value::Area(floors.map(|(_, o)| signed_area(&o).abs()).sum())
            }
            (B::TopSize, Site::Mass(m)) => Value::Number(m.top * 100.0),
            (B::Volume, Site::Mass(m)) => Value::Volume(m.volume()),
            (B::ContourInterval, Site::Terrain(t)) => Value::Length(t.interval),
            (B::GroundMaterial, Site::Region { material, .. }) => Value::Material(*material),
            (B::HeightOffset, Site::Link(l)) => Value::Length(l.offset),
            (B::Rotation, Site::Link(l)) => Value::Angle(l.rotation),
            (B::Area, _) => Value::Area(signed_area(outline()).abs()),
            (B::Volume, Site::Terrain(t)) => Value::Volume(signed_area(outline()).abs() * t.depth),
            (B::Perimeter, _) => Value::Length(edges(outline()).map(|e| e.length()).sum()),
            (B::Length | B::WalkingTime, Site::Travel { points, .. }) => {
                let parts = points.windows(2).map(|w| Line2::new(w[0], w[1]).length());
                let length: f64 = parts.sum();
                match b {
                    B::Length => Value::Length(length),
                    _ => Value::Number((length / PACE * 10.0).round() / 10.0),
                }
            }
            _ => return Ok(None),
        }))
    }

    /// Levels that a mass would have floors on, which are all that it passes
    /// but for one at its top.
    pub fn mass_levels(&self, mass: ElementId) -> Result<Vec<ElementId>> {
        let Site::Mass(m) = self.site(mass)? else {
            return Err(wrong_kind(mass, "mass"));
        };
        let low = self.level(m.level)?.elevation + m.offset;
        let mut levels = self.levels();
        levels.retain(|l| {
            let at = self.elevation(*l).unwrap_or(f64::NAN);
            at >= low - 1.0 && at < low + m.height - MIN_SIZE
        });
        Ok(levels)
    }

    /// Those levels with the outline of the mass at each.
    fn mass_floors(&self, mass: ElementId) -> Result<Vec<(ElementId, Loop)>> {
        let Site::Mass(m) = self.site(mass)? else {
            return Err(wrong_kind(mass, "mass"));
        };
        let low = self.level(m.level)?.elevation + m.offset;
        let levels = self.mass_levels(mass)?.into_iter();
        let floors = levels.map(|l| {
            let up = self.elevation(l)? - low;
            Ok((l, m.outline_at(up / m.height)))
        });
        floors.collect()
    }

    /// Whether masses are left out of everything. Not part of the project.
    pub fn masses_hidden(&self) -> bool {
        self.working.hides_masses
    }

    pub fn hide_masses(&mut self, hidden: bool) {
        self.working.hides_masses = hidden;
    }

    /// Elevation of some ground at a place, if it reaches there.
    pub fn ground_at(&self, terrain: ElementId, at: Point2) -> Option<f64> {
        let ground = self.terrain(terrain).ok()?;
        let base = self.level(ground.level).ok()?.elevation;
        let surface = ground.surface();
        surface
            .iter()
            .find_map(|t| height_on(t, at))
            .map(|z| base + z)
    }

    /// Pieces of ground that are under some of a wall, to stand it on.
    pub fn ground_under_wall(&self, wall: ElementId) -> Vec<ElementId> {
        let Ok(g) = self.wall_geometry(wall) else {
            return vec![];
        };
        let line = g.location_line;
        let length = line.length();
        let places: Vec<_> = (0..=8)
            .map(|i| line.at(length * f64::from(i) / 8.0))
            .collect();
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Site(Site::Terrain(_)) => Some(id),
            _ => None,
        });
        all.filter(|id| places.iter().any(|p| self.ground_at(*id, *p).is_some()))
            .collect()
    }

    /// Ground as a slab with a face for each of its triangles, for walls to
    /// stand on. Its thickness lets the foot of a wall go down to where the
    /// ground is lowest across it.
    pub(crate) fn ground_slab(&self, id: ElementId) -> Option<crate::SlabShape> {
        const DEEP: f64 = 2000.0;
        let ground = self.terrain(id).ok()?;
        let base = self.level(ground.level).ok()?.elevation;
        let surface = ground.surface();
        let lowest = surface
            .iter()
            .flatten()
            .map(|c| c.1)
            .fold(f64::INFINITY, f64::min);
        let highest = surface
            .iter()
            .flatten()
            .map(|c| c.1)
            .fold(f64::NEG_INFINITY, f64::max);
        if !lowest.is_finite() {
            return None;
        }
        let bottom = base + lowest - DEEP;
        let faces = surface.iter().filter_map(|t| {
            let [a, b, c] = *t;
            let whole = turn(a.0, b.0, c.0);
            if whole.abs() < 1e-6 {
                return None;
            }
            // Which way, and how fast, it rises.
            let (u, v) = (
                (b.0.x - a.0.x, b.0.y - a.0.y),
                (c.0.x - a.0.x, c.0.y - a.0.y),
            );
            let (du, dv) = (b.1 - a.1, c.1 - a.1);
            let det = u.0 * v.1 - u.1 * v.0;
            let gx = (du * v.1 - dv * u.1) / det;
            let gy = (dv * u.0 - du * v.0) / det;
            let pitch = gx.hypot(gy);
            // Uphill is to the left of the edge it rises from.
            let (dx, dy) = match pitch > 1e-9 {
                true => (gy / pitch, -gx / pitch),
                false => (1.0, 0.0),
            };
            let edge = Line2::new(a.0, Point2::new(a.0.x + dx, a.0.y + dy));
            // Faces give the underside, which is so deep under the ground.
            let above = |z: f64| base + z - DEEP - bottom;
            let mut corners: Vec<_> = t.iter().map(|(p, z)| (*p, above(*z))).collect();
            if whole < 0.0 {
                corners.reverse();
            }
            Some(crate::RoofFace {
                corners,
                pitch,
                edge,
                base: above(a.1),
                leans: vec![],
            })
        });
        Some(crate::SlabShape {
            id,
            category: Category::Topography,
            loops: vec![ground.outline.clone()],
            bottom,
            top: base + highest,
            faces: faces.collect(),
            thickness: DEEP,
            coats: [None, None],
            layers: Default::default(),
            joined: None,
        })
    }

    /// Volumes to take away and to bring in, to get from one piece of ground
    /// to another, in cubic millimetres.
    pub fn cut_and_fill(&self, from: ElementId, to: ElementId) -> Result<(f64, f64)> {
        let grounds = [self.terrain(from)?, self.terrain(to)?];
        let mut surfaces = vec![];
        for ground in grounds {
            surfaces.push((self.level(ground.level)?.elevation, ground.surface()));
        }
        let outline = &grounds[1].outline;
        let range = |of: fn(&Point2) -> f64| {
            let values = || outline.iter().map(of);
            (
                values().fold(f64::MAX, f64::min),
                values().fold(f64::MIN, f64::max),
            )
        };
        let ((x0, x1), (y0, y1)) = (range(|p| p.x), range(|p| p.y));
        const CELLS: u32 = 150;
        let (w, h) = ((x1 - x0) / f64::from(CELLS), (y1 - y0) / f64::from(CELLS));
        let (mut cut, mut fill) = (0.0, 0.0);
        for (i, j) in (0..CELLS * CELLS).map(|n| (n % CELLS, n / CELLS)) {
            let at = Point2::new(x0 + (f64::from(i) + 0.5) * w, y0 + (f64::from(j) + 0.5) * h);
            let height = |(base, surface): &(f64, Vec<[Corner; 3]>)| {
                let found = surface.iter().find_map(|t| height_on(t, at));
                found.map(|z| base + z)
            };
            if let (Some(a), Some(b)) = (height(&surfaces[0]), height(&surfaces[1])) {
                let change = (b - a) * w * h;
                cut += (-change).max(0.0);
                fill += change.max(0.0);
            }
        }
        Ok((cut, fill))
    }

    /// The shortest way to walk between two places on a level, through doors
    /// and round furniture. `None` if there is no way through.
    pub fn way_between(
        &self,
        model: &BuildingModel,
        level: ElementId,
        [from, to]: [Point2; 2],
    ) -> Option<Vec<Point2>> {
        let floor = self.elevation(level).ok()?;
        // Wide enough for someone to pass.
        const HALF: f64 = 250.0;
        let mut obstacles: Vec<Loop> = vec![];
        for wall in model.walls().values() {
            obstacles.extend(wall.outlines_at(floor + 500.0));
        }
        for component in model.components().values() {
            let passable = component.category.is_hosted()
                || component.category.is_run()
                || matches!(
                    component.category,
                    Category::Topography | Category::Stairs | Category::Mass
                );
            let parts = component.real_parts().filter(|p| {
                let (low, high) = p.extent();
                low < floor + 1900.0 && high > floor + 150.0
            });
            if !passable {
                obstacles.extend(parts.map(|p| p.outline.clone()));
            }
        }
        let points = || obstacles.iter().flatten().chain([&from, &to]);
        let range = |of: fn(&Point2) -> f64| {
            let values = || points().map(of);
            let low = values().fold(f64::MAX, f64::min) - 1500.0;
            (low, values().fold(f64::MIN, f64::max) + 1500.0)
        };
        let ((x0, x1), (y0, y1)) = (range(|p| p.x), range(|p| p.y));
        let cell = (((x1 - x0) * (y1 - y0)).sqrt() / 1200.0).max(100.0);
        let (columns, rows) = (
            ((x1 - x0) / cell).ceil() as i64,
            ((y1 - y0) / cell).ceil() as i64,
        );
        let mut blocked = vec![false; (columns * rows) as usize];
        let spot = |(i, j): (i64, i64)| {
            Point2::new(x0 + (i as f64 + 0.5) * cell, y0 + (j as f64 + 0.5) * cell)
        };
        for outline in &obstacles {
            let low = outline
                .iter()
                .fold((f64::MAX, f64::MAX), |a, p| (a.0.min(p.x), a.1.min(p.y)));
            let high = outline
                .iter()
                .fold((f64::MIN, f64::MIN), |a, p| (a.0.max(p.x), a.1.max(p.y)));
            let index = |v: f64, start: f64| ((v - start) / cell).floor() as i64;
            for i in index(low.0 - HALF, x0).max(0)..=index(high.0 + HALF, x0).min(columns - 1) {
                for j in index(low.1 - HALF, y0).max(0)..=index(high.1 + HALF, y0).min(rows - 1) {
                    let p = spot((i, j));
                    let near = edges(outline).any(|e| Line2::new(e.nearest(p), p).length() < HALF);
                    if near || contains(outline, p) {
                        blocked[(j * columns + i) as usize] = true;
                    }
                }
            }
        }
        let cell_of = |p: Point2| (((p.x - x0) / cell) as i64, ((p.y - y0) / cell) as i64);
        let free = |(i, j): (i64, i64)| {
            (0..columns).contains(&i)
                && (0..rows).contains(&j)
                && !blocked[(j * columns + i) as usize]
        };
        // Starting against a wall is no reason to give up.
        let nearest = |p: Point2| {
            let (i, j) = cell_of(p);
            let reach = (600.0 / cell).ceil() as i64;
            let around =
                (-reach..=reach).flat_map(|a| (-reach..=reach).map(move |b| (i + a, j + b)));
            let around = around.filter(|c| free(*c));
            around.min_by(|a, b| {
                let away = |c: &(i64, i64)| Line2::new(spot(*c), p).length();
                away(a).total_cmp(&away(b))
            })
        };
        let (start, goal) = (nearest(from)?, nearest(to)?);
        let ahead = |(i, j): (i64, i64)| {
            let (a, b) = ((i - goal.0).abs(), (j - goal.1).abs());
            (a.max(b) * 10 + a.min(b) * 4) as u64
        };
        let mut best: BTreeMap<(i64, i64), (u64, (i64, i64))> =
            BTreeMap::from([(start, (0, start))]);
        let mut open = BinaryHeap::from([Reverse((ahead(start), start))]);
        while let Some(Reverse((_, at))) = open.pop() {
            if at == goal {
                break;
            }
            let gone = best[&at].0;
            for (di, dj) in (0..9)
                .map(|n| (n % 3 - 1, n / 3 - 1))
                .filter(|d| *d != (0, 0))
            {
                let next = (at.0 + di, at.1 + dj);
                // Corners are not cut.
                if !free(next) || !free((at.0 + di, at.1)) || !free((at.0, at.1 + dj)) {
                    continue;
                }
                let cost = gone + if di == 0 || dj == 0 { 10 } else { 14 };
                if best.get(&next).is_none_or(|(c, _)| cost < *c) {
                    best.insert(next, (cost, at));
                    open.push(Reverse((cost + ahead(next), next)));
                }
            }
        }
        best.get(&goal)?;
        let mut cells = vec![goal];
        while *cells.last()? != start {
            let last = *cells.last()?;
            cells.push(best[&last].1);
        }
        cells.reverse();
        // Pulled tight, as nobody walks in steps of 45 degrees.
        let clear = |a: Point2, b: Point2| {
            let line = Line2::new(a, b);
            let steps = (line.length() / (cell / 3.0)).ceil().max(1.0);
            (0..=steps as u32).all(|i| free(cell_of(line.at(line.length() * f64::from(i) / steps))))
        };
        let mut path = vec![from];
        let mut at = 0;
        while at + 1 < cells.len() {
            let here = spot(cells[at]);
            let furthest = (at + 1..cells.len())
                .rev()
                .find(|n| clear(here, spot(cells[*n])));
            at = furthest.unwrap_or(at + 1);
            path.push(spot(cells[at]));
        }
        path.pop();
        path.push(to);
        path.dedup_by(|a, b| Line2::new(*a, *b).length() < MIN_SIZE);
        (path.len() >= 2).then_some(path)
    }
}

impl Transaction<'_> {
    /// Adds ground with an outline, at the heights that are known.
    pub fn create_terrain(
        &mut self,
        level: ElementId,
        outline: Loop,
        spots: Vec<(Point2, f64)>,
    ) -> Result<ElementId> {
        self.add_site(Site::Terrain(Terrain {
            level,
            offset: 0.0,
            outline,
            spots,
            depth: 1000.0,
            interval: 500.0,
            dug: true,
        }))
    }

    pub(crate) fn add_site(&mut self, site: Site) -> Result<ElementId> {
        self.level(site.level())?;
        site.check()?;
        self.add_to(site.category(), Shape::Site(site))
    }

    /// Sets the elevation of some ground at a place, instead of any already
    /// measured there.
    pub fn set_spot(&mut self, terrain: ElementId, at: Point2, elevation: f64) -> Result<()> {
        let mut ground = self.terrain(terrain)?.clone();
        let height = elevation - self.level(ground.level)?.elevation - ground.offset;
        ground
            .spots
            .retain(|(p, _)| Line2::new(*p, at).length() >= 50.0);
        ground.spots.push((at, height));
        ground.check()?;
        self.update_instance(terrain, |i| i.shape = Shape::Site(Site::Terrain(ground)))
    }

    /// Adds a plain block that a building can be made from.
    pub fn create_mass(
        &mut self,
        level: ElementId,
        outline: Loop,
        height: f64,
    ) -> Result<ElementId> {
        self.add_site(Site::Mass(Mass {
            level,
            offset: 0.0,
            outline,
            height,
            top: 1.0,
        }))
    }

    /// Makes a floor, or with a roof type a roof, from a mass: a floor on each
    /// level through it, or a flat roof on top.
    pub fn slabs_from_mass(
        &mut self,
        mass: ElementId,
        type_id: ElementId,
    ) -> Result<Vec<ElementId>> {
        let floors = self.mass_floors(mass)?;
        let Site::Mass(m) = self.site(mass)?.clone() else {
            return Err(wrong_kind(mass, "mass"));
        };
        if self.category(type_id)? == Category::Roofs {
            let offset = m.offset + m.height;
            let roof = self.create_slab(type_id, m.level, offset, vec![m.outline_at(1.0)])?;
            return Ok(vec![roof]);
        }
        let floors = floors.into_iter();
        floors
            .map(|(level, outline)| self.create_slab(type_id, level, 0.0, vec![outline]))
            .collect()
    }

    /// Makes a wall on each side of a mass, with its outside on the face.
    pub fn walls_from_mass(
        &mut self,
        mass: ElementId,
        type_id: ElementId,
    ) -> Result<Vec<ElementId>> {
        let Site::Mass(mut m) = self.site(mass)?.clone() else {
            return Err(wrong_kind(mass, "mass"));
        };
        // Clockwise, so that the outside is on the left.
        if signed_area(&m.outline) > 0.0 {
            m.outline.reverse();
        }
        let sides: Vec<_> = edges(&m.outline).collect();
        let walls = sides.into_iter().map(|side| {
            let mut placement =
                WallPlacement::new(type_id, m.level, side, WallExtent::Up(m.height));
            placement.base_offset = m.offset;
            placement.location_line = LocationLine::FinishFaceExterior;
            let wall = self.create_wall(&placement)?;
            if m.top != 1.0 {
                // The exterior is on the left, and the middle on the right.
                let out = -side.left_of(crate::dig::centre(&m.outline));
                let slant = (out * (m.top - 1.0) / m.height).atan();
                self.set_parameter(wall, BuiltIn::Slant, Value::Angle(slant))?;
            }
            Ok(wall)
        });
        walls.collect()
    }

    pub fn create_property_line(&mut self, level: ElementId, outline: Loop) -> Result<ElementId> {
        self.add_site(Site::Property {
            level,
            outline,
            sides: vec![],
        })
    }

    /// A property line that goes along each side in turn from a place, and
    /// how far short of its start it ends; that gap is closed straight.
    pub fn create_property_line_from(
        &mut self,
        level: ElementId,
        from: Point2,
        sides: Vec<Course>,
    ) -> Result<(ElementId, f64)> {
        let (outline, gap) = boundary_of(from, &sides)?;
        let id = self.add_site(Site::Property {
            level,
            outline,
            sides,
        })?;
        Ok((id, gap))
    }

    /// Makes a property line go along these sides instead, from where it
    /// starts, and says how far short of its start it ends.
    pub fn set_property_sides(&mut self, id: ElementId, new: Vec<Course>) -> Result<f64> {
        let mut site = self.site(id)?.clone();
        let Site::Property { outline, sides, .. } = &mut site else {
            return Err(wrong_kind(id, "property line"));
        };
        let (made, gap) = boundary_of(outline[0], &new)?;
        (*outline, *sides) = (made, new);
        site.check()?;
        self.update_instance(id, |i| i.shape = Shape::Site(site))?;
        Ok(gap)
    }

    /// Part of some ground, of the material given, if any.
    pub fn create_ground_area(
        &mut self,
        terrain: ElementId,
        outline: Loop,
        material: Option<ElementId>,
    ) -> Result<ElementId> {
        let level = self.terrain(terrain)?.level;
        if let Some(m) = material {
            self.material(m)?;
        }
        self.add_site(Site::Region {
            terrain,
            level,
            outline,
            material,
        })
    }

    /// A line across some ground, which says the height of each contour that it
    /// crosses.
    pub fn create_contour_labels(
        &mut self,
        terrain: ElementId,
        ends: [Point2; 2],
    ) -> Result<ElementId> {
        let level = self.terrain(terrain)?.level;
        self.add_site(Site::Labels {
            terrain,
            level,
            ends: ends.to_vec(),
        })
    }

    pub fn create_travel(&mut self, level: ElementId, points: Vec<Point2>) -> Result<ElementId> {
        self.add_site(Site::Travel { level, points })
    }

    pub(crate) fn set_site_value(
        &mut self,
        id: ElementId,
        b: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        use BuiltIn as B;
        let mut site = self.site(id)?.clone();
        match (b, &mut site, value) {
            (B::Level, site, Value::Element(Some(level))) => {
                self.level(*level)?;
                *site.level_mut() = *level;
            }
            (B::Level, ..) => return Err(Error::InvalidValue("this needs a level".into())),
            (B::HeightOffset, Site::Terrain(t), Value::Length(v)) => t.offset = *v,
            (B::GroundDepth, Site::Terrain(t), Value::Length(v)) => t.depth = *v,
            (B::Excavated, Site::Terrain(t), Value::YesNo(v)) => t.dug = *v,
            (B::HeightOffset, Site::Mass(m), Value::Length(v)) => m.offset = *v,
            (B::MassHeight, Site::Mass(m), Value::Length(v)) => m.height = *v,
            (B::TopSize, Site::Mass(m), Value::Number(v)) => m.top = v / 100.0,
            (B::HeightOffset, Site::Link(l), Value::Length(v)) => l.offset = *v,
            (B::Rotation, Site::Link(l), Value::Angle(v)) => l.rotation = *v,
            (B::ContourInterval, Site::Terrain(t), Value::Length(v)) => t.interval = *v,
            (B::GroundMaterial, Site::Region { material, .. }, Value::Material(m)) => {
                if let Some(m) = m {
                    self.material(*m)?;
                }
                *material = *m;
            }
            _ => return Ok(false),
        }
        site.check()?;
        self.update_instance(id, |i| i.shape = Shape::Site(site))?;
        Ok(true)
    }
}

/// Reads a survey: a line for each place, of its x, y and height, with
/// anything else on it ignored. `scale` is how many millimetres a unit is.
pub fn read_survey(text: &str, scale: f64) -> Result<Vec<(Point2, f64)>> {
    let place = |line: &str| {
        let separated = line
            .split([',', ';', '\t', ' '])
            .filter(|p| !p.trim().is_empty());
        let numbers: Vec<f64> = separated
            .map_while(|p| p.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        match numbers[..] {
            // Some start with a number for the point.
            [n, x, y, z, ..] if n.fract() == 0.0 && n >= 0.0 && numbers.len() == 4 => {
                Some((Point2::new(x * scale, y * scale), z * scale))
            }
            [x, y, z, ..] => Some((Point2::new(x * scale, y * scale), z * scale)),
            _ => None,
        }
    };
    let places: Vec<_> = text.lines().filter_map(place).collect();
    match places.len() >= 3 {
        true => Ok(places),
        false => Err(Error::InvalidValue(
            "a survey needs at least three lines of x, y and height".into(),
        )),
    }
}

/// Reads the sides of a piece of land from a deed: a line for each, of its
/// length and then its bearing in degrees clockwise from north.
pub fn read_bearings(text: &str, scale: f64) -> Result<Vec<(f64, f64)>> {
    let lines = text
        .split(['\n', ';'])
        .map(str::trim)
        .filter(|l| !l.is_empty());
    let side = |line: &str| {
        let numbers: Vec<f64> = line
            .split(|c: char| c.is_whitespace() || c == ',' || c == '@' || c == '°')
            .filter(|p| !p.is_empty())
            .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()?;
        match numbers[..] {
            [length, bearing] if length > 0.0 => Some((length * scale, bearing.to_radians())),
            _ => None,
        }
    };
    let sides = lines.map(|line| {
        let wrong = || Error::InvalidValue(format!("{line:?} is not a length and a bearing"));
        side(line).ok_or_else(wrong)
    });
    sides.collect()
}

/// The boundary that goes along each side in turn, and how far its end is from
/// its start. What is left over is closed with a straight line.
pub fn boundary_from_bearings(from: Point2, sides: &[(f64, f64)]) -> Result<(Loop, f64)> {
    let sides = sides
        .iter()
        .map(|&(length, bearing)| Course::line(length, bearing));
    let sides: Vec<_> = sides.collect();
    boundary_of(from, &sides)
}

/// One side of a property line: how long it is and which way it goes, in
/// radians clockwise from north. An arc goes from end to end of that.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Course {
    pub length: f64,
    pub bearing: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<Bend>,
}

/// How an arc bends: its radius, and whether it turns to the left as it goes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bend {
    pub radius: f64,
    pub left: bool,
}

impl Course {
    pub fn line(length: f64, bearing: f64) -> Self {
        Self {
            length,
            bearing,
            arc: None,
        }
    }

    /// The points after `from` along it, as far as its end.
    fn points(&self, from: Point2) -> Vec<Point2> {
        let (sin, cos) = self.bearing.sin_cos();
        let to = Point2::new(from.x + sin * self.length, from.y + cos * self.length);
        let Some(bend) = self.arc else {
            return vec![to];
        };
        let half = self.length / 2.0;
        let inward = (bend.radius * bend.radius - half * half).max(0.0).sqrt();
        // To the left of the way it goes is (-cos, sin).
        let side = if bend.left { 1.0 } else { -1.0 };
        let middle = Point2::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
        let centre = Point2::new(
            middle.x - cos * inward * side,
            middle.y + sin * inward * side,
        );
        let angle = |p: Point2| (p.y - centre.y).atan2(p.x - centre.x);
        let start = angle(from);
        let sweep = 2.0 * (half / bend.radius).clamp(-1.0, 1.0).asin() * side;
        let steps = (sweep.abs() / 5f64.to_radians()).ceil().max(1.0) as usize;
        let mut points: Vec<_> = (1..steps)
            .map(|i| {
                let a = start + sweep * i as f64 / steps as f64;
                Point2::new(
                    centre.x + bend.radius * a.cos(),
                    centre.y + bend.radius * a.sin(),
                )
            })
            .collect();
        points.push(to);
        points
    }

    fn check(&self) -> Result<()> {
        let wrong = |why: &str| Err(Error::InvalidValue(why.into()));
        if !(self.length.is_finite() && self.length >= MIN_SIZE && self.bearing.is_finite()) {
            return wrong("each side needs a length and a bearing");
        }
        match self.arc {
            Some(b) if !(b.radius.is_finite() && b.radius * 2.0 >= self.length - 1e-6) => {
                wrong("an arc's radius must be at least half the distance between its ends")
            }
            _ => Ok(()),
        }
    }
}

/// The boundary that goes along each side in turn, and how far its end is from
/// its start. What is left over is closed with a straight line.
pub fn boundary_of(from: Point2, sides: &[Course]) -> Result<(Loop, f64)> {
    let mut outline = vec![from];
    for side in sides {
        side.check()?;
        let last = outline[outline.len() - 1];
        outline.extend(side.points(last));
    }
    let gap = Line2::new(outline[outline.len() - 1], from).length();
    let around: f64 = sides.iter().map(|side| side.length).sum();
    // The sides rounded to the nearest millimetre or so never meet exactly.
    if gap < (around / 1000.0).max(10.0) {
        outline.pop();
    }
    check_loops(std::slice::from_ref(&outline))?;
    Ok((outline, gap))
}

/// An outline round places, for ground that comes with none.
pub fn outline_round(places: &[(Point2, f64)]) -> Loop {
    crate::stair::hull(places.iter().map(|(p, _)| *p).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangles_cover_the_whole_outline() {
        let mut points = vec![];
        for i in 0..40_i32 {
            let (a, b) = (f64::from(i * 37 % 40), f64::from(i * 23 % 40));
            points.push(Point2::new(1e6 + a * 250.0, b * 250.0));
        }
        points.extend(
            [(0.0, 0.0), (1e4, 0.0), (1e4, 1e4), (0.0, 1e4)].map(|(x, y)| Point2::new(1e6 + x, y)),
        );
        points.dedup();
        let triangles = triangulate(&points);
        let area: f64 = triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| points[i]);
                turn(a, b, c) / 2.0
            })
            .sum();
        assert!((area - 1e8).abs() < 1.0, "{area}");
    }

    #[test]
    fn surveys_come_in_several_forms() {
        let read = read_survey("E,N,Z\n1.5, 2, 3\n4\t5\t6.25\n7 8 9 tree\n\n", 1000.0).unwrap();
        assert_eq!(read[1], (Point2::new(4000.0, 5000.0), 6250.0));
        assert_eq!(read.len(), 3);
        let numbered = read_survey("1,10,20,3\n2,30,20,3\n3,10,40,4", 1.0).unwrap();
        assert_eq!(numbered[2], (Point2::new(10.0, 40.0), 4.0));
        assert!(read_survey("nothing", 1.0).is_err());
    }
}
