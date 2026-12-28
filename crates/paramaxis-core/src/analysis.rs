//! Loads on the structure, and the forces and movements that they cause.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::Record;
use crate::solver::{Bar, Forces, Frame, STATIONS, Section, Station, V3, along, dot, size, sub};
use crate::structure::{Profile, Structural, StructuralType, Stuff};
use crate::transaction::{Transaction, check_name};
use crate::{BuildingModel, Document, ElementId, Error, Line2, Point2, Result};

/// Loads that come and go together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadCase {
    pub name: String,
    /// Whether it counts what the structure itself weighs.
    #[serde(default)]
    pub own_weight: bool,
}

/// Cases that act at once, each so many times over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Combination {
    pub name: String,
    pub factors: Vec<(ElementId, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoadDirection {
    Down,
    East,
    North,
}

impl LoadDirection {
    pub const ALL: [Self; 3] = [Self::Down, Self::East, Self::North];

    pub fn name(self) -> &'static str {
        match self {
            Self::Down => "Down",
            Self::East => "East",
            Self::North => "North",
        }
    }

    fn times(self, by: f64) -> V3 {
        match self {
            Self::Down => [0.0, 0.0, -by],
            Self::East => [by, 0.0, 0.0],
            Self::North => [0.0, by, 0.0],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LoadKind {
    /// All along it, in kN/m. On a beam system, all over it in kN/m².
    Spread(f64),
    /// In kN, at a share of the way along from its start or foot.
    Point { force: f64, at: f64 },
}

/// A load on a beam, column, truss or beam system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Load {
    pub member: ElementId,
    pub case: ElementId,
    pub kind: LoadKind,
    pub direction: LoadDirection,
}

/// How members are taken to be joined.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joints {
    /// Beams are free to turn at their ends, as on simple connections.
    pub beams_pinned: bool,
    /// Columns cannot turn at their feet.
    pub feet_fixed: bool,
}

impl Default for Joints {
    fn default() -> Self {
        Self {
            beams_pinned: true,
            feet_fixed: true,
        }
    }
}

/// The most of everything in one element, under one combination.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberResult {
    pub element: ElementId,
    /// In millimetres.
    pub length: f64,
    /// About its strong axis, in kNm.
    pub moment: f64,
    pub minor_moment: f64,
    /// In kN.
    pub shear: f64,
    /// The most pushing and pulling, in kN. Pulling is positive.
    pub axial: [f64; 2],
    /// The most anywhere in it, taking it as elastic, in N/mm².
    pub stress: f64,
    /// How far it bends away from a straight line between its ends, in mm.
    pub sag: f64,
    /// How far any of it moves, in mm.
    pub moved: f64,
}

/// What holds the structure up at one place, in kN east, north and up.
#[derive(Debug, Clone, PartialEq)]
pub struct Reaction {
    pub element: ElementId,
    pub at: Point2,
    pub elevation: f64,
    pub force: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct CombinationResult {
    pub combination: ElementId,
    /// The most stressed first.
    pub members: Vec<MemberResult>,
    pub reactions: Vec<Reaction>,
}

/// Part of the structure that could not be worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsound {
    pub members: BTreeSet<ElementId>,
    pub problem: &'static str,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Analysis {
    pub results: Vec<CombinationResult>,
    pub unsound: Vec<Unsound>,
}

/// Nodes this close together are one.
const SAME: f64 = 5.0;
/// Larger frames would keep the user waiting too long.
const MOST_NODES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Member,
    Truss,
    /// Stands for the depth of a chord, and is no part of any result.
    Link,
}

/// The line of a member, before it is divided where others meet it.
#[derive(Debug, Clone)]
struct Axis {
    element: ElementId,
    ends: [V3; 2],
    section: Section,
    /// From the middle of the section to its furthest fibres: up, and sideways.
    fibres: [f64; 2],
    depth: V3,
    /// Whether each end is free to bend up and down, and sideways.
    pinned: [[bool; 2]; 2],
    is_post: bool,
    /// Trusses keep their shape, and are joined to what is near by links.
    role: Role,
    /// How far from its line something can be and still be joined to it.
    reach: f64,
    /// In N/mm.
    weight: f64,
    /// Loads on the element go on this part of it, over this share of its length.
    carries: Option<[f64; 2]>,
    /// What an even load is multiplied by: the spacing of a beam system, in m.
    width: f64,
}

