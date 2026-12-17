//! Ducts, pipes, trays and conduits, the systems that they belong to, and
//! electrical circuits.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::model::{Record, Shape};
use crate::structure::{Profile, Strip, member_of, upright};
use crate::transaction::{Transaction, check_name, check_points};
use crate::{
    BuildingModel, BuiltIn, Category, Color, ComponentShape, Document, ElementId, Error, Line2,
    Point2, Result, Transform, Value,
};

/// What a run carries things in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunKind {
    Duct,
    RoundDuct,
    Pipe,
    CableTray,
    Conduit,
}

impl RunKind {
    pub fn category(self) -> Category {
        match self {
            Self::Duct | Self::RoundDuct => Category::Ducts,
            Self::Pipe => Category::Pipes,
            Self::CableTray => Category::CableTrays,
            Self::Conduit => Category::Conduits,
        }
    }

    pub fn is_round(self) -> bool {
        matches!(self, Self::RoundDuct | Self::Pipe | Self::Conduit)
    }

    /// Width and height to start with.
    pub fn usual_size(self) -> [f64; 2] {
        match self {
            Self::Duct => [400.0, 250.0],
            Self::RoundDuct => [250.0; 2],
            Self::Pipe => [28.0; 2],
            Self::CableTray => [300.0, 60.0],
            Self::Conduit => [25.0; 2],
        }
    }

    fn suits(self, class: SystemClass) -> bool {
        use SystemClass::*;
        match self {
            Self::Duct | Self::RoundDuct => {
                matches!(class, SupplyAir | ReturnAir | ExhaustAir | OutsideAir)
            }
            Self::Pipe => matches!(
                class,
                ColdWater
                    | HotWater
                    | Drainage
                    | Vent
                    | HeatingFlow
                    | HeatingReturn
                    | Gas
                    | FireProtection
            ),
            Self::CableTray | Self::Conduit => matches!(class, Power | Data),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemClass {
    SupplyAir,
    ReturnAir,
    ExhaustAir,
    OutsideAir,
    ColdWater,
    HotWater,
    Drainage,
    Vent,
    HeatingFlow,
    HeatingReturn,
    Gas,
    FireProtection,
    Power,
    Data,
}

impl SystemClass {
    pub const ALL: [Self; 14] = [
        Self::SupplyAir,
        Self::ReturnAir,
        Self::ExhaustAir,
        Self::OutsideAir,
        Self::ColdWater,
        Self::HotWater,
        Self::Drainage,
        Self::Vent,
        Self::HeatingFlow,
        Self::HeatingReturn,
        Self::Gas,
        Self::FireProtection,
        Self::Power,
        Self::Data,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SupplyAir => "Supply Air",
            Self::ReturnAir => "Return Air",
            Self::ExhaustAir => "Exhaust Air",
            Self::OutsideAir => "Outside Air",
            Self::ColdWater => "Domestic Cold Water",
            Self::HotWater => "Domestic Hot Water",
            Self::Drainage => "Sanitary",
            Self::Vent => "Vent",
            Self::HeatingFlow => "Heating Flow",
            Self::HeatingReturn => "Heating Return",
            Self::Gas => "Gas",
            Self::FireProtection => "Fire Protection",
            Self::Power => "Power",
            Self::Data => "Data",
        }
    }

    fn color(self) -> Color {
        let (r, g, b) = match self {
            Self::SupplyAir => (95, 150, 215),
            Self::ReturnAir => (215, 130, 175),
            Self::ExhaustAir => (165, 165, 100),
            Self::OutsideAir => (110, 190, 165),
            Self::ColdWater => (50, 115, 215),
            Self::HotWater => (215, 75, 60),
            Self::Drainage => (120, 95, 70),
            Self::Vent => (150, 190, 120),
            Self::HeatingFlow => (225, 120, 45),
            Self::HeatingReturn => (185, 150, 80),
            Self::Gas => (225, 195, 45),
            Self::FireProtection => (200, 35, 45),
            Self::Power => (130, 135, 145),
            Self::Data => (95, 165, 120),
        };
        Color { r, g, b }
    }
}

/// Everything that carries the same thing for the same purpose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceSystem {
    pub name: String,
    pub class: SystemClass,
    pub color: Color,
}

/// A straight length of duct, pipe, tray or conduit. One that goes straight
/// up has both ends at one place in plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Run {
    pub level: ElementId,
    pub from: Point2,
    pub to: Point2,
    /// Heights of the middle of each end above the level.
    pub ends: [f64; 2],
    /// The same twice if it is round.
    pub size: [f64; 2],
    pub system: ElementId,
    /// Litres a second.
    #[serde(default)]
    pub flow: f64,
}

