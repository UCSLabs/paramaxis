//! An energy model made from the rooms: spaces, what is between them and the
//! weather, and the heating and cooling they need in a year.
//!
//! The sums are the monthly method of ISO 13790, with the sun on each side
//! found from what falls on level ground.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::loads::{Barrier, barriers, wall_at};
use crate::regions::enclosures;
use crate::slab::{contains, edges};
use crate::{
    BuildingModel, Category, Climate, Document, ElementId, Enclosure, Error, Line2, Loop, Point2,
    Result, Transaction,
};

/// What the energy model goes by, saved with the project.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EnergySettings {
    /// Whether the project has an energy model. Its settings outlive it.
    pub created: bool,
    pub climate: Climate,
    /// In degrees, north and east.
    pub latitude: f64,
    pub longitude: f64,
    /// Degrees clockwise from up the plan to true north.
    pub north: f64,
    /// The mean outside in each month, in °C.
    pub temperatures: [f64; 12],
    /// What falls on level ground on a usual day of each month, in kWh/m².
    pub sunshine: [f64; 12],
    /// Hours a week that the building is in use.
    pub hours: f64,
    /// Air changes an hour when it is not.
    pub leakage: f64,
    /// Heat held by the building for each square metre of floor, in kJ/m²K.
    pub storage: f64,
    /// Heat or cold given for each unit of energy bought.
    pub heating_efficiency: f64,
    pub cooling_efficiency: f64,
}

impl Default for EnergySettings {
    /// Round figures of the kind found in the south of England.
    fn default() -> Self {
        Self {
            created: false,
            climate: Climate::default(),
            latitude: 51.5,
            longitude: 0.0,
            north: 0.0,
            temperatures: [
                5.0, 5.5, 7.5, 10.0, 13.0, 16.0, 18.5, 18.0, 15.5, 12.0, 8.0, 5.5,
            ],
            sunshine: [0.7, 1.3, 2.4, 3.7, 4.7, 5.2, 5.0, 4.2, 2.9, 1.6, 0.9, 0.6],
            hours: 50.0,
            leakage: 0.2,
            storage: 165.0,
            heating_efficiency: 0.9,
            cooling_efficiency: 3.0,
        }
    }
}

impl EnergySettings {
    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        if let Some(problem) = self.climate.problem() {
            return Some(problem);
        }
        let temperatures = [
            self.climate.winter_inside,
            self.climate.winter_outside,
            self.climate.summer_inside,
            self.climate.summer_outside,
        ];
        let temperatures = temperatures.iter().chain(&self.temperatures);
        let mut all = temperatures.clone().chain([&self.north]);
        if all.any(|v| !v.is_finite()) || temperatures.clone().any(|v| v.abs() > 100.0) {
            return Some("no temperature can be beyond 100 °C");
        }
        if !(self.latitude.abs() <= 90.0 && self.longitude.abs() <= 180.0) {
            return Some("latitude goes up to 90° and longitude up to 180°");
        }
        if !self.sunshine.iter().all(|v| (0.0..=15.0).contains(v)) {
            return Some("sunshine is from 0 to 15 kWh/m² a day");
        }
        if !(0.0..=168.0).contains(&self.hours) {
            return Some("there are 168 hours in a week");
        }
        if !(self.leakage.is_finite() && self.leakage >= 0.0) {
            return Some("no rate can be less than nothing");
        }
        let above = [
            self.storage,
            self.heating_efficiency,
            self.cooling_efficiency,
        ];
        if !above.iter().all(|v| v.is_finite() && *v > 0.0) {
            return Some("heat storage and efficiencies must be above nothing");
        }
        None
    }

    /// The share of the week that the building is in use.
    fn in_use(&self) -> f64 {
        self.hours / 168.0
    }

    /// Air changes an hour, taking one hour with another.
    fn mean_air_changes(&self) -> f64 {
        let used = self.in_use();
        used * self.climate.air_changes + (1.0 - used) * self.leakage
    }
}

