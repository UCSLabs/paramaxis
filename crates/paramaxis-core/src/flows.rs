//! How much flows along ducts and pipes, the pressure that it takes, and what
//! each panel feeds.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI};

/// What currents are worked out at: single phase.
pub const VOLTS: f64 = 230.0;

use crate::services::{Network, Spot, away};
use crate::transaction::Transaction;
use crate::{BuildingModel, Document, ElementId, Parameter, Result, RunKind, SystemClass, Value};

/// Part of a run, between one junction and the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub run: ElementId,
    /// In millimetres.
    pub length: f64,
    /// Litres a second.
    pub flow: f64,
    /// Metres a second.
    pub velocity: f64,
    /// Lost to the walls of it, in pascals.
    pub friction: f64,
    /// Lost at the fitting that leads into it, in pascals.
    pub fitting: f64,
    /// The section before it, going away from the plant.
    pub before: Option<usize>,
}

/// Somewhere that flow is wanted.
#[derive(Debug, Clone, PartialEq)]
pub struct Terminal {
    pub element: ElementId,
    pub flow: f64,
    /// All the pressure lost between the plant and it, in pascals.
    pub loss: f64,
    /// The last section on the way to it, if it is not joined straight to the plant.
    pub section: Option<usize>,
}

/// Runs of one system that are all joined together.
#[derive(Debug, Clone, PartialEq)]
pub struct Branches {
    pub system: ElementId,
    pub runs: BTreeSet<ElementId>,
    /// The plant that drives it. `None` if it only has an open end.
    pub source: Option<ElementId>,
    pub sections: Vec<Section>,
    /// The one that takes the most pressure first.
    pub terminals: Vec<Terminal>,
    /// Why it could not be worked out. The sections are then empty.
    pub problem: Option<&'static str>,
}

impl Branches {
    /// Litres a second.
    pub fn flow(&self) -> f64 {
        self.terminals.iter().map(|t| t.flow).sum()
    }

    /// What the fan or pump has to overcome, in pascals.
    pub fn loss(&self) -> f64 {
        self.terminals.first().map_or(0.0, |t| t.loss)
    }

    /// Sections from the plant to a terminal.
    pub fn way_to(&self, terminal: &Terminal) -> Vec<usize> {
        let mut way: Vec<_> =
            std::iter::successors(terminal.section, |s| self.sections[*s].before).collect();
        way.reverse();
        way
    }
}

/// One way of a panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelRow {
    pub circuit: ElementId,
    pub number: u32,
    /// What is on it, such as "3 × Downlight".
    pub feeds: String,
    /// In volt-amps.
    pub load: f64,
    pub amps: f64,
    pub rating: f64,
}

/// What moves in a system: its density in kg/m³, and its kinematic viscosity
/// in m²/s. `None` where it is not driven by pressure, or is squashed by it.
fn fluid(class: SystemClass) -> Option<(f64, f64)> {
    use SystemClass::*;
    match class {
        SupplyAir | ReturnAir | ExhaustAir | OutsideAir => Some((1.2, 1.51e-5)),
        // At 10, 60 and 75 degrees.
        ColdWater | FireProtection => Some((999.7, 1.307e-6)),
        HotWater => Some((983.2, 4.74e-7)),
        HeatingFlow | HeatingReturn => Some((974.8, 3.87e-7)),
        Drainage | Vent | Gas | Power | Data => None,
    }
}

/// The Darcy friction factor, by Haaland's formula where the flow is turbulent.
fn friction_factor(reynolds: f64, roughness: f64) -> f64 {
    let turbulent = || {
        let inner = (roughness / 3.7).powf(1.11) + 6.9 / reynolds;
        (-1.8 * inner.log10()).powi(-2)
    };
    match reynolds {
        r if r < 1.0 => 0.0,
        r if r < 2300.0 => 64.0 / r,
        // In between it could be either, so it is taken as the worse.
        _ => turbulent(),
    }
}

/// A junction, by the first of the ends of runs that are there.
type Node = (ElementId, usize);

/// A section while the network is being put together.
struct Link {
    run: ElementId,
    ends: [(Node, Spot); 2],
}

impl Link {
    fn length(&self) -> f64 {
        away(self.ends[0].1, self.ends[1].1)
    }

