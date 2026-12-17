//! The heat that rooms lose in winter and gain in summer, when it is neither
//! warming up nor cooling down.

use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_4;

use serde::{Deserialize, Serialize};

use crate::slab::{contains, edges};
use crate::{BuildingModel, Category, Document, ElementId, Loop, Point2, Value};

/// What the sums go by. Temperatures are in °C.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Climate {
    pub winter_outside: f64,
    pub winter_inside: f64,
    pub summer_outside: f64,
    pub summer_inside: f64,
    /// How many times an hour the air is replaced from outside.
    pub air_changes: f64,
    /// People, lights and equipment, in watts for each square metre.
    pub gains: f64,
    /// Heat let through in W/m²K, for types with no `U-Value` of their own.
    pub wall: f64,
    pub window: f64,
    pub door: f64,
    pub roof: f64,
    pub floor: f64,
    /// The share of the sun that comes through glass.
    pub solar_share: f64,
}

impl Default for Climate {
    fn default() -> Self {
        Self {
            winter_outside: -3.0,
            winter_inside: 21.0,
            summer_outside: 30.0,
            summer_inside: 24.0,
            air_changes: 1.0,
            gains: 25.0,
            wall: 0.26,
            window: 1.6,
            door: 1.6,
            roof: 0.16,
            floor: 0.18,
            solar_share: 0.5,
        }
    }
}

impl Climate {
    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        let rest = [
            self.air_changes,
            self.gains,
            self.wall,
            self.window,
            self.door,
            self.roof,
            self.floor,
            self.solar_share,
        ];
        if rest.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Some("no rate can be less than nothing");
        }
        if self.winter_inside < self.winter_outside || self.summer_inside > self.summer_outside {
            return Some("it should be warmer inside in winter, and outside in summer");
        }
        None
    }
}

/// One room. Areas are in square metres, and the rest in watts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RoomLoad {
    pub room: Option<ElementId>,
    pub area: f64,
    /// Of what faces outside.
    pub walls: f64,
    pub windows: f64,
    pub doors: f64,
    pub roof: f64,
    pub floor: f64,
    /// Lost through all of those in winter, and to fresh air.
    pub fabric: f64,
    pub air: f64,
    /// Gained in summer.
    pub warm_fabric: f64,
    pub warm_air: f64,
    pub sun: f64,
    pub gains: f64,
}

impl RoomLoad {
    pub fn heating(&self) -> f64 {
        self.fabric + self.air
    }

    pub fn cooling(&self) -> f64 {
        self.warm_fabric + self.warm_air + self.sun + self.gains
    }
}

/// Heat held by air, in watts for a cubic metre an hour and a degree.
pub(crate) const AIR: f64 = 0.33;

/// The most sun on an upright square metre facing each way, from north round
/// by east, in watts. Typical of the middle latitudes of the northern half of
/// the world.
const SUN: [f64; 8] = [120.0, 350.0, 530.0, 480.0, 420.0, 480.0, 530.0, 350.0];

/// How far apart walls and floors are looked at.
const STEP: f64 = 250.0;

pub(crate) struct Barrier {
    id: ElementId,
    outlines: Vec<Loop>,
    bounds: [f64; 4],
}

/// Walls as they are at the foot of a storey.
pub(crate) fn barriers(model: &BuildingModel, base: f64) -> Vec<Barrier> {
    // Those that are not there at this height can never be found.
    let walls = model.walls().iter().filter_map(|(id, wall)| {
        let outlines = wall.outlines_at(base + 100.0);
        if outlines.is_empty() {
            return None;
        }
        let points = || outlines.iter().flatten();
        let least = |of: fn(&Point2) -> f64| points().map(of).fold(f64::MAX, f64::min);
        let most = |of: fn(&Point2) -> f64| points().map(of).fold(f64::MIN, f64::max);
        let bounds = [least(|p| p.x), least(|p| p.y), most(|p| p.x), most(|p| p.y)];
        Some(Barrier {
            id: *id,
            bounds,
            outlines,
        })
    });
    walls.collect()
}