/// What a surface parts a space from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beyond {
    Outside,
    Ground,
    Space(ElementId),
    /// Part of the building that is in no room, taken to be as warm.
    Unused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Wall,
    /// Rooms parted by a line and nothing else.
    Air,
    /// The top of a space.
    Ceiling,
    Floor,
}

/// A hole in a wall, in the wall's own plane.
#[derive(Debug, Clone, PartialEq)]
pub struct EnergyOpening {
    pub element: ElementId,
    pub is_door: bool,
    pub corners: [[f64; 3]; 4],
    /// In square metres.
    pub area: f64,
    /// In W/m²K.
    pub u: f64,
}

/// Something flat round a space. It is named once, by one of the two spaces
/// that it parts.
#[derive(Debug, Clone, PartialEq)]
pub struct EnergySurface {
    pub kind: SurfaceKind,
    pub space: ElementId,
    pub beyond: Beyond,
    /// The wall it stands for.
    pub element: Option<ElementId>,
    /// In millimetres, anticlockwise seen from beyond.
    pub corners: Vec<[f64; 3]>,
    /// Openings included, in square metres.
    pub area: f64,
    /// In W/m²K.
    pub u: f64,
    /// Which way a wall faces, in degrees clockwise from true north.
    pub azimuth: f64,
    pub openings: Vec<EnergyOpening>,
}

