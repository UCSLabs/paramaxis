//! Looking for trouble: things in the same place, and services that lead
//! nowhere.

use std::collections::{BTreeMap, BTreeSet};

use crate::slab::signed_area;
use crate::{BuildingModel, Category, Document, ElementId, Loop, Point2};

/// Two things that take up some of the same space.
#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    pub pair: [ElementId; 2],
    /// Somewhere in the middle of it.
    pub at: Point2,
    pub elevation: f64,
    /// In cubic millimetres.
    pub volume: f64,
}

/// Something that a check found wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub element: ElementId,
    pub problem: String,
}

/// An upright block: outlines and holes, and the heights it runs between.
struct Block {
    loops: Vec<Loop>,
    low: f64,
    high: f64,
    bounds: [f64; 4],
}

impl Block {
    fn new(loops: Vec<Loop>, low: f64, high: f64) -> Option<Self> {
        let points = || loops.iter().flatten();
        let least = |of: fn(&Point2) -> f64| points().map(of).fold(f64::MAX, f64::min);
        let most = |of: fn(&Point2) -> f64| points().map(of).fold(f64::MIN, f64::max);
        let bounds = [least(|p| p.x), least(|p| p.y), most(|p| p.x), most(|p| p.y)];
        (high > low && points().next().is_some()).then_some(Self {
            loops,
            low,
            high,
            bounds,
        })
    }
}

/// How far into each other things must go to count.
const DEPTH: f64 = 1.0;

impl BuildingModel {
    /// What something is made of. Where it slopes, short lengths stand in for it.
    fn blocks(&self, id: ElementId) -> Vec<Block> {
        if let Some(wall) = self.walls().get(&id)
            && !wall.is_in_parts()
        {
            let pieces = match wall.courses() {
                Some(courses) => courses.iter().flat_map(crate::WallShape::pieces).collect(),
                None => wall.pieces(),
            };
            let blocks = pieces.iter().flat_map(|piece| {
                let ranges = piece.solid.iter();
                ranges.filter_map(|(low, high)| Block::new(vec![piece.outline()], *low, *high))
            });
            return blocks.collect();
        }
        if let Some(slab) = self.slabs().get(&id) {
            if slab.faces.is_empty() {
                return Block::new(slab.loops.clone(), slab.bottom, slab.top)
                    .into_iter()
                    .collect();
            }
            let faces = slab.faces.iter().filter_map(|face| {
                let heights = face.corners.iter().map(|(_, z)| *z);
                let least = heights.clone().fold(f64::MAX, f64::min);
                let most = heights.fold(f64::MIN, f64::max);
                let middle = face.corners_up(slab.thickness / 2.0);
                let outline = middle.iter().map(|(p, _)| *p).collect();
                let (low, high) = (slab.bottom + least, slab.bottom + slab.thickness + most);
                Block::new(vec![outline], low, high)
            });
            return faces.collect();
        }
        let Some(component) = self.components().get(&id) else {
            return vec![];
        };
        let slices = |p: &crate::Prism| -> Vec<Block> {
            // All that a mesh covers between two heights counts, so those are closer.
            let (each, most) = match p.mesh {
                Some(_) => (100.0, 60.0),
                None => (250.0, 40.0),
            };
            let count = ((p.high - p.low) / each).ceil().clamp(1.0, most);
            let step = (p.high - p.low) / count;
            let slice = |i: u32| {
                let low = p.low + step * f64::from(i);
                let outlines = match &p.mesh {
                    Some(mesh) => mesh.between(low, low + step),
                    None => vec![p.outline_at(low + step / 2.0)],
                };
                Block::new(outlines, low, low + step)
            };
            (0..count as u32).filter_map(slice).collect()
        };
        let (leaning, plain): (Vec<_>, Vec<_>) = component
            .real_parts()
            .partition(|p| p.top.is_some() || p.mesh.is_some());
        let leaning: Vec<_> = leaning.into_iter().flat_map(slices).collect();
        let blocks = plain.into_iter().flat_map(|prism| {
            let (low, high) = prism.extent();
            let rise = (high - low) - (prism.high - prism.low);
            // A sloping length is cut up, so that each part is nearly level.
            let parts = match prism.outline.len() == 4 {
                true => (rise / 100.0).ceil().clamp(1.0, 60.0) as u32,
                false => 1,
            };
            let outline = &prism.outline;
            (0..parts).filter_map(move |i| {
                if parts == 1 {
                    return Block::new(vec![outline.clone()], low, high);
                }
                let between = |a: Point2, b: Point2, t: f64| {
                    Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
                };
                let (from, to) = (
                    f64::from(i) / f64::from(parts),
                    f64::from(i + 1) / f64::from(parts),
                );
                let [a, b, c, d] = [outline[0], outline[1], outline[2], outline[3]];
                let part = vec![
                    between(a, b, from),
                    between(a, b, to),
                    between(d, c, to),
                    between(d, c, from),
                ];
                let rises = part.iter().map(|p| prism.rise_at(*p));
                let middle = rises.sum::<f64>() / 4.0;
                Block::new(vec![part], prism.low + middle, prism.high + middle)
            })
        });
        blocks.chain(leaning).collect()
    }