/// The middle of a section, and its stiffness about each way.
pub(crate) fn section_of(profile: &Profile, stuff: Stuff) -> (Section, [f64; 2]) {
    let strips = profile.strips();
    let area = profile.area();
    let mean = |low: usize| {
        let sum = strips.iter().map(|s| {
            let part = (s[1] - s[0]) * (s[3] - s[2]);
            part * (s[low] + s[low + 1]) / 2.0
        });
        sum.sum::<f64>()
            / strips
                .iter()
                .map(|s| (s[1] - s[0]) * (s[3] - s[2]))
                .sum::<f64>()
    };
    let (x, y) = (mean(0), mean(2));
    let second = |across: usize, deep: usize, middle: f64| -> f64 {
        let parts = strips.iter().map(|s| {
            let (b, d) = (s[across + 1] - s[across], s[deep + 1] - s[deep]);
            let off = (s[deep] + s[deep + 1]) / 2.0 - middle;
            b * d.powi(3) / 12.0 + b * d * off * off
        });
        parts.sum()
    };
    let (w, h) = profile.size();
    let (major, minor, torsion) = match *profile {
        Profile::Round { diameter: d } => {
            let i = PI * d.powi(4) / 64.0;
            (i, i, i * 2.0)
        }
        Profile::Rectangle { width, height } => {
            let (a, b) = (width.max(height), width.min(height));
            let t = a * b.powi(3) * (1.0 / 3.0 - 0.21 * b / a * (1.0 - (b / a).powi(4) / 12.0));
            (second(0, 2, y), second(2, 0, x), t)
        }
        Profile::Tube { width, height, web } => {
            let (b, d) = (width - web, height - web);
            let t = 2.0 * web * (b * d).powi(2) / (b + d);
            (second(0, 2, y), second(2, 0, x), t)
        }
        Profile::I { .. } | Profile::Channel { .. } | Profile::Angle { .. } => {
            let thin = strips.iter().map(|s| {
                let (b, d) = (s[1] - s[0], s[3] - s[2]);
                b.max(d) * b.min(d).powi(3) / 3.0
            });
            (second(0, 2, y), second(2, 0, x), thin.sum())
        }
    };
    let (young, shear) = match stuff {
        Stuff::Steel => (210_000.0, 81_000.0),
        Stuff::Concrete => (33_000.0, 13_750.0),
        Stuff::Timber => (11_000.0, 690.0),
    };
    let section = Section {
        area,
        major,
        minor,
        torsion,
        young,
        shear,
    };
    (section, [h / 2.0 + y.abs(), w / 2.0 + x.abs()])
}

impl Axis {
    fn new(element: ElementId, ends: [V3; 2], profile: &Profile, stuff: Stuff) -> Self {
        let (section, fibres) = section_of(profile, stuff);
        let (w, h) = profile.size();
        let run = sub(ends[1], ends[0]);
        let length = size(run).max(1e-9);
        let x = run.map(|v| v / length);
        // As upright as it can be while square to the length.
        let up = [0.0, 0.0, 1.0];
        let lean = dot(up, x);
        let depth = sub(up, x.map(|v| v * lean));
        let tall = size(depth);
        Self {
            element,
            ends,
            section,
            fibres,
            depth: match tall > 1e-6 {
                true => depth.map(|v| v / tall),
                false => [1.0, 0.0, 0.0],
            },
            pinned: [[false; 2]; 2],
            is_post: false,
            role: Role::Member,
            reach: w.max(h) / 2.0,
            weight: section.area * stuff.density() * 9.81 / 1e9,
            carries: None,
            width: 1.0,
        }
    }

    fn length(&self) -> f64 {
        size(sub(self.ends[1], self.ends[0]))
    }

    /// The share of the way along that is nearest to a place, and how far off it is.
    fn nearest(&self, p: V3) -> (f64, f64) {
        let run = sub(self.ends[1], self.ends[0]);
        let t = (dot(sub(p, self.ends[0]), run) / dot(run, run).max(1e-9)).clamp(0.0, 1.0);
        (t, size(sub(along(self.ends[0], self.ends[1], t), p)))
    }
}