/// Devices fed from one way of a panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Circuit {
    pub number: u32,
    pub panel: ElementId,
    /// In amps.
    pub rating: f64,
    pub(crate) members: BTreeSet<ElementId>,
}

impl Circuit {
    pub fn members(&self) -> &BTreeSet<ElementId> {
        &self.members
    }
}

/// How runs meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FittingKind {
    Elbow,
    Tee,
    Cross,
    /// Between two sizes in a straight line.
    Transition,
    /// Between two lengths in a straight line.
    Coupling,
}

impl FittingKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Elbow => "Elbow",
            Self::Tee => "Tee",
            Self::Cross => "Cross",
            Self::Transition => "Transition",
            Self::Coupling => "Coupling",
        }
    }
}

/// Where runs meet, which needs a fitting.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitting {
    pub kind: FittingKind,
    pub at: Point2,
    pub elevation: f64,
    /// The runs that meet, the one it counts as part of first.
    pub runs: Vec<ElementId>,
}

pub(crate) type Spot = [f64; 3];

/// Ends closer than this are joined.
const JOINED: f64 = 5.0;

pub(crate) fn away(a: Spot, b: Spot) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// Size of the squares that runs are sorted into.
const LANE: f64 = 1000.0;

fn lane(p: [f64; 2]) -> [i64; 2] {
    p.map(|v| (v / LANE).floor() as i64)
}

fn cell(p: Spot) -> [i64; 3] {
    p.map(|v| (v / 50.0).floor() as i64)
}

impl Run {
    pub fn transform(&mut self, by: &Transform) {
        self.from = by.apply(self.from);
        self.to = by.apply(self.to);
    }

    pub fn length(&self) -> f64 {
        Line2::new(self.from, self.to)
            .length()
            .hypot(self.ends[1] - self.ends[0])
    }

    fn spots(&self, elevation: f64) -> [Spot; 2] {
        let [a, b] = self.ends.map(|z| z + elevation);
        [[self.from.x, self.from.y, a], [self.to.x, self.to.y, b]]
    }

    pub(crate) fn check(&self) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        check_points(&[self.from, self.to])?;
        if !self.ends.iter().all(|v| v.is_finite()) || self.length() < MIN_SIZE {
            return invalid("that run has no length");
        }
        if !self.size.iter().all(|v| v.is_finite() && *v >= MIN_SIZE) {
            return invalid("that run has no size");
        }
        match self.flow.is_finite() && self.flow >= 0.0 {
            true => Ok(()),
            false => invalid("flow cannot be less than nothing"),
        }
    }

    pub(crate) const BUILT_INS: &'static [BuiltIn] = &[
        BuiltIn::Level,
        BuiltIn::StartOffset,
        BuiltIn::EndOffset,
        BuiltIn::System,
        BuiltIn::OpeningWidth,
        BuiltIn::OpeningHeight,
        BuiltIn::Length,
        BuiltIn::Slope,
        BuiltIn::Flow,
        BuiltIn::Velocity,
        BuiltIn::Mark,
        BuiltIn::Comments,
        BuiltIn::PhaseCreated,
        BuiltIn::PhaseDemolished,
    ];

    /// The same for one that is round.
    pub(crate) const ROUND_BUILT_INS: &'static [BuiltIn] = &[
        BuiltIn::Level,
        BuiltIn::StartOffset,
        BuiltIn::EndOffset,
        BuiltIn::System,
        BuiltIn::RunDiameter,
        BuiltIn::Length,
        BuiltIn::Slope,
        BuiltIn::Flow,
        BuiltIn::Velocity,
        BuiltIn::Mark,
        BuiltIn::Comments,
        BuiltIn::PhaseCreated,
        BuiltIn::PhaseDemolished,
    ];
}

/// Runs by where their ends are, for finding what meets.
pub(crate) struct Network {
    pub spots: BTreeMap<ElementId, [Spot; 2]>,
    ends: BTreeMap<[i64; 3], Vec<(ElementId, usize)>>,
    /// Runs by the squares of the plan that they pass through or near.
    lanes: BTreeMap<[i64; 2], BTreeSet<ElementId>>,
    /// The kind and the system of each.
    pub kinds: BTreeMap<ElementId, (RunKind, ElementId)>,
}