impl EnergySurface {
    /// Without its openings, in square metres.
    pub fn solid(&self) -> f64 {
        let holes: f64 = self.openings.iter().map(|o| o.area).sum();
        (self.area - holes).max(0.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnergySpace {
    pub room: ElementId,
    pub name: String,
    pub level: ElementId,
    /// Within its walls, in square metres and cubic metres.
    pub area: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EnergyModel {
    pub spaces: Vec<EnergySpace>,
    pub surfaces: Vec<EnergySurface>,
}

/// One month of the whole building, in kWh.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EnergyMonth {
    /// Lost through the fabric and to fresh air while heating.
    pub loss: f64,
    pub sun: f64,
    pub inside: f64,
    pub heating: f64,
    pub cooling: f64,
}

/// A year, in kWh.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EnergyYear {
    pub months: [EnergyMonth; 12],
    /// The heating and cooling of each space.
    pub spaces: Vec<(ElementId, f64, f64)>,
}

impl EnergyYear {
    pub fn heating(&self) -> f64 {
        self.months.iter().map(|m| m.heating).sum()
    }

    pub fn cooling(&self) -> f64 {
        self.months.iter().map(|m| m.cooling).sum()
    }
}

/// Days in each month, and a day typical of each.
const DAYS: [(f64, f64); 12] = [
    (31.0, 17.0),
    (28.0, 47.0),
    (31.0, 75.0),
    (30.0, 105.0),
    (31.0, 135.0),
    (30.0, 162.0),
    (31.0, 198.0),
    (31.0, 228.0),
    (30.0, 258.0),
    (31.0, 288.0),
    (30.0, 318.0),
    (31.0, 344.0),
];

/// Sunshine sent back up by the ground.
const GROUND_SHINE: f64 = 0.2;

/// What falls on an upright square metre on a usual day of a month, in kWh.
/// `azimuth` is in degrees clockwise from true north.
pub fn upright_sun(latitude: f64, month: usize, level: f64, azimuth: f64) -> f64 {
    let day = DAYS[month].1;
    let tilt = (23.45 * (TAU * (284.0 + day) / 365.0).sin()).to_radians();
    let latitude = latitude.clamp(-89.0, 89.0).to_radians();
    // From noon to sunset, as an angle.
    let sunset = (-latitude.tan() * tilt.tan()).clamp(-1.0, 1.0).acos();
    let beam_up = latitude.cos() * tilt.cos() * sunset.sin() + sunset * latitude.sin() * tilt.sin();
    let above_air = 24.0 / PI * 1.367 * (1.0 + 0.033 * (TAU * day / 365.0).cos()) * beam_up;
    if above_air <= 0.01 {
        // The sun hardly rises.
        return level * (0.5 + GROUND_SHINE / 2.0);
    }
    // How much is scattered by the sky, after Erbs, Klein and Duffie.
    let clear = (level / above_air).clamp(0.3, 0.8);
    let powers = [1.0, clear, clear.powi(2), clear.powi(3)];
    let by = match sunset <= 81.4_f64.to_radians() {
        true => [1.391, -3.560, 4.189, -2.137],
        false => [1.311, -3.022, 3.427, -1.821],
    };
    let scattered: f64 = by.iter().zip(powers).map(|(a, b)| a * b).sum();
    let scattered = level * scattered.clamp(0.0, 1.0);
    // Both added up from sunrise to sunset.
    let from_south = (azimuth - 180.0).to_radians();
    const STEPS: u32 = 240;
    let step = 2.0 * sunset / f64::from(STEPS);
    let facing: f64 = (0..STEPS)
        .map(|i| {
            let hour = -sunset + (f64::from(i) + 0.5) * step;
            let towards = from_south.cos()
                * (tilt.cos() * latitude.sin() * hour.cos() - tilt.sin() * latitude.cos())
                + tilt.cos() * from_south.sin() * hour.sin();
            towards.max(0.0) * step
        })
        .sum();
    let ratio = facing / (2.0 * beam_up);
    (level - scattered) * ratio + scattered / 2.0 + level * GROUND_SHINE / 2.0
}

/// How much of the gains are of use, or of the losses in summer, given the
/// ratio of one to the other.
fn used(ratio: f64, a: f64) -> f64 {
    match ratio {
        r if r <= 0.0 => 1.0,
        r if (r - 1.0).abs() < 1e-6 => a / (a + 1.0),
        r => (1.0 - r.powf(a)) / (1.0 - r.powf(a + 1.0)),
    }
}

impl EnergyModel {
    /// The heating and cooling of every month.
    pub fn year(&self, settings: &EnergySettings) -> EnergyYear {
        let climate = &settings.climate;
        let mut year = EnergyYear::default();
        let ground = settings.temperatures.iter().sum::<f64>() / 12.0;
        for space in &self.spaces {
            // Watts for each degree.
            let (mut to_air, mut to_ground) = (0.0, 0.0);
            // Glass and which way it faces.
            let mut glass = vec![];
            for s in self.surfaces.iter().filter(|s| s.space == space.room) {
                let holes = s.openings.iter().map(|o| o.area * o.u).sum::<f64>();
                let leak = s.solid() * s.u + holes;
                match s.beyond {
                    Beyond::Outside => to_air += leak,
                    Beyond::Ground => to_ground += leak,
                    Beyond::Space(_) | Beyond::Unused => continue,
                }
                let panes = s.openings.iter().filter(|o| !o.is_door);
                glass.push((panes.map(|o| o.area).sum::<f64>(), s.azimuth));
            }
            to_air += crate::loads::AIR * settings.mean_air_changes() * space.volume;
            let held = settings.storage * space.area / 3.6;
            let a = 1.0 + held / (to_air + to_ground).max(1e-9) / 15.0;
            let (mut heating, mut cooling) = (0.0, 0.0);
            for (i, month) in year.months.iter_mut().enumerate() {
                let days = DAYS[i].0;
                let outside = settings.temperatures[i];
                let hours = days * 24.0 / 1000.0;
                let lost = |inside: f64| {
                    (to_air * (inside - outside) + to_ground * (inside - ground)) * hours
                };
                let sun: f64 = glass
                    .iter()
                    .filter(|(area, _)| *area > 0.0)
                    .map(|(area, azimuth)| {
                        let each =
                            upright_sun(settings.latitude, i, settings.sunshine[i], *azimuth);
                        area * climate.solar_share * each * days
                    })
                    .sum();
                let inside = climate.gains * space.area * settings.in_use() * hours;
                let gains = sun + inside;
                let winter = lost(climate.winter_inside);
                let heat = match winter > 0.0 {
                    true => winter - used(gains / winter, a) * gains,
                    false => 0.0,
                };
                let summer = lost(climate.summer_inside);
                let cool = match (summer > 0.0, gains > 0.0) {
                    (true, true) => gains - used(summer / gains, a) * summer,
                    (true, false) => 0.0,
                    // Hotter outside than in, so it only adds.
                    (false, _) => gains - summer,
                };
                let (heat, cool) = (heat.max(0.0), cool.max(0.0));
                month.loss += winter.max(0.0);
                month.sun += sun;
                month.inside += inside;
                month.heating += heat;
                month.cooling += cool;
                heating += heat;
                cooling += cool;
            }
            year.spaces.push((space.room, heating, cooling));
        }
        year
    }

    /// Areas that meet the weather or the ground, in square metres: walls,
    /// glass, doors, roofs and floors.
    pub fn envelope(&self) -> [f64; 5] {
        let mut areas = [0.0; 5];
        for s in &self.surfaces {
            if !matches!(s.beyond, Beyond::Outside | Beyond::Ground) {
                continue;
            }
            match s.kind {
                SurfaceKind::Wall | SurfaceKind::Air => areas[0] += s.solid(),
                SurfaceKind::Ceiling => areas[3] += s.area,
                SurfaceKind::Floor => areas[4] += s.area,
            }
            for o in &s.openings {
                areas[if o.is_door { 2 } else { 1 }] += o.area;
            }
        }
        areas
    }
}

/// A length of a room's edge with one wall behind it and one thing beyond.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Run {
    line: Line2,
    /// From the room's edge to the middle of the wall.
    offset: f64,
    wall: Option<ElementId>,
    beyond: Beyond,
}

/// A room with its edges moved out to the middles of its walls, where they
/// meet those of the rooms beside it.
struct Plan<'a> {
    room: &'a crate::RoomShape,
    runs: Vec<(Run, Line2)>,
    space: Enclosure,
    /// How far it reaches, as least x and y, then most.
    reach: [f64; 4],
}