/// How far along each of two lines they are closest.
fn closest(a: &Axis, b: &Axis) -> (f64, f64, f64) {
    let (u, v) = (sub(a.ends[1], a.ends[0]), sub(b.ends[1], b.ends[0]));
    let w = sub(a.ends[0], b.ends[0]);
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let det = uu * vv - uv * uv;
    if det < 1e-9 * uu * vv {
        return (0.0, 0.0, f64::INFINITY);
    }
    let s = ((uv * dot(v, w) - vv * dot(u, w)) / det).clamp(0.0, 1.0);
    let (t, gap) = b.nearest(along(a.ends[0], a.ends[1], s));
    (s, t, gap)
}

/// Finds the node at a place, or adds one.
fn node_at(nodes: &mut Vec<V3>, p: V3) -> usize {
    let found = nodes.iter().position(|n| size(sub(*n, p)) <= SAME);
    found.unwrap_or_else(|| {
        nodes.push(p);
        nodes.len() - 1
    })
}

impl LoadKind {
    fn is_sound(self) -> bool {
        match self {
            Self::Spread(v) => v.is_finite() && v != 0.0,
            Self::Point { force, at } => {
                force.is_finite() && force != 0.0 && (0.0..=1.0).contains(&at)
            }
        }
    }
}

impl Document {
    fn all_of<'a, T>(
        &'a self,
        pick: impl Fn(&'a Record) -> Option<&'a T> + 'a,
    ) -> Vec<(ElementId, &'a T)> {
        let others = self.others();
        others.filter_map(|(id, r)| Some((id, pick(r)?))).collect()
    }

    pub fn load_cases(&self) -> Vec<(ElementId, &LoadCase)> {
        self.all_of(|r| match r {
            Record::LoadCase(case) => Some(case),
            _ => None,
        })
    }

    pub fn combinations(&self) -> Vec<(ElementId, &Combination)> {
        self.all_of(|r| match r {
            Record::Combination(c) => Some(c),
            _ => None,
        })
    }

    pub fn loads(&self) -> Vec<(ElementId, &Load)> {
        self.all_of(|r| match r {
            Record::Load(load) => Some(load),
            _ => None,
        })
    }

    pub fn load_case(&self, id: ElementId) -> Result<&LoadCase> {
        match self.record(id)? {
            Record::LoadCase(case) => Ok(case),
            _ => Err(wrong_kind(id, "load case")),
        }
    }

    /// Whether a record only matters to analysis or watching, and not to shapes.
    pub(crate) fn is_for_analysis(&self, id: ElementId) -> bool {
        matches!(
            self.record(id),
            Ok(Record::LoadCase(_)
                | Record::Combination(_)
                | Record::Load(_)
                | Record::Monitor(_)
                | Record::Upright(_)
                | Record::Received(_))
        )
    }

    /// A combination as it is typed, such as "1.35 Dead + 1.5 Live".
    pub fn combination_text(&self, combination: &Combination) -> String {
        let parts = combination.factors.iter().map(|(case, by)| {
            let name = self.load_case(*case).map_or("?", |c| c.name.as_str());
            format!("{by} {name}")
        });
        parts.collect::<Vec<_>>().join(" + ")
    }

