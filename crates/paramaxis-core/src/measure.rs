//! How rooms are measured: where their edges are, and what is over them.

use serde::{Deserialize, Serialize};

use crate::dig::{middle, part};
use crate::energy::{Beyond, around, spread};
use crate::loads::{Barrier, wall_at};
use crate::model::Record;
use crate::slab::{edges, signed_area};
use crate::{
    BuildingModel, Document, ElementId, Enclosure, Error, Line2, LocationLine, Loop, Point2,
    Result, RoomShape, SlabShape, Transaction,
};

/// How far into a wall the area of a room goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RoomEdge {
    #[default]
    Finish,
    Centre,
    Core,
    CoreCentre,
}

impl RoomEdge {
    pub const ALL: [Self; 4] = [Self::Finish, Self::Centre, Self::Core, Self::CoreCentre];

    pub fn name(self) -> &'static str {
        match self {
            Self::Finish => "Wall finish",
            Self::Centre => "Wall centre",
            Self::Core => "Wall core",
            Self::CoreCentre => "Centre of wall core",
        }
    }
}

/// How the areas and volumes of rooms are worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoomSums {
    /// Takes volumes as if every room had a flat top at its limit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub areas_only: bool,
    #[serde(default)]
    pub edge: RoomEdge,
}

/// Part of the top of a room, with nothing but air under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lid {
    pub outline: Loop,
    /// Elevation at each corner.
    pub heights: Vec<f64>,
}

/// What does not reach this far above the floor of a room is in the room, as
/// a platform is, rather than over it.
const OVERHEAD: f64 = 1000.0;

/// An elevation everywhere in plan.
#[derive(Clone, Copy)]
struct Plane {
    origin: Point2,
    z: f64,
    tilt: (f64, f64),
}

impl Plane {
    fn level(z: f64) -> Self {
        Self {
            origin: Point2::new(0.0, 0.0),
            z,
            tilt: (0.0, 0.0),
        }
    }

    fn at(&self, p: Point2) -> f64 {
        let (dx, dy) = (p.x - self.origin.x, p.y - self.origin.y);
        self.z + dx * self.tilt.0 + dy * self.tilt.1
    }
}

/// How high above a level something has to be for there to be a room there.
const CLEAR: f64 = 100.0;

impl Lid {
    /// The plane that it is in, as its corners have it.
    fn plane(&self) -> Plane {
        let origin = self.outline[0];
        let z = self.heights[0];
        // Twice its area, and that seen along each axis.
        let (mut whole, mut x, mut y) = (0.0, 0.0, 0.0);
        let count = self.outline.len();
        for i in 1..count - 1 {
            let from = |j: usize| {
                let p = self.outline[j];
                (p.x - origin.x, p.y - origin.y, self.heights[j] - z)
            };
            let (a, b) = (from(i), from(i + 1));
            whole += a.0 * b.1 - a.1 * b.0;
            x += a.2 * b.1 - b.2 * a.1;
            y += a.0 * b.2 - b.0 * a.2;
        }
        Plane {
            origin,
            z,
            tilt: (x / whole, y / whole),
        }
    }
}

impl RoomShape {
    /// The largest part of it that goes up past an elevation, if any does.
    fn open_at(&self, z: f64) -> Option<Enclosure> {
        let space = self.enclosure()?;
        if !(self.bottom < z && z < self.top) {
            return None;
        }
        let under: Vec<Loop> = self
            .lids
            .iter()
            .filter(|l| l.heights.iter().any(|h| *h <= z))
            .map(|l| {
                let plane = l.plane();
                part(&l.outline, &|p| z - plane.at(p))
            })
            .filter(|l| l.len() > 2)
            .collect();
        if under.is_empty() {
            return Some(space.clone());
        }
        let whole: Vec<_> = std::iter::once(&space.outline)
            .chain(&space.islands)
            .cloned()
            .collect();
        let shapes = crate::cut::less(&whole, &crate::cut::union(&under)).into_iter();
        let turned = |mut l: Loop, left: bool| {
            if (signed_area(&l) > 0.0) != left {
                l.reverse();
            }
            l
        };
        let parts = shapes.filter_map(|shape| {
            let mut loops = shape.into_iter();
            Some(Enclosure {
                outline: turned(loops.next()?, true),
                islands: loops.map(|l| turned(l, false)).collect(),
            })
        });
        let largest = parts.max_by(|a, b| a.area().total_cmp(&b.area()))?;
        // Slivers along an edge of a floor are not worth a name.
        (largest.area() > 0.5e6).then_some(largest)
    }
}