/// A room to look among: what it is, its shape and how far it reaches.
type Among<'a> = (ElementId, &'a Enclosure, [f64; 4]);

/// How far a loop reaches, as least x and y, then most.
fn reach(points: &Loop) -> [f64; 4] {
    points
        .iter()
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
            [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]
        })
}

/// Whether two reaches overlap, more than touching.
fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] - 1.0 && b[0] < a[2] - 1.0 && a[1] < b[3] - 1.0 && b[1] < a[3] - 1.0
}

/// A point so far to the right of a line, which is out of a room.
fn out(line: Line2, at: f64, by: f64) -> Point2 {
    let (p, (dx, dy)) = (line.at(at), line.direction_at(0.0));
    Point2::new(p.x + dy * by, p.y - dx * by)
}

/// Where two lines would cross if they were long enough.
fn crossing(a: Line2, b: Line2) -> Option<Point2> {
    let (ax, ay) = a.direction_at(0.0);
    let (bx, by) = b.direction_at(0.0);
    let turn = ax * by - ay * bx;
    // Nearly in line.
    if turn.abs() < 0.02 {
        return None;
    }
    let (dx, dy) = (b.start.x - a.start.x, b.start.y - a.start.y);
    let along = (dx * by - dy * bx) / turn;
    Some(Point2::new(a.start.x + ax * along, a.start.y + ay * along))
}

/// How far apart edges are looked at, and how closely a change is found.
const STEP: f64 = 200.0;
const CLOSE: f64 = 1.0;

/// What is at one place on an edge: the wall, its width and what is beyond, if
/// that is not the end of another wall.
pub(crate) type Seen = (Option<ElementId>, f64, Option<Beyond>);