    pub(crate) fn check_load(&self, load: &Load) -> Result<()> {
        self.load_case(load.case)?;
        let carries = match self.structural(load.member)? {
            Structural::Beam(_) | Structural::Post(_) | Structural::Truss(_) => true,
            Structural::System(_) => matches!(load.kind, LoadKind::Spread(_)),
            _ => false,
        };
        match carries && load.kind.is_sound() {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "loads go on beams, columns and trusses, and even ones on beam systems too".into(),
            )),
        }
    }

    pub(crate) fn check_combination(&self, combination: &Combination) -> Result<()> {
        check_name(&combination.name)?;
        for (case, by) in &combination.factors {
            self.load_case(*case)?;
            if !by.is_finite() {
                return Err(Error::InvalidValue("factors must be numbers".into()));
            }
        }
        Ok(())
    }

    /// The lines that stand for every member.
    fn axes(&self, model: &BuildingModel, joints: &Joints) -> Vec<Axis> {
        let mut axes = vec![];
        let structure = self.instances().filter_map(|(id, i)| match &i.shape {
            crate::model::Shape::Structural(s) if model.includes(self, id) => Some((id, s, i)),
            _ => None,
        });
        for (id, structural, instance) in structure {
            let Some(kind) = self.structural_type(instance.type_id) else {
                continue;
            };
            let level = structural.level().and_then(|l| self.elevation(l).ok());
            let Some(level) = level else { continue };
            let spot = |p: Point2, z: f64| [p.x, p.y, level + z];
            match (structural, kind) {
                (Structural::Beam(beam), StructuralType::Member { profile, stuff }) => {
                    let points = beam.line.points();
                    let total = beam.line.length();
                    let is_brace = (beam.ends[0] - beam.ends[1]).abs() > total * 0.2;
                    let pins = joints.beams_pinned || is_brace;
                    let (mut done, last) = (0.0, points.len() - 2);
                    for (i, w) in points.windows(2).enumerate() {
                        let to = match i == last {
                            true => total,
                            false => done + Line2::new(w[0], w[1]).length(),
                        };
                        let z = |d: f64| beam.ends[0] + (beam.ends[1] - beam.ends[0]) * d / total;
                        let ends = [spot(w[0], z(done)), spot(w[1], z(to))];
                        let mut axis = Axis::new(id, ends, &profile, stuff);
                        axis.pinned = [[pins && i == 0; 2], [pins && i == last; 2]];
                        axis.carries = Some([done / total, to / total]);
                        done = to;
                        axes.push(axis);
                    }
                }
                (Structural::Post(post), StructuralType::Member { profile, stuff }) => {
                    let Some([low, high]) = self.post_range(id, post) else {
                        continue;
                    };
                    let p = post.position;
                    let ends = [[p.x, p.y, low], [p.x, p.y, high]];
                    let (sin, cos) = post.rotation.sin_cos();
                    axes.push(Axis {
                        depth: [-sin, cos, 0.0],
                        is_post: true,
                        carries: Some([0.0, 1.0]),
                        ..Axis::new(id, ends, &profile, stuff)
                    });
                }
                (Structural::System(system), StructuralType::Member { profile, stuff }) => {
                    for line in self.system_lines(system) {
                        let ends = [line.start, line.end].map(|p| spot(p, system.offset));
                        axes.push(Axis {
                            pinned: [[true; 2]; 2],
                            carries: Some([0.0, 1.0]),
                            width: system.spacing / 1000.0,
                            ..Axis::new(id, ends, &profile, stuff)
                        });
                    }
                }
                (
                    Structural::Truss(truss),
                    StructuralType::Truss {
                        height,
                        panels,
                        verticals,
                        chord,
                        web,
                    },
                ) => {
                    let deep = chord.size().1 / 2.0;
                    let (low, high) = (truss.offset + deep, truss.offset + height - deep);
                    let count = f64::from(panels);
                    let at = |i: u32, z: f64| {
                        spot(truss.line.at(truss.line.length() * f64::from(i) / count), z)
                    };
                    let steel = Stuff::Steel;
                    let from = axes.len();
                    axes.push(Axis::new(id, [at(0, low), at(panels, low)], &chord, steel));
                    axes.push(Axis {
                        carries: Some([0.0, 1.0]),
                        ..Axis::new(id, [at(0, high), at(panels, high)], &chord, steel)
                    });
                    let mut webs = vec![];
                    for i in 0..panels {
                        let rises = match verticals {
                            true => i >= panels.div_ceil(2),
                            false => i % 2 == 0,
                        };
                        let [a, b] = if rises { [low, high] } else { [high, low] };
                        webs.push([at(i, a), at(i + 1, b)]);
                    }
                    // Its ends need them in any case, for one chord to hold up the other.
                    let uprights = (0..=panels).filter(|i| verticals || *i == 0 || *i == panels);
                    webs.extend(uprights.map(|i| [at(i, low), at(i, high)]));
                    // Pinned within the truss only, so that it holds itself upright.
                    let (dx, dy) = truss.line.direction_at(0.0);
                    axes.extend(webs.into_iter().map(|ends| {
                        let mut axis = Axis::new(id, ends, &web, steel);
                        axis.pinned = [[true, false]; 2];
                        if (ends[0][0] - ends[1][0]).hypot(ends[0][1] - ends[1][1]) < 1.0 {
                            axis.depth = [dx, dy, 0.0];
                        }
                        axis
                    }));
                    axes[from..].iter_mut().for_each(|a| a.role = Role::Truss);
                }
                _ => {}
            }
        }
        axes
    }

    /// Works out the structure under every combination of loads.
    pub fn analyse(&self, model: &BuildingModel, joints: &Joints) -> Analysis {
        let mut axes = self.axes(model, joints);
        let mut links = vec![];
        for axis in axes.iter().filter(|a| a.role == Role::Truss) {
            for p in axis.ends {
                let posts = axes.iter().filter(|o| o.is_post);
                let near = posts.map(|o| (o, o.nearest(p)));
                let near = near.filter(|(o, (_, gap))| *gap <= axis.reach + o.reach + 20.0);
                let best = near.min_by(|a, b| a.1.1.total_cmp(&b.1.1));
                let Some((post, (t, gap))) = best else {
                    continue;
                };
                let to = along(post.ends[0], post.ends[1], t);
                // Both chords may end at one place.
                let same = |l: &Axis| size(sub(l.ends[0], p)) <= SAME;
                if gap > SAME && !links.iter().any(same) {
                    links.push(Axis {
                        ends: [p, to],
                        role: Role::Link,
                        carries: None,
                        weight: 0.0,
                        pinned: [[false; 2]; 2],
                        is_post: false,
                        ..post.clone()
                    });
                }
            }
        }
        axes.extend(links);
        // Ends go to the line of what they meet: columns first, then whatever
        // is nearest. Columns stay where they are.
        for _ in 0..2 {
            for i in 0..axes.len() {
                for end in 0..2 {
                    if axes[i].is_post || axes[i].role != Role::Member {
                        continue;
                    }
                    let p = axes[i].ends[end];
                    let others = axes.iter().enumerate().filter(|(j, _)| *j != i);
                    let met = others.filter_map(|(_, other)| {
                        // Parts of one truss or curve already meet.
                        let own = other.element == axes[i].element;
                        let (t, gap) = other.nearest(p);
                        let reach = axes[i].reach + other.reach + 20.0;
                        (!own && gap <= reach).then_some((other, t, gap))
                    });
                    let best = met.min_by(|a, b| {
                        let key = |(o, _, gap): &(&Axis, f64, f64)| (!o.is_post, *gap);
                        let (a, b) = (key(a), key(b));
                        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
                    });
                    if let Some((other, t, _)) = best {
                        let length = other.length();
                        // Its very end, if that is as good as there.
                        let near = |d: f64| d * length <= other.reach + 20.0;
                        let t = match (near(t), near(1.0 - t)) {
                            (true, _) => 0.0,
                            (_, true) => 1.0,
                            _ => t,
                        };
                        let to = along(other.ends[0], other.ends[1], t);
                        let far = axes[i].ends[1 - end];
                        if size(sub(to, far)) > SAME * 4.0 {
                            axes[i].ends[end] = to;
                        }
                    }
                }
            }
        }
        let loads = self.loads();
        let mut nodes: Vec<V3> = vec![];
        let mut bars: Vec<(Bar, usize, [f64; 2])> = vec![];
        for (i, axis) in axes.iter().enumerate() {
            let mut stops = vec![(0.0, axis.ends[0]), (1.0, axis.ends[1])];
            for (j, other) in axes.iter().enumerate() {
                if i == j {
                    continue;
                }
                for p in other.ends {
                    let (t, gap) = axis.nearest(p);
                    if gap <= SAME {
                        stops.push((t, p));
                    }
                }
                let plain = [axis, other].iter().all(|a| a.role == Role::Member);
                if plain && axis.is_post != other.is_post {
                    let (s, t, gap) = closest(axis, other);
                    if gap <= axis.reach + other.reach {
                        let on_post = match axis.is_post {
                            true => along(axis.ends[0], axis.ends[1], s),
                            false => along(other.ends[0], other.ends[1], t),
                        };
                        stops.push((s, on_post));
                    }
                }
            }
            if let Some([from, to]) = axis.carries {
                for (_, load) in loads.iter().filter(|(_, l)| l.member == axis.element) {
                    if let LoadKind::Point { at, .. } = load.kind
                        && at >= from
                        && at <= to
                    {
                        let t = (at - from) / (to - from);
                        stops.push((t, along(axis.ends[0], axis.ends[1], t)));
                    }
                }
            }
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut last: Option<(f64, usize)> = None;
            let first_bar = bars.len();
            for (t, p) in stops {
                let n = node_at(&mut nodes, p);
                if let Some((from, before)) = last
                    && before != n
                {
                    let bar = Bar {
                        nodes: [before, n],
                        section: axis.section,
                        depth: squared(nodes[before], nodes[n], axis.depth),
                        pinned: [[false; 2]; 2],
                    };
                    bars.push((bar, i, [from, t]));
                }
                if last.is_none_or(|(_, before)| before != n) {
                    last = Some((t, n));
                }
            }
            if bars.len() > first_bar {
                let end = bars.len() - 1;
                bars[first_bar].0.pinned[0] = axis.pinned[0];
                bars[end].0.pinned[1] = axis.pinned[1];
            }
        }
        let mut held = vec![[false; 6]; nodes.len()];
        let mut supports: BTreeMap<usize, ElementId> = BTreeMap::new();
        // Places that members only rise from, so the ground must hold them.
        let mut meet = vec![0; nodes.len()];
        let mut lowest = vec![true; nodes.len()];
        for (bar, ..) in &bars {
            let [a, b] = bar.nodes;
            let run = size(sub(nodes[b], nodes[a]));
            for (n, other) in [(a, b), (b, a)] {
                meet[n] += 1;
                lowest[n] &= nodes[other][2] - nodes[n][2] > run * 0.05;
            }
        }
        for axis in &axes {
            for (end, p) in axis.ends.into_iter().enumerate() {
                let n = node_at(&mut nodes, p);
                if n >= held.len() {
                    continue;
                }
                if axis.is_post && end == 0 && lowest[n] {
                    // Free to lean if pinned, but not to spin.
                    let turns = joints.feet_fixed;
                    held[n] = [true, true, true, turns, turns, true];
                    supports.insert(n, axis.element);
                } else if !axis.is_post && meet[n] == 1 && on_wall(model, p, axis.reach) {
                    held[n] = [true; 6];
                    supports.insert(n, axis.element);
                }
            }
        }
        let whole = Frame {
            held,
            bars: bars.iter().map(|(b, ..)| b.clone()).collect(),
            nodes,
        };
        self.solve_parts(&whole, &axes, &bars, &supports)
    }

    fn solve_parts(
        &self,
        whole: &Frame,
        axes: &[Axis],
        bars: &[(Bar, usize, [f64; 2])],
        supports: &BTreeMap<usize, ElementId>,
    ) -> Analysis {
        let (cases, combinations, loads) = (self.load_cases(), self.combinations(), self.loads());
        let mut analysis = Analysis {
            results: combinations
                .iter()
                .map(|(id, _)| CombinationResult {
                    combination: *id,
                    members: vec![],
                    reactions: vec![],
                })
                .collect(),
            unsound: vec![],
        };
        for part in whole.parts() {
            let own: Vec<_> = (0..bars.len())
                .filter(|b| part.contains(&bars[*b].0.nodes[0]))
                .collect();
            if own.is_empty() {
                continue;
            }
            let members: BTreeSet<_> = own.iter().map(|b| axes[bars[*b].1].element).collect();
            let place: BTreeMap<_, _> = part.iter().enumerate().map(|(i, n)| (*n, i)).collect();
            let frame = Frame {
                nodes: part.iter().map(|n| whole.nodes[*n]).collect(),
                held: part.iter().map(|n| whole.held[*n]).collect(),
                bars: own
                    .iter()
                    .map(|b| Bar {
                        nodes: bars[*b].0.nodes.map(|n| place[&n]),
                        ..bars[*b].0.clone()
                    })
                    .collect(),
            };
            let mut fail = |problem| {
                analysis.unsound.push(Unsound {
                    members: members.clone(),
                    problem,
                });
            };
            if !part.iter().any(|n| supports.contains_key(n)) {
                fail("nothing holds it up: it needs columns, or walls under its ends");
                continue;
            }
            if part.len() > MOST_NODES {
                fail("it has too many joints to work out");
                continue;
            }
            let forces: Vec<_> = cases
                .iter()
                .map(|(id, case)| {
                    let mut forces = Forces {
                        bars: vec![[0.0; 3]; own.len()],
                        nodes: vec![[0.0; 3]; part.len()],
                    };
                    for (i, b) in own.iter().enumerate() {
                        let (bar, axis, share) = &bars[*b];
                        let axis = &axes[*axis];
                        if case.own_weight {
                            forces.bars[i][2] -= axis.weight;
                        }
                        let Some([from, to]) = axis.carries else {
                            continue;
                        };
                        let here = loads.iter().map(|(_, l)| l);
                        let here = here.filter(|l| l.member == axis.element && l.case == *id);
                        for load in here {
                            match load.kind {
                                LoadKind::Spread(v) => {
                                    let force = load.direction.times(v * axis.width);
                                    (0..3).for_each(|k| forces.bars[i][k] += force[k]);
                                }
                                LoadKind::Point { force, at } => {
                                    let t = (at - from) / (to - from);
                                    // On the bar that starts there, or the last one's end.
                                    let starts = (share[0] - t).abs() < 1e-9 && at < to;
                                    let ends = (share[1] - t).abs() < 1e-9 && at >= 1.0;
                                    if starts || ends {
                                        let n = place[&bar.nodes[usize::from(!starts)]];
                                        let force = load.direction.times(force * 1000.0);
                                        (0..3).for_each(|k| forces.nodes[n][k] += force[k]);
                                    }
                                }
                            }
                        }
                    }
                    forces
                })
                .collect();
            let solved = match frame.solve(&forces) {
                Ok(solved) => solved,
                Err(_) => {
                    fail("it would fall over: nothing stops it swaying or turning");
                    continue;
                }
            };
            for ((_, combination), result) in combinations.iter().zip(&mut analysis.results) {
                let factor = |case: &ElementId| -> f64 {
                    let all = combination.factors.iter().filter(|(c, _)| c == case);
                    all.map(|(_, by)| by).sum()
                };
                let factors: Vec<_> = cases.iter().map(|(id, _)| factor(id)).collect();
                let mut found: BTreeMap<ElementId, Vec<(usize, [Station; STATIONS])>> =
                    BTreeMap::new();
                for (i, b) in own.iter().enumerate() {
                    let mut stations = [Station::default(); STATIONS];
                    for (solution, by) in solved.iter().zip(&factors) {
                        let each = stations.iter_mut().zip(&solution.bars[i]);
                        each.for_each(|(s, o)| s.add(o, *by));
                    }
                    let axis = &axes[bars[*b].1];
                    if axis.role == Role::Link {
                        continue;
                    }
                    let element = axis.element;
                    found.entry(element).or_default().push((*b, stations));
                }
                let found = found.into_iter();
                let members = found.map(|(id, parts)| summary(id, &parts, axes, bars));
                result.members.extend(members);
                for n in &part {
                    let Some(element) = supports.get(n) else {
                        continue;
                    };
                    let mut force = [0.0; 3];
                    for (solution, by) in solved.iter().zip(&factors) {
                        let r = solution.reactions[place[n]];
                        (0..3).for_each(|k| force[k] += r[k] * by / 1000.0);
                    }
                    let [x, y, z] = whole.nodes[*n];
                    result.reactions.push(Reaction {
                        element: *element,
                        at: Point2::new(x, y),
                        elevation: z,
                        force,
                    });
                }
            }
        }
        for result in &mut analysis.results {
            let members = &mut result.members;
            members.sort_by(|a, b| b.stress.total_cmp(&a.stress));
        }
        analysis
    }
}