impl BuildingModel {
    /// The rooms or areas to show on a plan: those on its level, and any from
    /// below that go up past where it is cut, as far as they do. Those keep the
    /// area that they have on their own level.
    pub fn rooms_shown(
        &self,
        level: ElementId,
        scheme: Option<ElementId>,
        cut: f64,
    ) -> Vec<RoomShape> {
        let rooms = self.rooms().values().filter(|r| r.scheme == scheme);
        let shown = rooms.filter_map(|room| {
            if room.level == level {
                return Some(room.clone());
            }
            if scheme.is_some() {
                return None;
            }
            let open = room.open_at(cut)?;
            let position = match open.contains(room.position) {
                true => room.position,
                false => open.middle()?,
            };
            let mut seen = room.clone();
            seen.position = position;
            seen.measured = seen.measured.or(room.enclosure().cloned());
            seen.space = crate::RoomSpace::Enclosed(open);
            Some(seen)
        });
        shown.collect()
    }

    /// Enclosed spaces on a level that no room has yet, and that are not the
    /// upper part of one from below.
    pub fn free_regions(
        &self,
        doc: &Document,
        level: ElementId,
        scheme: Option<ElementId>,
    ) -> Vec<Enclosure> {
        let mut regions = self.regions_on(doc, level, scheme);
        let here = doc.elevation(level).unwrap_or_default() + CLEAR;
        let rooms = self.rooms_shown(level, scheme, here);
        regions.retain(|region| {
            !rooms.iter().any(|room| {
                if room.level == level {
                    return region.contains(room.position);
                }
                let Some(open) = room.enclosure() else {
                    return false;
                };
                let loops = |e: &Enclosure| {
                    let all = std::iter::once(&e.outline).chain(&e.islands);
                    all.cloned().collect::<Vec<_>>()
                };
                let both = crate::cut::pieces(&loops(region), &loops(open), true);
                let both: f64 = both.iter().map(|l| signed_area(l).abs()).sum();
                both > region.area() * 0.9
            })
        });
        regions
    }
}

/// Something that may be over a room: its extent in plan, and its underside.
pub(crate) struct Cover {
    bounds: [f64; 4],
    bottom: f64,
    top: f64,
    parts: Vec<(Vec<Loop>, Plane)>,
}

fn bounds<'a>(points: impl Iterator<Item = &'a Point2>) -> [f64; 4] {
    points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
        [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]
    })
}

impl Cover {
    pub(crate) fn new(slab: &SlabShape) -> Self {
        let sloping = slab.faces.iter().map(|face| {
            let origin = face.corners[0].0;
            let z = face.height_at(origin);
            let tilt = (
                face.height_at(Point2::new(origin.x + 1.0, origin.y)) - z,
                face.height_at(Point2::new(origin.x, origin.y + 1.0)) - z,
            );
            let z = slab.bottom + z;
            (vec![face.outline()], Plane { origin, z, tilt })
        });
        let parts = match slab.faces.is_empty() {
            true => vec![(slab.loops.clone(), Plane::level(slab.bottom))],
            false => sloping.collect(),
        };
        Self {
            bounds: bounds(slab.loops.iter().flatten()),
            bottom: slab.bottom,
            top: slab.top,
            parts,
        }
    }
}

/// The top of a room in parts, or nothing if it is all at its limit, and the
/// volume under it.
pub(crate) fn lids(
    space: &Enclosure,
    [bottom, top]: [f64; 2],
    covers: &[Cover],
) -> (Vec<Lid>, f64) {
    let whole = || space.area() * (top - bottom).max(0.0);
    let here = bounds(space.outline.iter());
    let over = covers.iter().filter(|c| {
        let b = c.bounds;
        let beside = b[0] < here[2] && here[0] < b[2] && b[1] < here[3] && here[1] < b[3];
        beside && c.bottom < top && c.top > bottom + OVERHEAD
    });
    let mut parts: Vec<(Loop, Plane)> = vec![];
    let mut lowered = false;
    let real = |l: &Loop| l.len() > 2 && signed_area(l).abs() > 1.0;
    for (loops, under) in over.flat_map(|c| &c.parts) {
        if parts.is_empty() {
            let loops = std::iter::once(&space.outline).chain(&space.islands);
            let loops: Vec<_> = loops.cloned().collect();
            let pieces = crate::cut::pieces(&loops, &[], false).into_iter();
            parts = pieces.map(|l| (l, Plane::level(top))).collect();
        }
        for (outline, plane) in std::mem::take(&mut parts) {
            let outline = [outline];
            let inside = crate::cut::pieces(&outline, loops, true);
            let lower: Vec<_> = inside
                .iter()
                .map(|l| part(l, &|p| plane.at(p) - under.at(p)))
                .filter(real)
                .collect();
            if lower.is_empty() {
                let [outline] = outline;
                parts.push((outline, plane));
                continue;
            }
            lowered = true;
            parts.extend(lower.into_iter().map(|l| (l, *under)));
            let higher = inside
                .iter()
                .map(|l| part(l, &|p| under.at(p) - plane.at(p)));
            parts.extend(higher.filter(real).map(|l| (l, plane)));
            let beside = crate::cut::pieces(&outline, loops, false).into_iter();
            parts.extend(beside.map(|l| (l, plane)));
        }
    }
    if !lowered {
        return (vec![], whole());
    }
    let mut volume = 0.0;
    let lids = parts.into_iter().filter_map(|(outline, plane)| {
        // Where a roof comes down past the floor there is no room left.
        let outline = part(&outline, &|p| plane.at(p) - bottom);
        real(&outline).then(|| {
            volume += signed_area(&outline).abs() * (plane.at(middle(&outline)) - bottom);
            let heights = outline.iter().map(|p| plane.at(*p)).collect();
            Lid { outline, heights }
        })
    });
    (lids.collect(), volume)
}

