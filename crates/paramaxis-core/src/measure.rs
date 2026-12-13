//! How rooms are measured: where their edges are, and what is over them.

use serde::{Deserialize, Serialize};

use crate::dig::{middle, part};
use crate::energy::{Beyond, around, spread};
use crate::loads::{Barrier, wall_at};
use crate::model::Record;
use crate::slab::{edges, signed_area};
use crate::{
    BuildingModel, Document, ElementId, Enclosure, Error, Line2, LocationLine, Loop, Point2,
    Result, SlabShape, Transaction,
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