impl Network {
    pub fn new(doc: &Document, includes: impl Fn(ElementId) -> bool) -> Self {
        let mut network = Self {
            spots: BTreeMap::new(),
            ends: BTreeMap::new(),
            lanes: BTreeMap::new(),
            kinds: BTreeMap::new(),
        };
        for (id, instance) in doc.instances() {
            if let Shape::Run(run) = &instance.shape
                && let (Ok(elevation), Some(kind)) =
                    (doc.elevation(run.level), doc.run_kind(instance.type_id))
                && includes(id)
            {
                let spots = run.spots(elevation);
                network.spots.insert(id, spots);
                network.kinds.insert(id, (kind, run.system));
                let [a, b] = spots;
                let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / (LANE / 2.0))
                    .ceil()
                    .max(1.0);
                for i in 0..=steps as u32 {
                    let t = f64::from(i) / steps;
                    let at = [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
                    network.lanes.entry(lane(at)).or_default().insert(id);
                }
                for (end, spot) in spots.into_iter().enumerate() {
                    network.ends.entry(cell(spot)).or_default().push((id, end));
                }
            }
        }
        network
    }

    /// Whether two runs could be joined if they met.
    fn alike(&self, a: ElementId, b: ElementId) -> bool {
        let of = |id| self.kinds.get(&id);
        match (of(a), of(b)) {
            (Some((a, s)), Some((b, t))) => a.category() == b.category() && s == t,
            _ => false,
        }
    }

    /// Ends of runs at a place.
    fn at(&self, spot: Spot) -> Vec<(ElementId, usize)> {
        let [x, y, z] = cell(spot);
        let mut found = vec![];
        for (dx, dy, dz) in (0..27).map(|i| (i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1)) {
            let here = self.ends.get(&[x + dx, y + dy, z + dz]);
            let near = here.into_iter().flatten();
            found.extend(near.filter(|(id, end)| away(self.spots[id][*end], spot) <= JOINED));
        }
        found.sort();
        found
    }

    /// Runs that pass through a place without ending there.
    fn through(&self, spot: Spot) -> Vec<ElementId> {
        let passes = |[a, b]: &[Spot; 2]| {
            let length = away(*a, *b);
            let along: f64 = (0..3)
                .map(|i| (spot[i] - a[i]) * (b[i] - a[i]) / length)
                .sum();
            let on = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * along / length);
            along > JOINED && along < length - JOINED && away(on, spot) <= JOINED
        };
        let [x, y] = lane([spot[0], spot[1]]);
        let around = (0..9).filter_map(|i| self.lanes.get(&[x + i % 3 - 1, y + i / 3 - 1]));
        let near: BTreeSet<_> = around.flatten().copied().collect();
        near.into_iter()
            .filter(|id| passes(&self.spots[id]))
            .collect()
    }

    /// Everything that meets at an end of a run, itself included.
    pub fn meeting(&self, id: ElementId, end: usize) -> (Vec<(ElementId, usize)>, Vec<ElementId>) {
        let spot = self.spots[&id][end];
        let ends = self.at(spot).into_iter();
        let ends = ends.filter(|(other, _)| *other == id || self.alike(id, *other));
        let through = self.through(spot).into_iter();
        (
            ends.collect(),
            through.filter(|other| self.alike(id, *other)).collect(),
        )
    }

    /// Which way a run goes from one of its ends.
    fn heading(&self, id: ElementId, end: usize) -> Spot {
        let spots = self.spots[&id];
        let (a, b) = (spots[end], spots[1 - end]);
        let length = away(a, b);
        [0, 1, 2].map(|i| (b[i] - a[i]) / length)
    }

    fn fitting(&self, doc: &Document, id: ElementId, end: usize) -> Option<Fitting> {
        let (ends, through) = self.meeting(id, end);
        // Counted once, with the first of those that end there.
        if ends.first() != Some(&(id, end)) {
            return None;
        }
        let size = |id: ElementId| doc.run(id).map(|r| r.size).ok();
        let kind = match (ends.len(), through.len()) {
            (1, 0) => return None,
            (2, 0) => {
                let [a, b] = [ends[0], ends[1]].map(|(id, end)| self.heading(id, end));
                let dot: f64 = (0..3).map(|i| a[i] * b[i]).sum();
                let straight = dot < -0.999;
                match (straight, size(ends[0].0) == size(ends[1].0)) {
                    (true, true) => FittingKind::Coupling,
                    (true, false) => FittingKind::Transition,
                    (false, _) => FittingKind::Elbow,
                }
            }
            (3, 0) | (1, _) => FittingKind::Tee,
            _ => FittingKind::Cross,
        };
        let [x, y, z] = self.spots[&id][end];
        let runs = ends.iter().map(|(id, _)| *id).chain(through);
        Some(Fitting {
            kind,
            at: Point2::new(x, y),
            elevation: z,
            runs: runs.collect(),
        })
    }
}