impl BuildingModel {
    /// A room with its edges moved into the walls around it, as far as `to`.
    pub(crate) fn measured(
        &self,
        doc: &Document,
        walls: &[Barrier],
        space: &Enclosure,
        to: RoomEdge,
    ) -> Enclosure {
        let depth = |wall: ElementId, at: Point2| {
            let g = self.walls()[&wall].geometry;
            let structure = doc.type_of(wall).and_then(|t| doc.wall_structure(t));
            let Ok(structure) = structure else {
                return 0.0;
            };
            let away = |face: Line2| Line2::new(face.nearest(at), at).length();
            let outside = away(g.exterior_face) < away(g.interior_face);
            let line = match (to, outside) {
                (RoomEdge::Finish, _) => return 0.0,
                (RoomEdge::Centre, _) => LocationLine::WallCenterline,
                (RoomEdge::CoreCentre, _) => LocationLine::CoreCenterline,
                (RoomEdge::Core, true) => LocationLine::CoreFaceExterior,
                (RoomEdge::Core, false) => LocationLine::CoreFaceInterior,
            };
            let place = structure.location_offset(line);
            match outside {
                true => g.width / 2.0 - place,
                false => g.width / 2.0 + place,
            }
        };
        let look = |edge: Line2, along: f64| {
            let (p, (dx, dy)) = (edge.at(along), edge.direction_at(0.0));
            let out = |by: f64| Point2::new(p.x + dy * by, p.y - dx * by);
            let Some(wall) = wall_at(self, walls, out(15.0)) else {
                return (None, 0.0, Some(Beyond::Unused));
            };
            let width = self.walls()[&wall].geometry.width;
            // The end of another wall is not an edge of the room's own.
            let end = wall_at(self, walls, out(width + 60.0)).is_some();
            let beyond = (!end).then_some(Beyond::Unused);
            (Some(wall), depth(wall, out(0.0)) * 2.0, beyond)
        };
        let moved = |points: &Loop| {
            let runs = edges(points).filter(|e| e.length() > 1.0);
            let runs = runs.flat_map(|e| crate::energy::split(e, &|along| look(e, along)));
            around(&spread(runs.collect()))
        };
        Enclosure {
            outline: moved(&space.outline),
            islands: space.islands.iter().map(moved).collect(),
        }
    }
}

impl Document {
    pub fn room_sums(&self) -> RoomSums {
        self.project().measure.unwrap_or_default()
    }
}

impl Transaction<'_> {
    pub fn set_room_sums(&mut self, sums: RoomSums) -> Result<()> {
        let mut project = self.project();
        project.measure = Some(sums).filter(|s| *s != RoomSums::default());
        self.set_project(project)
    }

    /// Says what an area scheme is for, or nothing.
    pub fn describe_area_scheme(&mut self, scheme: ElementId, about: &str) -> Result<()> {
        if !matches!(self.record(scheme)?, Record::AreaScheme(_)) {
            return Err(Error::InvalidValue("that is not an area scheme".into()));
        }
        let mut project = self.project();
        match about.trim() {
            "" => drop(project.schemes_about.remove(&scheme)),
            about => drop(project.schemes_about.insert(scheme, about.into())),
        }
        self.set_project(project)
    }

    /// Another way of dividing the building into areas.
    pub fn create_area_scheme(&mut self, name: &str) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::AreaScheme(_)))?;
        Ok(self.add(Record::AreaScheme(name.into())))
    }
}

/// Says why a scheme cannot go, if it is the first, which every project has.
pub(crate) fn check_scheme_can_go(doc: &Document, id: ElementId) -> Result<()> {
    match doc.area_schemes().first() == Some(&id) {
        true => Err(Error::Locked("the first area scheme".into())),
        false => Ok(()),
    }
}