/// The wall that a point is inside.
pub(crate) fn wall_at(model: &BuildingModel, walls: &[Barrier], p: Point2) -> Option<ElementId> {
    let solid = walls.iter().find(|w| {
        let [x0, y0, x1, y1] = w.bounds;
        let near = (x0..=x1).contains(&p.x) && (y0..=y1).contains(&p.y);
        near && w.outlines.iter().any(|l| contains(l, p))
    });
    // Doors that reach the floor leave a gap in the outline.
    let wall = solid.or_else(|| {
        walls.iter().find(|w| {
            let shape = &model.walls()[&w.id];
            let line = shape.geometry.centerline;
            let half = shape.geometry.width / 2.0;
            let (low, high) = (line.start.x.min(line.end.x), line.start.x.max(line.end.x));
            let (south, north) = (line.start.y.min(line.end.y), line.start.y.max(line.end.y));
            if p.x < low - half || p.x > high + half || p.y < south - half || p.y > north + half {
                return false;
            }
            let off = crate::Line2::new(line.nearest(p), p).length();
            let along = line.distance_along(p);
            let mut doors = shape.openings().iter();
            off <= shape.geometry.width / 2.0 && doors.any(|o| o.from <= along && along <= o.to)
        })
    });
    wall.map(|w| w.id)
}

impl Document {
    /// A type's own `U-Value`, or the usual one.
    pub(crate) fn u_value(&self, id: ElementId, usual: f64) -> f64 {
        let own = self.type_of(id).and_then(|t| self.parameters(t));
        let mut own = own.unwrap_or_default().into_iter();
        match own.find(|p| p.name == "U-Value").and_then(|p| p.value) {
            Some(Value::Number(v)) if v >= 0.0 => v,
            _ => usual,
        }
    }