impl Document {
    pub(crate) fn run(&self, id: ElementId) -> Result<&Run> {
        match &self.instance(id)?.shape {
            Shape::Run(run) => Ok(run),
            _ => Err(wrong_kind(id, "duct, pipe, tray or conduit")),
        }
    }

    pub fn run_kind(&self, type_id: ElementId) -> Option<RunKind> {
        self.type_record(type_id).ok()?.run
    }

    pub fn systems(&self) -> Vec<ElementId> {
        let systems = self
            .others()
            .filter(|(_, r)| matches!(r, Record::System(_)));
        systems.map(|(id, _)| id).collect()
    }

    pub fn system(&self, id: ElementId) -> Result<&ServiceSystem> {
        match self.record(id)? {
            Record::System(system) => Ok(system),
            _ => Err(wrong_kind(id, "system")),
        }
    }

    /// Systems that a kind of run could be part of.
    pub fn systems_for(&self, kind: RunKind) -> Vec<ElementId> {
        let mut systems = self.systems();
        systems.retain(|s| self.system(*s).is_ok_and(|s| kind.suits(s.class)));
        systems
    }

    /// The system of a run.
    pub fn system_of(&self, id: ElementId) -> Option<ElementId> {
        self.run(id).ok().map(|r| r.system)
    }