/// Splits an edge wherever the wall behind it or what is beyond changes.
pub(crate) fn split(edge: Line2, look: &dyn Fn(f64) -> Seen) -> Vec<Run> {
    let length = edge.length();
    let count = (length / STEP).ceil().max(2.0) as u32;
    let at = |i: u32| (f64::from(i) + 0.5) * length / f64::from(count);
    // Where each stretch starts, and what it has.
    let mut parts = vec![(0.0, look(at(0)))];
    for i in 1..count {
        let seen = look(at(i));
        let last = parts[parts.len() - 1].1;
        if seen == last {
            continue;
        }
        let (mut low, mut high) = (at(i - 1), at(i));
        while high - low > CLOSE {
            let middle = (low + high) / 2.0;
            match look(middle) == last {
                true => low = middle,
                false => high = middle,
            }
        }
        parts.push(((low + high) / 2.0, seen));
    }
    // The ends of other walls have nothing beyond, so what is either side of
    // them meets in their middles.
    let ends: Vec<f64> = parts.iter().skip(1).map(|p| p.0).chain([length]).collect();
    let stretches: Vec<_> = parts.iter().zip(&ends).collect();
    let known = |p: &&(&(f64, Seen), &f64)| p.0.1.2.is_some();
    let mut runs: Vec<Run> = vec![];
    let mut last_end = 0.0;
    for ((start, (wall, width, beyond)), end) in stretches.iter().filter(known) {
        let from = match runs.last_mut() {
            Some(run) => {
                let meet = (last_end + start) / 2.0;
                run.line = Line2::new(run.line.start, edge.at(meet));
                meet
            }
            None => 0.0,
        };
        last_end = **end;
        let run = Run {
            line: Line2::new(edge.at(from), edge.at(length)),
            offset: width / 2.0,
            wall: *wall,
            beyond: beyond.unwrap_or(Beyond::Unused),
        };
        match runs.last_mut() {
            Some(last) if last.wall == run.wall && last.beyond == run.beyond => {
                last.line = Line2::new(last.line.start, run.line.end);
            }
            _ => runs.push(run),
        }
    }
    if runs.is_empty() {
        let (wall, width, _) = parts[0].1;
        runs.push(Run {
            line: edge,
            offset: width / 2.0,
            wall,
            beyond: Beyond::Unused,
        });
    }
    runs
}

/// Moves runs out to the middles of their walls, joined at the corners.
pub(crate) fn spread(runs: Vec<Run>) -> Vec<(Run, Line2)> {
    let moved = |r: &Run| r.line.offset_left(-r.offset);
    let ends: Vec<(Point2, Point2)> = (0..runs.len())
        .map(|i| {
            // Where this one ends and the next starts.
            let (a, b) = (moved(&runs[i]), moved(&runs[(i + 1) % runs.len()]));
            match crossing(a, b) {
                Some(p) => (p, p),
                None => {
                    let gap = Line2::new(a.end, b.start).length();
                    if gap < 1.0 {
                        (a.end, a.end)
                    } else {
                        (a.end, b.start)
                    }
                }
            }
        })
        .collect();
    let count = runs.len();
    let lines = (0..count).map(|i| Line2::new(ends[(i + count - 1) % count].1, ends[i].0));
    let lines: Vec<_> = lines.collect();
    runs.into_iter().zip(lines).collect()
}

/// The corners of runs end to end.
pub(crate) fn around(runs: &[(Run, Line2)]) -> Loop {
    let mut points: Loop = vec![];
    for p in runs.iter().flat_map(|(_, l)| [l.start, l.end]) {
        let same = |q: &Point2| Line2::new(*q, p).length() < 0.5;
        if !points.last().is_some_and(same) {
            points.push(p);
        }
    }
    while points.len() > 1 && Line2::new(points[0], points[points.len() - 1]).length() < 0.5 {
        points.pop();
    }
    points
}

/// One loop for a shape with islands, by cutting across to each.
fn cut_open(shape: &Enclosure) -> Loop {
    let mut outline = shape.outline.clone();
    for island in &shape.islands {
        let pairs = (0..outline.len()).flat_map(|i| (0..island.len()).map(move |j| (i, j)));
        let apart = |(i, j): &(usize, usize)| Line2::new(outline[*i], island[*j]).length();
        let Some((i, j)) = pairs.min_by(|a, b| apart(a).total_cmp(&apart(b))) else {
            continue;
        };
        let (there, back) = (outline[i], island[j]);
        let round = island[j..].iter().chain(&island[..j]).copied();
        let way: Vec<_> = round.chain([back, there]).collect();
        outline.splice(i + 1..i + 1, way);
    }
    outline
}