    /// Heating and cooling for every enclosed room.
    pub fn room_loads(&self, model: &BuildingModel, climate: &Climate) -> Vec<RoomLoad> {
        let heights: Vec<_> = self
            .levels()
            .into_iter()
            .filter_map(|l| Some((l, self.elevation(l).ok()?)))
            .collect();
        let outlines: BTreeMap<_, _> = heights
            .iter()
            .map(|(l, _)| (*l, model.footprint(self, *l)))
            .collect();
        let within = |level: &ElementId, p: Point2| outlines[level].iter().any(|l| contains(l, p));
        let mut known: BTreeMap<ElementId, f64> = BTreeMap::new();
        let mut u =
            |id: ElementId, usual: f64| *known.entry(id).or_insert_with(|| self.u_value(id, usual));
        let mut around: BTreeMap<ElementId, Vec<Barrier>> = BTreeMap::new();
        let mut loads = vec![];
        for room in model.rooms().values().filter(|r| r.scheme.is_none()) {
            let (Some(space), Ok(base)) = (room.enclosure(), self.elevation(room.level)) else {
                continue;
            };
            let walls = around
                .entry(room.level)
                .or_insert_with(|| barriers(model, base));
            let mut load = RoomLoad {
                room: Some(room.id),
                area: room.floor_area() / 1e6,
                ..RoomLoad::default()
            };
            // Watts for each degree.
            let mut leak = 0.0;
            let loops = std::iter::once(&space.outline).chain(&space.islands);
            for edge in loops.flat_map(|l| edges(l)) {
                let length = edge.length();
                let count = (length / STEP).ceil().max(1.0);
                let width = length / count;
                let (dx, dy) = edge.direction_at(0.0);
                // Rooms are on the left of their edges, so outwards is to the right.
                let out = |p: Point2, by: f64| Point2::new(p.x + dy * by, p.y - dx * by);
                let facing = dy.atan2(-dx);
                let sun = SUN[(facing / FRAC_PI_4).round().rem_euclid(8.0) as usize];
                for i in 0..count as u32 {
                    let at = edge.at((f64::from(i) + 0.5) * width);
                    let inside = out(at, 15.0);
                    let Some(wall) = wall_at(model, walls, inside) else {
                        continue;
                    };
                    let shape = &model.walls()[&wall];
                    let beyond = out(at, shape.geometry.width + 60.0);
                    if within(&room.level, beyond) {
                        continue;
                    }
                    let along = shape.geometry.centerline.distance_along(at);
                    let top = room.top.min(shape.top_at(along)).max(room.bottom);
                    let mut solid = (top - room.bottom) * width / 1e6;
                    for o in shape.openings() {
                        let high = o.top.min(room.top) - o.bottom.max(room.bottom);
                        if along < o.from || along > o.to || high <= 0.0 {
                            continue;
                        }
                        let area = high * width / 1e6;
                        solid -= area;
                        match o.category {
                            Category::Doors => {
                                load.doors += area;
                                leak += area * u(o.id, climate.door);
                            }
                            _ => {
                                load.windows += area;
                                leak += area * u(o.id, climate.window);
                                load.sun += area * sun * climate.solar_share;
                            }
                        }
                    }
                    let mut solid = solid.max(0.0);
                    if shape.curtain.is_some() {
                        // The panes of glass here, as much of them as is beside the room.
                        let middle = shape.geometry.centerline;
                        let built = model.components().get(&wall).into_iter();
                        let panes = built.flat_map(|c| &c.prisms);
                        let panes = panes.filter(|p| p.color == crate::Color::GLASS);
                        let panes = panes.filter(|pane| {
                            let s = pane.outline.iter().map(|p| middle.distance_along(*p));
                            let (from, to) =
                                s.fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)));
                            (from..=to).contains(&along)
                        });
                        let high =
                            panes.map(|p| (p.high.min(room.top) - p.low.max(room.bottom)).max(0.0));
                        let glass = (high.sum::<f64>() * width / 1e6).min(solid);
                        solid -= glass;
                        load.windows += glass;
                        leak += glass * u(wall, climate.window);
                        load.sun += glass * sun * climate.solar_share;
                    }
                    load.walls += solid;
                    leak += solid * u(wall, climate.wall);
                }
            }
            let [over, under] = self.exposed(space, base, &heights, &within);
            (load.roof, load.floor) = (over * load.area, under * load.area);
            leak += load.roof * climate.roof + load.floor * climate.floor;
            let air = AIR * climate.air_changes * room.volume() / 1e9;
            let winter = climate.winter_inside - climate.winter_outside;
            let summer = climate.summer_outside - climate.summer_inside;
            (load.fabric, load.air) = (leak * winter, air * winter);
            // The ground stays cool.
            let sunny = leak - load.floor * climate.floor;
            (load.warm_fabric, load.warm_air) = (sunny * summer, air * summer);
            load.gains = load.area * climate.gains;
            loads.push(load);
        }
        loads
    }

    /// The shares of a room with none of the building above it, and below it.
    fn exposed(
        &self,
        space: &crate::Enclosure,
        base: f64,
        heights: &[(ElementId, f64)],
        within: &dyn Fn(&ElementId, Point2) -> bool,
    ) -> [f64; 2] {
        let xs = || space.outline.iter().map(|p| p.x);
        let ys = || space.outline.iter().map(|p| p.y);
        let (x0, x1) = (xs().fold(f64::MAX, f64::min), xs().fold(f64::MIN, f64::max));
        let (y0, y1) = (ys().fold(f64::MAX, f64::min), ys().fold(f64::MIN, f64::max));
        const ROWS: u32 = 20;
        let (mut all, mut over, mut under) = (0, 0, 0);
        for (i, j) in (0..ROWS * ROWS).map(|n| (n % ROWS, n / ROWS)) {
            let part =
                |a: f64, b: f64, i: u32| a + (b - a) * (f64::from(i) + 0.5) / f64::from(ROWS);
            let p = Point2::new(part(x0, x1, i), part(y0, y1, j));
            if !contains(&space.outline, p) || space.islands.iter().any(|l| contains(l, p)) {
                continue;
            }
            all += 1;
            let above = |(l, z): &(ElementId, f64)| *z > base + 1.0 && within(l, p);
            let below = |(l, z): &(ElementId, f64)| *z < base - 1.0 && within(l, p);
            over += u32::from(!heights.iter().any(above));
            under += u32::from(!heights.iter().any(below));
        }
        [over, under].map(|n| f64::from(n) / f64::from(all.max(1)))
    }
}