    /// The middles of the pipes and conduits on a level.
    pub fn thin_runs(&self, level: ElementId) -> Vec<(ElementId, Line2)> {
        let thin = |i: &crate::model::Instance| {
            let category = self.run_kind(i.type_id).map(|k| k.category());
            matches!(category, Some(Category::Pipes | Category::Conduits))
        };
        let lines = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Run(r) if r.level == level && thin(i) => Some((id, Line2::new(r.from, r.to))),
            _ => None,
        });
        // Those that go straight up are still shown as they are.
        lines.filter(|(_, l)| l.length() >= MIN_SIZE).collect()
    }

    /// Where runs go on a level, for snapping to.
    pub fn run_lines(&self, level: ElementId) -> Vec<Line2> {
        let lines = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Run(r) if r.level == level => Some(Line2::new(r.from, r.to)),
            _ => None,
        });
        lines.filter(|l| l.length() >= MIN_SIZE).collect()
    }

    /// How high a run is where it passes a place in plan, if there is one of
    /// the same kind and system there.
    pub fn run_height_at(
        &self,
        level: ElementId,
        at: Point2,
        kind: RunKind,
        system: ElementId,
    ) -> Option<f64> {
        let alike = |i: &crate::model::Instance| {
            self.run_kind(i.type_id)
                .is_some_and(|k| k.category() == kind.category())
        };
        self.instances().find_map(|(_, i)| match &i.shape {
            Shape::Run(run) if run.level == level && run.system == system && alike(i) => {
                let line = Line2::new(run.from, run.to);
                let length = line.length();
                let near = |p: Point2| Line2::new(p, at).length() <= JOINED;
                if length < MIN_SIZE {
                    return near(run.from).then_some(run.ends[1]);
                }
                let along = line.distance_along(at);
                near(line.nearest(at))
                    .then(|| run.ends[0] + (run.ends[1] - run.ends[0]) * along / length)
            }
            _ => None,
        })
    }

    /// The level that an element stands on.
    pub fn level_of(&self, id: ElementId) -> Option<ElementId> {
        self.base_level(id)
    }

    /// Every fitting that the runs need.
    pub fn fittings(&self, model: &BuildingModel) -> Vec<Fitting> {
        let network = Network::new(self, |id| model.includes(self, id));
        let ends = network.spots.keys().flat_map(|id| [(*id, 0), (*id, 1)]);
        ends.filter_map(|(id, end)| network.fitting(self, id, end))
            .collect()
    }

    /// What a run is made of, with the fittings that count as part of it.
    pub(crate) fn run_shape(&self, id: ElementId, network: &Network) -> Option<ComponentShape> {
        let run = self.run(id).ok()?;
        let kind = self.run_kind(self.type_of(id).ok()?)?;
        let color = self.system(run.system).ok()?.color;
        let elevation = self.elevation(run.level).ok()?;
        let heights = run.ends.map(|z| z + elevation);
        let line = Line2::new(run.from, run.to);
        let [width, height] = run.size;
        let (w, h) = (width / 2.0, height / 2.0);
        let profile = match kind.is_round() {
            true => Profile::Round { diameter: width },
            false => Profile::Rectangle { width, height },
        };
        let mut prisms = if line.length() < MIN_SIZE {
            let range = [heights[0].min(heights[1]), heights[0].max(heights[1])];
            upright(&profile, run.from, 0.0, range, color)
        } else if kind == RunKind::CableTray {
            let side = 4.0_f64.min(h);
            let strips: [Strip; 3] = [
                [-w, w, -h, side - h],
                [-w, side - w, side - h, h],
                [w - side, w, side - h, h],
            ];
            member_of(&strips, line, heights, color)
        } else {
            let mut parts = member_of(&profile.strips(), line, heights, color);
            if kind.is_round() {
                // From above, only the widest of the slices makes an outline.
                let middle = parts.len() / 2;
                for (i, part) in parts.iter_mut().enumerate() {
                    part.in_plan = i == middle;
                }
            }
            parts
        };
        let dark = |v: u8| (f64::from(v) * 0.82) as u8;
        let dark = Color {
            r: dark(color.r),
            g: dark(color.g),
            b: dark(color.b),
        };
        for end in 0..2 {
            let Some(fitting) = network.fitting(self, id, end) else {
                continue;
            };
            let sizes = fitting
                .runs
                .iter()
                .filter_map(|r| Some(self.run(*r).ok()?.size));
            let most = sizes.fold([0.0, 0.0_f64], |a, b| [a[0].max(b[0]), a[1].max(b[1])]);
            let lip = (most[0] * 0.06).clamp(2.0, 25.0);
            let (dx, dy) = match line.length() >= MIN_SIZE {
                true => line.direction_at(0.0),
                false => (1.0, 0.0),
            };
            let across = most[0] + lip * 2.0;
            let profile = match kind.is_round() {
                true => Profile::Round { diameter: across },
                false => Profile::Rectangle {
                    width: across,
                    height: across,
                },
            };
            let half = most[1] / 2.0 + lip;
            let range = [fitting.elevation - half, fitting.elevation + half];
            prisms.extend(upright(&profile, fitting.at, dy.atan2(dx), range, dark));
        }
        Some(ComponentShape {
            id,
            category: kind.category(),
            position: run.from,
            prisms,
            symbol: if line.length() < MIN_SIZE {
                vec![]
            } else {
                vec![line]
            },
            strokes: vec![],
            lines: vec![],
            cloud: None,
        })
    }

    /// The area of the inside of a run, in square millimetres.
    fn bore(&self, run: &Run, kind: RunKind) -> f64 {
        match kind.is_round() {
            true => run.size[0] * run.size[0] * TAU / 8.0,
            false => run.size[0] * run.size[1],
        }
    }

    pub(crate) fn run_value(&self, id: ElementId, b: BuiltIn) -> Result<Option<Value>> {
        use BuiltIn as B;
        let run = self.run(id)?;
        let round = |v: f64| Value::Number((v * 100.0).round() / 100.0);
        Ok(Some(match b {
            B::Level => Value::Element(Some(run.level)),
            B::StartOffset => Value::Length(run.ends[0]),
            B::EndOffset => Value::Length(run.ends[1]),
            B::System => Value::Element(Some(run.system)),
            B::OpeningWidth | B::RunDiameter => Value::Length(run.size[0]),
            B::OpeningHeight => Value::Length(run.size[1]),
            B::Length => Value::Length(run.length()),
            B::Slope => {
                let along = Line2::new(run.from, run.to).length();
                let rise = run.ends[1] - run.ends[0];
                round(if along < MIN_SIZE {
                    0.0
                } else {
                    rise / along * 100.0
                })
            }
            B::Flow => Value::Number(run.flow),
            B::Velocity => {
                let kind = self.run_kind(self.type_of(id)?);
                let kind = kind.ok_or_else(|| wrong_kind(id, "run"))?;
                // Litres a second through square millimetres.
                round(run.flow * 1000.0 / self.bore(run, kind))
            }
            _ => return Ok(None),
        }))
    }

    /// Whether a component reaches a place, as far as joining to it goes.
    pub(crate) fn touches(shape: &ComponentShape, [x, y, z]: Spot) -> bool {
        const REACH: f64 = 100.0;
        shape.real_parts().any(|p| {
            let (low, high) = p.extent();
            let range = |f: fn(&Point2) -> f64| {
                let values = || p.outline.iter().map(f);
                let low = values().fold(f64::MAX, f64::min);
                (low - REACH, values().fold(f64::MIN, f64::max) + REACH)
            };
            let ((x0, x1), (y0, y1)) = (range(|q| q.x), range(|q| q.y));
            (x0..=x1).contains(&x)
                && (y0..=y1).contains(&y)
                && (low - REACH..=high + REACH).contains(&z)
        })
    }

    /// Everything joined to a run or a piece of equipment, however far off.
    pub fn connected(&self, id: ElementId, model: &BuildingModel) -> BTreeSet<ElementId> {
        let network = Network::new(self, |id| model.includes(self, id));
        let is_equipment = |c: &ComponentShape| c.category.is_equipment();
        let equipment: Vec<_> = model
            .components()
            .values()
            .filter(|c| is_equipment(c))
            .collect();
        // What runs into the side of each.
        let mut branches: BTreeMap<ElementId, Vec<ElementId>> = BTreeMap::new();
        for run in network.spots.keys() {
            for main in (0..2).flat_map(|end| network.meeting(*run, end).1) {
                branches.entry(main).or_default().push(*run);
            }
        }
        let mut found = BTreeSet::from([id]);
        let mut next = vec![id];
        while let Some(at) = next.pop() {
            let mut more: Vec<ElementId> = vec![];
            if let Some(spots) = network.spots.get(&at) {
                for (end, spot) in spots.iter().enumerate() {
                    let (ends, through) = network.meeting(at, end);
                    more.extend(ends.into_iter().map(|(id, _)| id).chain(through));
                    let there = equipment.iter().filter(|c| Self::touches(c, *spot));
                    more.extend(there.map(|c| c.id));
                }
                more.extend(branches.get(&at).into_iter().flatten());
            } else if let Some(shape) = model.components().get(&at) {
                let ends = network.spots.iter();
                let joined = ends.filter(|(_, s)| s.iter().any(|s| Self::touches(shape, *s)));
                // One system does not lead into another through a machine.
                if at == id {
                    more.extend(joined.map(|(id, _)| *id));
                }
            }
            for id in more {
                if found.insert(id) {
                    next.push(id);
                }
            }
        }
        found
    }

    /// Runs with ends that meet nothing, and how many of them do.
    pub(crate) fn loose_ends(&self, model: &BuildingModel) -> Vec<(ElementId, usize)> {
        let network = Network::new(self, |id| model.includes(self, id));
        let equipment: Vec<_> = model
            .components()
            .values()
            .filter(|c| c.category.is_equipment())
            .collect();
        let loose = network.spots.iter().map(|(id, spots)| {
            let ends = spots.iter().enumerate().filter(|(end, spot)| {
                let (ends, through) = network.meeting(*id, *end);
                let alone = ends.iter().all(|(other, _)| other == id) && through.is_empty();
                alone && !equipment.iter().any(|c| Self::touches(c, **spot))
            });
            (*id, ends.count())
        });
        loose.filter(|(_, count)| *count > 0).collect()
    }

    /// Every circuit, by panel and then number.
    pub fn circuits(&self) -> Vec<(ElementId, &Circuit)> {
        let circuits = self.others().filter_map(|(id, r)| match r {
            Record::Circuit(circuit) => Some((id, circuit)),
            _ => None,
        });
        let mut circuits: Vec<_> = circuits.collect();
        circuits.sort_by_key(|(_, c)| (c.panel, c.number));
        circuits
    }

    pub fn circuit(&self, id: ElementId) -> Result<&Circuit> {
        match self.record(id)? {
            Record::Circuit(circuit) => Ok(circuit),
            _ => Err(wrong_kind(id, "circuit")),
        }
    }

    /// What a device draws, in volt-amps, from its family's `Load` parameter.
    pub fn load_of(&self, device: ElementId) -> f64 {
        let parameters = self.parameters(device).unwrap_or_default();
        match parameters.into_iter().find(|p| p.name == "Load") {
            Some(crate::Parameter {
                value: Some(Value::Number(v)),
                ..
            }) => v,
            _ => 0.0,
        }
    }

    /// The whole load on a circuit, in volt-amps.
    pub fn circuit_load(&self, circuit: &Circuit) -> f64 {
        circuit.members.iter().map(|m| self.load_of(*m)).sum()
    }

    /// The way wires go on a level: from each panel to its nearest device, and
    /// so on to the next.
    pub fn wires(&self, level: ElementId, model: &BuildingModel) -> Vec<(ElementId, Vec<Point2>)> {
        let here =
            |id: &ElementId| self.base_level(*id) == Some(level) && model.includes(self, *id);
        let circuits = self.circuits().into_iter().filter_map(|(id, circuit)| {
            let mut left: Vec<_> = circuit.members.iter().filter(|m| here(m)).collect();
            let place = |id: &ElementId| self.plan_extent(*id).first().copied();
            let mut path: Vec<Point2> = vec![];
            if here(&circuit.panel) {
                path.extend(place(&circuit.panel));
            }
            while !left.is_empty() {
                let gap = |id: &ElementId| match (path.last(), place(id)) {
                    (Some(a), Some(b)) => Line2::new(*a, b).length(),
                    _ => 0.0,
                };
                let nearest =
                    (0..left.len()).min_by(|a, b| gap(left[*a]).total_cmp(&gap(left[*b])))?;
                path.extend(place(left.remove(nearest)));
            }
            (path.len() > 1).then_some((id, path))
        });
        circuits.collect()
    }

    pub(crate) fn check_circuit(&self, id: ElementId, circuit: &Circuit) -> Result<()> {
        if self.category(circuit.panel)? != Category::ElectricalEquipment {
            return Err(wrong_kind(circuit.panel, "panel"));
        }
        for member in &circuit.members {
            if !self.category(*member)?.is_electrical() || *member == circuit.panel {
                return Err(wrong_kind(*member, "device that needs power"));
            }
        }
        let usable = circuit.rating.is_finite() && circuit.rating > 0.0;
        if circuit.members.is_empty() || !usable {
            return Err(Error::InvalidValue(
                "a circuit needs devices and a rating".into(),
            ));
        }
        for (other, c) in self.circuits() {
            if other == id {
                continue;
            }
            if !c.members.is_disjoint(&circuit.members) {
                return Err(Error::InUse("a device on another circuit".into()));
            }
            if c.panel == circuit.panel && c.number == circuit.number {
                return Err(Error::DuplicateName(format!("circuit {}", c.number)));
            }
        }
        Ok(())
    }
}