    /// Which way it goes from its first end, or from its second if `back`.
    fn heading(&self, back: bool) -> Spot {
        let [a, b] = match back {
            true => [self.ends[1].1, self.ends[0].1],
            false => [self.ends[0].1, self.ends[1].1],
        };
        let length = away(a, b).max(1e-9);
        [0, 1, 2].map(|i| (b[i] - a[i]) / length)
    }
}

fn dot(a: Spot, b: Spot) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

impl Document {
    /// A number that something has by a certain name.
    fn number_of(&self, id: ElementId, name: &str) -> Option<f64> {
        let mut parameters = self.parameters(id).ok()?.into_iter();
        match parameters.find(|p| p.name == name)? {
            Parameter {
                value: Some(Value::Number(v)),
                ..
            } => Some(v),
            _ => None,
        }
    }

    /// The flow in every system of ducts and pipes, and the pressure it takes.
    ///
    /// Equipment with a `Flow` parameter takes that much, in litres a second.
    /// Equipment without one drives the system that it is joined to. Failing
    /// that, the only open end does.
    pub fn flows(&self, model: &BuildingModel) -> Vec<Branches> {
        let network = Network::new(self, |id| model.includes(self, id));
        let equipment: Vec<_> = model
            .components()
            .values()
            .filter(|c| c.category.is_equipment())
            .collect();
        let node = |id, end| network.meeting(id, end).0[0];
        // Junctions along each run, other than at its ends.
        let mut along: BTreeMap<ElementId, BTreeMap<Node, Spot>> = BTreeMap::new();
        for (id, spots) in &network.spots {
            for (end, spot) in spots.iter().enumerate() {
                for through in network.meeting(*id, end).1 {
                    along
                        .entry(through)
                        .or_default()
                        .insert(node(*id, end), *spot);
                }
            }
        }
        let mut links = vec![];
        let mut at: BTreeMap<Node, Vec<usize>> = BTreeMap::new();
        for (id, spots) in &network.spots {
            let driven = self.system(network.kinds[id].1);
            if driven.ok().and_then(|s| fluid(s.class)).is_none() {
                continue;
            }
            let mut stops = vec![(node(*id, 0), spots[0])];
            let between = along.get(id).into_iter().flatten();
            stops.extend(between.map(|(n, s)| (*n, *s)));
            stops[1..].sort_by(|a, b| away(spots[0], a.1).total_cmp(&away(spots[0], b.1)));
            stops.push((node(*id, 1), spots[1]));
            for pair in stops.windows(2) {
                for (n, _) in pair {
                    at.entry(*n).or_default().push(links.len());
                }
                links.push(Link {
                    run: *id,
                    ends: [pair[0], pair[1]],
                });
            }
        }
        let mut left: BTreeSet<Node> = at.keys().copied().collect();
        let mut all = vec![];
        while let Some(first) = left.first().copied() {
            let mut nodes = BTreeSet::from([first]);
            let mut next = vec![first];
            while let Some(n) = next.pop() {
                let others = at[&n].iter().flat_map(|l| links[*l].ends);
                next.extend(others.map(|(n, _)| n).filter(|n| nodes.insert(*n)));
            }
            left.retain(|n| !nodes.contains(n));
            let mut runs = BTreeSet::new();
            let mut spots: BTreeMap<Node, Spot> = BTreeMap::new();
            for link in nodes.iter().flat_map(|n| &at[n]).map(|l| &links[*l]) {
                runs.insert(link.run);
                spots.extend(link.ends);
            }
            let mut wanted: BTreeMap<Node, Vec<(ElementId, f64)>> = BTreeMap::new();
            let mut sources: BTreeMap<ElementId, Node> = BTreeMap::new();
            let mut seen = BTreeSet::new();
            for (n, spot) in &spots {
                // Something joined to a run is at an end of it.
                let here = equipment.iter().filter(|c| Self::touches(c, *spot));
                let ends = at[n].len() == 1;
                for c in here.filter(|_| ends) {
                    if !seen.insert(c.id) {
                        continue;
                    }
                    match self.number_of(c.id, "Flow") {
                        Some(flow) => wanted.entry(*n).or_default().push((c.id, flow)),
                        None => drop(sources.insert(c.id, *n)),
                    }
                }
            }
            let used = |n: &Node| wanted.contains_key(n) || sources.values().any(|s| s == n);
            let open: Vec<_> = nodes
                .iter()
                .filter(|n| at[n].len() == 1 && !used(n))
                .collect();
            let start = match (sources.len(), &open[..]) {
                _ if wanted.is_empty() => Err("nothing on it takes any flow"),
                (1, _) => Ok(sources.iter().next().map(|(id, n)| (Some(*id), *n))),
                (0, [only]) => Ok(Some((None, **only))),
                (0, _) => Err("nothing drives it: join it to plant, or leave one end open"),
                _ => Err("more than one thing drives it"),
            };
            let system = network.kinds[&links[at[&first][0]].run].1;
            let mut branches = Branches {
                system,
                runs,
                source: None,
                sections: vec![],
                terminals: vec![],
                problem: None,
            };
            match start {
                Ok(Some((source, node))) => {
                    branches.source = source;
                    self.follow(&mut branches, &network, &links, &at, &wanted, node);
                }
                Ok(None) => {}
                Err(problem) => branches.problem = Some(problem),
            }
            all.push(branches);
        }
        all.sort_by_key(|b| (b.system, b.runs.first().copied()));
        all
    }