/// A direction made square to a bar, which may have shifted a little.
fn squared(a: V3, b: V3, depth: V3) -> V3 {
    let run = sub(b, a);
    let by = dot(depth, run) / dot(run, run);
    let across = sub(depth, run.map(|v| v * by));
    let length = size(across);
    across.map(|v| v / length)
}

/// Whether a wall is under a place, to rest on.
fn on_wall(model: &BuildingModel, [x, y, z]: V3, reach: f64) -> bool {
    let p = Point2::new(x, y);
    model.walls().values().any(|wall| {
        let g = &wall.geometry;
        let off = Line2::new(g.centerline.nearest(p), p).length();
        let top = wall.top_at(g.centerline.distance_along(p));
        off <= g.width / 2.0 + reach && g.base_elevation <= z && z <= top + reach * 2.0 + 50.0
    })
}

/// The most of everything in the bars that make up one element.
fn summary(
    element: ElementId,
    parts: &[(usize, [Station; STATIONS])],
    axes: &[Axis],
    bars: &[(Bar, usize, [f64; 2])],
) -> MemberResult {
    let mut out = MemberResult {
        element,
        length: 0.0,
        moment: 0.0,
        minor_moment: 0.0,
        shear: 0.0,
        axial: [0.0; 2],
        stress: 0.0,
        sag: 0.0,
        moved: 0.0,
    };
    // Each line of a truss, curve or beam system bends by itself.
    let mut lines: BTreeMap<usize, Vec<(f64, V3)>> = BTreeMap::new();
    for (b, stations) in parts {
        let (_, axis, [from, to]) = &bars[*b];
        let line = &axes[*axis];
        let s = line.section;
        for (i, station) in stations.iter().enumerate() {
            let t = from + (to - from) * i as f64 / (STATIONS - 1) as f64;
            lines.entry(*axis).or_default().push((t, station.moved));
            let [major, minor] = station.moment.map(f64::abs);
            out.moment = out.moment.max(major / 1e6);
            out.minor_moment = out.minor_moment.max(minor / 1e6);
            let shear = station.shear[0].hypot(station.shear[1]);
            out.shear = out.shear.max(shear / 1000.0);
            out.axial[0] = out.axial[0].min(station.axial / 1000.0);
            out.axial[1] = out.axial[1].max(station.axial / 1000.0);
            let stress = station.axial.abs() / s.area
                + major * line.fibres[0] / s.major
                + minor * line.fibres[1] / s.minor;
            out.stress = out.stress.max(stress);
            out.moved = out.moved.max(size(station.moved));
        }
    }
    for (axis, places) in lines {
        out.length = out.length.max(axes[axis].length());
        let (first, last) = (places[0].1, places[places.len() - 1].1);
        for (t, moved) in places {
            out.sag = out.sag.max(size(sub(moved, along(first, last, t))));
        }
    }
    out
}