impl ServiceSystem {
    pub(crate) fn check(&self) -> Result<()> {
        check_name(&self.name)
    }
}

impl Transaction<'_> {
    /// Adds a length of duct, pipe, tray or conduit between two places, each
    /// with the height of its middle above the level.
    pub fn create_run(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        system: ElementId,
        [from, to]: [(Point2, f64); 2],
        size: [f64; 2],
    ) -> Result<ElementId> {
        let kind = self.run_kind(type_id);
        let kind = kind.ok_or_else(|| wrong_kind(type_id, "type of duct, pipe or tray"))?;
        self.level(level)?;
        self.check_system(system, kind)?;
        let run = Run {
            level,
            from: from.0,
            to: to.0,
            ends: [from.1, to.1],
            size: if kind.is_round() { [size[0]; 2] } else { size },
            system,
            flow: 0.0,
        };
        run.check()?;
        Ok(self.add_instance(type_id, Shape::Run(run)))
    }

    fn check_system(&self, system: ElementId, kind: RunKind) -> Result<()> {
        match kind.suits(self.system(system)?.class) {
            true => Ok(()),
            false => Err(Error::InvalidValue(format!(
                "{} is not a system for that",
                self.name(system)?
            ))),
        }
    }

    pub fn create_system(&mut self, name: &str, class: SystemClass) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::System(_)))?;
        Ok(self.add(Record::System(ServiceSystem {
            name: name.into(),
            class,
            color: class.color(),
        })))
    }

    pub(crate) fn set_run_value(
        &mut self,
        id: ElementId,
        b: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        use BuiltIn as B;
        let kind = self.run_kind(self.type_of(id)?);
        let kind = kind.ok_or_else(|| wrong_kind(id, "run"))?;
        let mut run = self.run(id)?.clone();
        match (b, value) {
            (B::Level, Value::Element(Some(level))) => {
                self.level(*level)?;
                run.level = *level;
            }
            (B::System, Value::Element(Some(system))) => {
                self.check_system(*system, kind)?;
                run.system = *system;
            }
            (B::StartOffset, Value::Length(v)) => run.ends[0] = *v,
            (B::EndOffset, Value::Length(v)) => run.ends[1] = *v,
            (B::OpeningWidth, Value::Length(v)) => run.size[0] = *v,
            (B::OpeningHeight, Value::Length(v)) => run.size[1] = *v,
            (B::RunDiameter, Value::Length(v)) => run.size = [*v; 2],
            (B::Flow, Value::Number(v)) => run.flow = *v,
            (B::Level | B::System, _) => {
                return Err(Error::InvalidValue(format!(
                    "this needs a {}",
                    b.name().to_lowercase()
                )));
            }
            _ => return Ok(false),
        }
        run.check()?;
        self.update_instance(id, |i| i.shape = Shape::Run(run))?;
        Ok(true)
    }

    /// Feeds devices from a panel, by its next free way.
    pub fn create_circuit(
        &mut self,
        panel: ElementId,
        devices: &BTreeSet<ElementId>,
        rating: f64,
    ) -> Result<ElementId> {
        let taken: BTreeSet<_> = self
            .circuits()
            .into_iter()
            .filter(|(_, c)| c.panel == panel)
            .map(|(_, c)| c.number)
            .collect();
        let number = (1..).find(|n| !taken.contains(n)).unwrap_or(1);
        let circuit = Circuit {
            number,
            panel,
            rating,
            members: devices.clone(),
        };
        self.check_circuit(ElementId(0), &circuit)?;
        Ok(self.add(Record::Circuit(circuit)))
    }
}