    /// Works outwards from the plant, then adds up what is wanted on the way back.
    fn follow(
        &self,
        branches: &mut Branches,
        network: &Network,
        links: &[Link],
        at: &BTreeMap<Node, Vec<usize>>,
        wanted: &BTreeMap<Node, Vec<(ElementId, f64)>>,
        start: Node,
    ) {
        // Each section with its link, whether it is followed backwards, and
        // the junction that it leads to. Every one comes after the one before it.
        let mut order: Vec<(usize, bool, Node, Option<usize>)> = vec![];
        let mut reached = BTreeMap::from([(start, None)]);
        let mut next = vec![(start, None::<usize>)];
        while let Some((n, before)) = next.pop() {
            for &l in &at[&n] {
                if before.is_some_and(|b| order[b].0 == l) {
                    continue;
                }
                let back = links[l].ends[0].0 != n;
                let to = links[l].ends[usize::from(!back)].0;
                if reached.contains_key(&to) {
                    branches.problem = Some("it goes round in a loop");
                    return;
                }
                let index = order.len();
                order.push((l, back, to, before));
                reached.insert(to, Some(index));
                next.push((to, Some(index)));
            }
        }
        let mut flows = vec![0.0; order.len()];
        for (n, takes) in wanted {
            if let Some(Some(section)) = reached.get(n) {
                flows[*section] += takes.iter().map(|(_, f)| f).sum::<f64>();
            }
        }
        for i in (0..order.len()).rev() {
            if let Some(before) = order[i].3 {
                flows[before] += flows[i];
            }
        }
        let class = self.system(branches.system).map(|s| s.class);
        let Some((density, viscosity)) = class.ok().and_then(fluid) else {
            return;
        };
        let mut lost: Vec<f64> = vec![];
        for (i, (l, back, _, before)) in order.iter().enumerate() {
            let link = &links[*l];
            let Ok(run) = self.run(link.run) else {
                return;
            };
            let kind = network.kinds[&link.run].0;
            let [w, h] = run.size.map(|v| v / 1000.0);
            let (area, across) = match kind.is_round() {
                true => (PI * w * w / 4.0, w),
                false => (w * h, 2.0 * w * h / (w + h)),
            };
            let velocity = flows[i] / 1000.0 / area;
            let dynamic = density * velocity * velocity / 2.0;
            let is_duct = matches!(kind, RunKind::Duct | RunKind::RoundDuct);
            let steel = || {
                let name = self.type_of(link.run).and_then(|t| self.name(t));
                name.is_ok_and(|n| n.to_lowercase().contains("steel"))
            };
            // In metres.
            let roughness = match is_duct {
                true => 9e-5,
                false if steel() => 4.5e-5,
                false => 1.5e-6,
            };
            let reynolds = velocity * across / viscosity;
            let factor = friction_factor(reynolds, roughness / across);
            let friction = factor * link.length() / 1000.0 / across * dynamic;
            let coefficient = before.map_or(0.0, |b| {
                let (from, came_back, node, _) = order[b];
                let turned = dot(links[from].heading(came_back), link.heading(*back));
                let turn = turned.clamp(-1.0, 1.0).acos() / FRAC_PI_2;
                let divides = at[&node].len() > 2;
                let [straight, elbow, branch] = match is_duct {
                    true => [0.1, 0.3, 0.8],
                    false => [0.2, 0.9, 1.8],
                };
                let same = self.run(links[from].run).is_ok_and(|r| r.size == run.size);
                match (turn < 0.05, divides) {
                    (true, false) if same => 0.0,
                    (true, _) => straight,
                    (false, true) => branch,
                    (false, false) => elbow * turn,
                }
            });
            let fitting = coefficient * dynamic;
            lost.push(before.map_or(0.0, |b| lost[b]) + friction + fitting);
            branches.sections.push(Section {
                run: link.run,
                length: link.length(),
                flow: flows[i],
                velocity,
                friction,
                fitting,
                before: *before,
            });
        }
        for (n, takes) in wanted {
            let section = reached.get(n).copied().flatten();
            for (element, flow) in takes {
                let own = self.number_of(*element, "Pressure Drop").unwrap_or(0.0);
                branches.terminals.push(Terminal {
                    element: *element,
                    flow: *flow,
                    loss: section.map_or(0.0, |s| lost[s]) + own,
                    section,
                });
            }
        }
        branches.terminals.sort_by(|a, b| b.loss.total_cmp(&a.loss));
    }