impl Document {
    /// What the energy model goes by, whether or not there is one.
    pub fn energy(&self) -> EnergySettings {
        self.project().energy.unwrap_or_default()
    }

    /// Spaces and surfaces from the rooms as they are now.
    pub fn energy_model(&self, model: &BuildingModel, settings: &EnergySettings) -> EnergyModel {
        let climate = &settings.climate;
        let enclosed = || {
            let rooms = model.rooms().values().filter(|r| r.scheme.is_none());
            rooms.filter_map(|r| r.enclosure().map(|e| (r, e)))
        };
        let mut walls: BTreeMap<ElementId, (Vec<Barrier>, Vec<Loop>)> = BTreeMap::new();
        for (room, _) in enclosed() {
            if let Ok(base) = self.elevation(room.level) {
                let entry = walls.entry(room.level);
                entry.or_insert_with(|| (barriers(model, base), model.footprint(self, room.level)));
            }
        }
        // The rooms on each level, with how far each reaches, to look among.
        let mut on: BTreeMap<ElementId, Vec<Among<'_>>> = BTreeMap::new();
        for (room, space) in enclosed() {
            let reach = reach(&space.outline);
            on.entry(room.level)
                .or_default()
                .push((room.id, space, reach));
        }
        let plans: Vec<Plan<'_>> = enclosed()
            .filter_map(|(room, space)| {
                let (barriers, footprint) = walls.get(&room.level)?;
                let look = |edge: Line2, along: f64| {
                    let wall = wall_at(model, barriers, out(edge, along, 15.0));
                    let width = wall.map_or(0.0, |w| model.walls()[&w].geometry.width);
                    let probe = out(edge, along, width + 60.0);
                    let mut others = on.get(&room.level).into_iter().flatten();
                    let other = others.find(|(_, e, [x0, y0, x1, y1])| {
                        (*x0..=*x1).contains(&probe.x)
                            && (*y0..=*y1).contains(&probe.y)
                            && e.contains(probe)
                    });
                    let beyond = match other {
                        Some((id, _, _)) => Some(Beyond::Space(*id)),
                        None if wall_at(model, barriers, probe).is_some() => None,
                        None if footprint.iter().any(|l| contains(l, probe)) => {
                            Some(Beyond::Unused)
                        }
                        None => Some(Beyond::Outside),
                    };
                    (wall, width, beyond)
                };
                let walked = |points: &Loop| {
                    let runs = edges(points).filter(|e| e.length() > 1.0);
                    let runs = runs.flat_map(|e| split(e, &|along| look(e, along)));
                    spread(runs.collect())
                };
                let outline = walked(&space.outline);
                let islands: Vec<_> = space.islands.iter().map(walked).collect();
                let space = Enclosure {
                    outline: around(&outline),
                    islands: islands.iter().map(|l| around(l)).collect(),
                };
                let runs = outline.into_iter().chain(islands.into_iter().flatten());
                Some(Plan {
                    room,
                    runs: runs.collect(),
                    reach: reach(&space.outline),
                    space,
                })
            })
            .collect();

        let mut made = EnergyModel::default();
        for plan in &plans {
            let room = plan.room;
            made.spaces.push(EnergySpace {
                room: room.id,
                name: format!("{} {}", room.number, room.name).trim().into(),
                level: room.level,
                area: room.floor_area() / 1e6,
                volume: room.volume() / 1e9,
            });
            for (run, line) in &plan.runs {
                // The other room has it.
                if matches!(run.beyond, Beyond::Space(other) if other < room.id)
                    || line.length() < 1.0
                {
                    continue;
                }
                made.surfaces
                    .push(self.upright_surface(model, room, run, *line, settings));
            }
        }
        // Floors and ceilings, cut up by the rooms above.
        let lowest = plans.iter().map(|p| p.room.bottom).fold(f64::MAX, f64::min);
        for plan in &plans {
            let room = plan.room;
            // Only those over or under some of it can cut it up.
            let above = |p: &&Plan<'_>| {
                p.room.bottom > room.bottom + 1000.0
                    && p.room.bottom <= room.top + 600.0
                    && overlap(p.reach, plan.reach)
            };
            let below = |p: &&Plan<'_>| {
                room.bottom > p.room.bottom + 1000.0
                    && room.bottom <= p.room.top + 600.0
                    && overlap(p.reach, plan.reach)
            };
            for (shape, other) in overlaid(plan, plans.iter().filter(above)) {
                let beyond = match other {
                    Some(other) => Beyond::Space(other),
                    None => match self.built_at(model, &shape, |z| z > room.bottom + 1000.0) {
                        true => Beyond::Unused,
                        false => Beyond::Outside,
                    },
                };
                made.surfaces.push(level_surface(
                    SurfaceKind::Ceiling,
                    room.id,
                    beyond,
                    &shape,
                    room.top,
                    climate.roof,
                ));
            }
            for (shape, other) in overlaid(plan, plans.iter().filter(below)) {
                // The room underneath has those.
                if other.is_some() {
                    continue;
                }
                let beyond = match room.bottom < lowest + 1000.0 {
                    true => Beyond::Ground,
                    false => match self.built_at(model, &shape, |z| z < room.bottom - 1000.0) {
                        true => Beyond::Unused,
                        false => Beyond::Outside,
                    },
                };
                made.surfaces.push(level_surface(
                    SurfaceKind::Floor,
                    room.id,
                    beyond,
                    &shape,
                    room.bottom,
                    climate.floor,
                ));
            }
        }
        made
    }

    /// Whether the building covers the middle of a shape at other heights.
    fn built_at(
        &self,
        model: &BuildingModel,
        shape: &Enclosure,
        there: impl Fn(f64) -> bool,
    ) -> bool {
        let Some(p) = shape.middle() else {
            return false;
        };
        let mut levels = self.levels().into_iter();
        levels.any(|l| {
            self.elevation(l).is_ok_and(&there)
                && model.footprint(self, l).iter().any(|o| contains(o, p))
        })
    }

    fn upright_surface(
        &self,
        model: &BuildingModel,
        room: &crate::RoomShape,
        run: &Run,
        line: Line2,
        settings: &EnergySettings,
    ) -> EnergySurface {
        let climate = &settings.climate;
        let (low, high) = (room.bottom, room.top);
        let (dx, dy) = line.direction_at(0.0);
        let length = line.length();
        // The corners of part of it.
        let face = |from: f64, to: f64, low: f64, high: f64| {
            let (a, b) = (line.at(from), line.at(to));
            [
                [a.x, a.y, low],
                [b.x, b.y, low],
                [b.x, b.y, high],
                [a.x, a.y, high],
            ]
        };
        let mut openings = vec![];
        let shape = run.wall.map(|w| (w, &model.walls()[&w]));
        if let Some((wall, shape)) = shape {
            let middle = shape.geometry.centerline;
            let [s0, s1] = [line.start, line.end].map(|p| middle.distance_along(p));
            // Runs the other way to the wall, or the same.
            let place = |s: f64| (s - s0) / (s1 - s0) * length;
            if shape.curtain.is_some() && (s1 - s0).abs() >= 1.0 {
                // Each pane of glass, as much of it as is beside the room.
                let built = model.components().get(&wall).into_iter();
                let panes = built.flat_map(|c| &c.prisms);
                let panes = panes.filter(|p| p.color == crate::Color::GLASS);
                for pane in panes {
                    let along = pane.outline.iter().map(|p| middle.distance_along(*p));
                    let (from, to) =
                        along.fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)));
                    let (from, to) = (from.max(s0.min(s1)), to.min(s0.max(s1)));
                    let (bottom, top) = (pane.low.max(low), pane.high.min(high));
                    if to - from < 10.0 || top - bottom < 10.0 {
                        continue;
                    }
                    let (a, b) = (place(from), place(to));
                    let (a, b) = (a.min(b), a.max(b));
                    openings.push(EnergyOpening {
                        element: wall,
                        is_door: false,
                        corners: face(a, b, bottom, top),
                        area: (b - a) * (top - bottom) / 1e6,
                        u: self.u_value(wall, climate.window),
                    });
                }
            }
            let holes = match shape.curtain.is_some() || (s1 - s0).abs() < 1.0 {
                true => &[][..],
                false => shape.openings(),
            };
            for o in holes {
                let (from, to) = (o.from.max(s0.min(s1)), o.to.min(s0.max(s1)));
                let (bottom, top) = (o.bottom.max(low), o.top.min(high));
                if to - from < 10.0 || top - bottom < 10.0 {
                    continue;
                }
                let (a, b) = (place(from), place(to));
                let (a, b) = (a.min(b), a.max(b));
                let is_door = o.category == Category::Doors;
                let usual = if is_door {
                    climate.door
                } else {
                    climate.window
                };
                openings.push(EnergyOpening {
                    element: o.id,
                    is_door,
                    corners: face(a, b, bottom, top),
                    area: (b - a) * (top - bottom) / 1e6,
                    u: self.u_value(o.id, usual),
                });
            }
        }
        let kind = match run.wall {
            Some(_) => SurfaceKind::Wall,
            None => SurfaceKind::Air,
        };
        // Outwards is to the right, and bearings run clockwise.
        let bearing = dy.atan2(-dx).to_degrees() - settings.north;
        EnergySurface {
            kind,
            space: room.id,
            beyond: run.beyond,
            element: run.wall,
            corners: face(0.0, length, low, high).to_vec(),
            area: length * (high - low) / 1e6,
            u: run.wall.map_or(0.0, |w| self.u_value(w, climate.wall)),
            azimuth: bearing.rem_euclid(360.0),
            openings,
        }
    }
}