impl Transaction<'_> {
    pub fn create_load_case(&mut self, name: &str, own_weight: bool) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::LoadCase(_)))?;
        Ok(self.add(Record::LoadCase(LoadCase {
            name: name.into(),
            own_weight,
        })))
    }

    pub fn create_load(&mut self, load: Load) -> Result<ElementId> {
        self.check_load(&load)?;
        Ok(self.add(Record::Load(load)))
    }

    /// Adds a combination, or changes the one with that name. It is typed as
    /// [`Document::combination_text`] gives it.
    pub fn set_combination(&mut self, name: &str, typed: &str) -> Result<ElementId> {
        let cases = self.load_cases();
        let mut factors: Vec<(ElementId, f64)> = vec![];
        for part in typed.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            let wrong = || Error::InvalidValue(format!("{part:?} is not a factor and a load case"));
            let (by, case) = match part.split_once([' ', '*', '×']) {
                Some((by, rest)) if by.parse::<f64>().is_ok() => {
                    let case = rest.trim_matches([' ', '*', '×']);
                    (by.parse().map_err(|_| wrong())?, case)
                }
                _ => (1.0, part),
            };
            let mut named = cases
                .iter()
                .filter(|(_, c)| c.name.eq_ignore_ascii_case(case));
            factors.push((named.next().ok_or_else(wrong)?.0, by));
        }
        if factors.is_empty() {
            return Err(Error::InvalidValue(
                "a combination needs load cases, such as 1.35 Dead + 1.5 Live".into(),
            ));
        }
        let combination = Combination {
            name: name.into(),
            factors,
        };
        self.check_combination(&combination)?;
        let all = self.combinations();
        let same = all.iter().find(|(_, c)| c.name == name).map(|(id, _)| *id);
        let record = Record::Combination(combination);
        Ok(match same {
            Some(id) => {
                self.write(id, Some(record));
                id
            }
            None => self.add(record),
        })
    }
}

/// Load cases and combinations that every project starts with. The factors are
/// the usual ones of the Eurocodes; which to use is for an engineer to say.
pub(crate) fn usual_cases() -> [LoadCase; 3] {
    [("Dead", true), ("Live", false), ("Wind", false)].map(|(name, own_weight)| LoadCase {
        name: name.into(),
        own_weight,
    })
}

pub(crate) fn usual_combinations([dead, live, wind]: [ElementId; 3]) -> [Combination; 3] {
    [
        ("Strength", vec![(dead, 1.35), (live, 1.5)]),
        (
            "Strength with wind",
            vec![(dead, 1.35), (live, 1.05), (wind, 1.5)],
        ),
        ("Service", vec![(dead, 1.0), (live, 1.0)]),
    ]
    .map(|(name, factors)| Combination {
        name: name.into(),
        factors,
    })
}