    /// Everything in one set of categories that runs into something in another.
    pub fn clashes(
        &self,
        doc: &Document,
        a: &BTreeSet<Category>,
        b: &BTreeSet<Category>,
    ) -> Vec<Clash> {
        const CELL: f64 = 2000.0;
        let ids = self.walls().keys().chain(self.slabs().keys());
        let ids: BTreeSet<_> = ids.chain(self.components().keys()).copied().collect();
        let category = |id: ElementId| doc.category(id).ok();
        let of = |wanted: &BTreeSet<Category>| -> Vec<(ElementId, Vec<Block>)> {
            let found = ids.iter().copied();
            let found = found.filter(|id| category(*id).is_some_and(|c| wanted.contains(&c)));
            found.map(|id| (id, self.blocks(id))).collect()
        };
        let (firsts, seconds) = (of(a), of(b));
        // The second set by the squares of the plan it covers.
        let squares = |block: &Block| {
            let [x0, y0, x1, y1] = block.bounds.map(|v| (v / CELL).floor() as i64);
            (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
        };
        let mut index: BTreeMap<(i64, i64), Vec<(usize, usize)>> = BTreeMap::new();
        for (i, (_, blocks)) in seconds.iter().enumerate() {
            for (j, block) in blocks.iter().enumerate() {
                for square in squares(block) {
                    index.entry(square).or_default().push((i, j));
                }
            }
        }
        let mut found: BTreeMap<[ElementId; 2], Clash> = BTreeMap::new();
        for (id, blocks) in &firsts {
            for block in blocks {
                let near = squares(block).filter_map(|s| index.get(&s)).flatten();
                let near: BTreeSet<_> = near.copied().collect();
                for (i, j) in near {
                    let (other, blocks) = &seconds[i];
                    if id == other || self.belong(doc, *id, *other) {
                        continue;
                    }
                    let Some((at, elevation, volume)) = shared(block, &blocks[j]) else {
                        continue;
                    };
                    let pair = [*id.min(other), *id.max(other)];
                    let clash = found.entry(pair).or_insert(Clash {
                        pair,
                        at,
                        elevation,
                        volume: 0.0,
                    });
                    clash.volume += volume;
                }
            }
        }
        found.into_values().collect()
    }

    /// Whether two things are meant to be in the same place.
    fn belong(&self, doc: &Document, a: ElementId, b: ElementId) -> bool {
        let rests = |a, b| {
            let mut at = doc.support_of(a);
            while let Some(id) = at {
                if id == b {
                    return true;
                }
                at = doc.support_of(id);
            }
            false
        };
        let group = [a, b].map(|id| doc.category(id).ok());
        let joined = |c: Option<Category>| {
            c.is_some_and(|c| {
                c.is_run() || c == Category::StructuralFraming || c == Category::Walls
            })
        };
        // Runs join runs of their own kind, as beams do beams and walls walls.
        rests(a, b) || rests(b, a) || (group[0] == group[1] && joined(group[0]))
    }
}

/// What two blocks have in common: somewhere in it, and how much there is.
fn shared(a: &Block, b: &Block) -> Option<(Point2, f64, f64)> {
    let (low, high) = (a.low.max(b.low), a.high.min(b.high));
    let apart = (0..2)
        .any(|i| a.bounds[i + 2] - b.bounds[i] < DEPTH || b.bounds[i + 2] - a.bounds[i] < DEPTH);
    if high - low < DEPTH || apart {
        return None;
    }
    let common = crate::cut::common(&a.loops, &b.loops);
    // Touching along an edge leaves slivers, which do not count.
    let thick = |l: &&Loop| {
        let around: f64 = crate::slab::edges(l).map(|e| e.length()).sum();
        signed_area(l).abs() / around.max(1.0) > DEPTH / 2.0
    };
    let first = common.iter().find(thick)?;
    let area: f64 = common.iter().map(|l| signed_area(l)).sum();
    let count = first.len() as f64;
    let sum = first.iter().fold((0.0, 0.0), |s, p| (s.0 + p.x, s.1 + p.y));
    let at = Point2::new(sum.0 / count, sum.1 / count);
    Some((at, (low + high) / 2.0, area.abs() * (high - low)))
}

impl Document {
    /// Runs with ends that lead nowhere, and devices that nothing feeds.
    pub fn faults(&self, model: &BuildingModel) -> Vec<Fault> {
        let mut faults: Vec<Fault> = self
            .loose_ends(model)
            .into_iter()
            .map(|(element, count)| Fault {
                element,
                problem: match count {
                    1 => "one end is not joined to anything".into(),
                    _ => "neither end is joined to anything".into(),
                },
            })
            .collect();
        let fed: BTreeSet<_> = self
            .circuits()
            .into_iter()
            .flat_map(|(_, c)| c.members().iter().copied())
            .collect();
        for (id, component) in model.components() {
            let needs = component.category.is_electrical()
                && component.category != Category::ElectricalEquipment
                && self.load_of(*id) > 0.0;
            if needs && !fed.contains(id) {
                faults.push(Fault {
                    element: *id,
                    problem: "it is not on a circuit".into(),
                });
            }
        }
        for (_, circuit) in self.circuits() {
            let amps = self.circuit_load(circuit) / 230.0;
            if amps > circuit.rating {
                faults.push(Fault {
                    element: circuit.panel,
                    problem: format!(
                        "circuit {} draws {amps:.1} A, and is rated at {} A",
                        circuit.number, circuit.rating
                    ),
                });
            }
        }
        faults
    }
}