/// A category, the family in it, and that family's types.
type UsualFamily = (Category, &'static str, &'static [(&'static str, RunKind)]);

/// Types of run that every project has, by category and family.
pub(crate) fn usual_types() -> [UsualFamily; 4] {
    [
        (
            Category::Ducts,
            "Duct",
            &[
                ("Rectangular Duct", RunKind::Duct),
                ("Round Duct", RunKind::RoundDuct),
            ],
        ),
        (
            Category::Pipes,
            "Pipe",
            &[
                ("Copper", RunKind::Pipe),
                ("Steel", RunKind::Pipe),
                ("PVC-U", RunKind::Pipe),
            ],
        ),
        (
            Category::CableTrays,
            "Cable Tray",
            &[("Perforated Tray", RunKind::CableTray)],
        ),
        (
            Category::Conduits,
            "Conduit",
            &[("Galvanised Conduit", RunKind::Conduit)],
        ),
    ]
}

/// Systems that every project has.
pub(crate) fn usual_systems() -> impl Iterator<Item = ServiceSystem> {
    SystemClass::ALL.into_iter().map(|class| ServiceSystem {
        name: class.name().into(),
        class,
        color: class.color(),
    })
}

impl Transaction<'_> {
    /// A schedule of the circuits that a panel feeds, which can go on a sheet.
    pub fn create_panel_schedule(&mut self, panel: ElementId) -> Result<ElementId> {
        if !self.circuits().iter().any(|(_, c)| c.panel == panel) {
            return Err(Error::InvalidValue(
                "that panel feeds no circuits yet".into(),
            ));
        }
        let name = self.panel_name(panel);
        let mut schedule = crate::Schedule::standard(Category::ElectricalCircuits);
        schedule.filters = vec![crate::ScheduleFilter {
            column: crate::Column::Parameter(crate::BuiltIn::CircuitPanel.into()),
            test: crate::Test::Equals,
            value: Value::Text(name.clone()),
        }];
        let taken: Vec<_> = self
            .schedules()
            .iter()
            .filter_map(|s| self.name(*s).ok())
            .map(String::from)
            .collect();
        let base = format!("Panel Schedule - {name}");
        let mut names = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}")));
        schedule.name = names
            .find(|n| !taken.contains(n))
            .expect("there is always another number");
        self.create_schedule(schedule)
    }
}