/// The parts of a room with each of some others over or under them, or none.
fn overlaid<'a>(
    plan: &Plan<'_>,
    others: impl Iterator<Item = &'a Plan<'a>>,
) -> Vec<(Enclosure, Option<ElementId>)> {
    let others: Vec<_> = others.collect();
    if others.is_empty() {
        return vec![(plan.space.clone(), None)];
    }
    let of = |e: &Enclosure| -> Vec<Line2> {
        let loops = std::iter::once(&e.outline).chain(&e.islands);
        loops.flat_map(|l| edges(l)).collect()
    };
    let mut lines = of(&plan.space);
    lines.extend(others.iter().flat_map(|o| of(&o.space)));
    let parts = enclosures(&lines).into_iter().filter_map(|part| {
        // Slivers come of walls that are not quite over one another.
        let at = part.middle().filter(|_| part.area() > 1e4)?;
        plan.space.contains(at).then(|| {
            let over = others.iter().find(|o| o.space.contains(at));
            (part, over.map(|o| o.room.id))
        })
    });
    parts.collect()
}

fn level_surface(
    kind: SurfaceKind,
    space: ElementId,
    beyond: Beyond,
    shape: &Enclosure,
    height: f64,
    u: f64,
) -> EnergySurface {
    let mut points = cut_open(shape);
    if kind == SurfaceKind::Floor {
        points.reverse();
    }
    EnergySurface {
        kind,
        space,
        beyond,
        element: None,
        corners: points.iter().map(|p| [p.x, p.y, height]).collect(),
        area: shape.area() / 1e6,
        u,
        azimuth: 0.0,
        openings: vec![],
    }
}

impl Transaction<'_> {
    /// Changes what the energy model goes by, and whether there is one.
    pub fn set_energy(&mut self, settings: EnergySettings) -> Result<()> {
        if let Some(problem) = settings.problem() {
            return Err(Error::InvalidValue(problem.into()));
        }
        let mut project = self.project();
        project.energy = Some(settings);
        self.set_project(project)
    }
}