    /// What a circuit feeds, such as "3 × Downlight, Socket Outlet".
    pub fn circuit_feeds(&self, circuit: &crate::Circuit) -> String {
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for member in circuit.members() {
            let name = self.family_of(*member).and_then(|f| self.name(f));
            *kinds.entry(name.unwrap_or("?")).or_default() += 1;
        }
        let feeds = kinds.into_iter().map(|(name, n)| match n {
            1 => name.to_string(),
            n => format!("{n} × {name}"),
        });
        feeds.collect::<Vec<_>>().join(", ")
    }

    /// What a panel is called: its mark, or else its type.
    pub fn panel_name(&self, panel: ElementId) -> String {
        let mark = self
            .parameter(panel, crate::BuiltIn::Mark)
            .ok()
            .and_then(|p| match p.value {
                Some(Value::Text(t)) if !t.is_empty() => Some(t.to_string()),
                _ => None,
            });
        let kind = || {
            self.type_of(panel)
                .and_then(|t| self.name(t))
                .map(String::from)
        };
        mark.or_else(|| kind().ok()).unwrap_or_default()
    }

    /// Every panel with the circuits it feeds, by number.
    pub fn panels(&self) -> Vec<(ElementId, Vec<PanelRow>)> {
        let mut panels: BTreeMap<ElementId, Vec<PanelRow>> = BTreeMap::new();
        for (id, circuit) in self.circuits() {
            let load = self.circuit_load(circuit);
            panels.entry(circuit.panel).or_default().push(PanelRow {
                circuit: id,
                number: circuit.number,
                feeds: self.circuit_feeds(circuit),
                load,
                amps: load / VOLTS,
                rating: circuit.rating,
            });
        }
        panels.into_iter().collect()
    }
}

impl Transaction<'_> {
    /// Gives each run the most that flows through any part of it. Returns how
    /// many it changed.
    pub fn set_flows(&mut self, all: &[Branches]) -> Result<usize> {
        let mut most: BTreeMap<ElementId, f64> = BTreeMap::new();
        for section in all.iter().flat_map(|b| &b.sections) {
            let flow = most.entry(section.run).or_default();
            *flow = flow.max(section.flow);
        }
        let mut changed = 0;
        for (id, flow) in most {
            // Adding up leaves a hair over.
            let flow = (flow * 1e6).round() / 1e6;
            if self.run(id)?.flow != flow {
                self.set_parameter(id, crate::BuiltIn::Flow, Value::Number(flow))?;
                changed += 1;
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friction_follows_the_moody_chart() {
        // Read off the chart.
        for (reynolds, roughness, factor) in [
            (1000.0, 0.0, 0.064),
            (1e5, 1e-4, 0.0185),
            (1e5, 1e-3, 0.0222),
            (1e6, 1e-4, 0.0134),
            (1e7, 1e-2, 0.0379),
        ] {
            let found = friction_factor(reynolds, roughness);
            assert!((found / factor - 1.0).abs() < 0.02, "{found} {factor}");
        }
        assert_eq!(friction_factor(0.0, 0.0), 0.0);
    }
}
