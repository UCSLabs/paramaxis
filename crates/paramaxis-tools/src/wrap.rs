//! How the layers outside a wall's core turn the corner at its openings and at
//! ends that meet nothing.

use std::collections::BTreeMap;

use paramaxis_core::{Coat, Document, ElementId, Layer, Line2, Point2, WallShape};

use crate::layers::beside;
use crate::{LayerShape, PlanWall};

const NEAR: f64 = 1e-6;

/// A layer that turns the corner.
#[derive(Debug, Clone, PartialEq)]
struct Turn {
    /// How deep it is in its wall, from the exterior.
    from: f64,
    to: f64,
    /// How far from the edge it is, with others outside it.
    out: f64,
    /// Where it stops, on its way to the other side.
    reach: f64,
    material: Option<ElementId>,
    coat: Option<Coat>,
}

impl Turn {
    fn thickness(&self) -> f64 {
        self.to - self.from
    }

    /// From the edge of the opening to its far side.
    fn far(&self) -> f64 {
        self.out + self.thickness()
    }
}

/// The edge of an opening, or an end, with what goes round it.
struct Edge {
    wall: ElementId,
    /// On the exterior.
    at: Point2,
    /// Towards the interior, and along into the wall.
    across: (f64, f64),
    along: (f64, f64),
    width: f64,
    /// Those from the exterior and from the interior, the outermost first.
    turns: [Vec<Turn>; 2],
}

fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

/// What turns from each side, of a wall with these layers.
fn turns(doc: &Document, wall: ElementId, sides: [bool; 2]) -> Option<[Vec<Turn>; 2]> {
    let structure = doc.structure(doc.type_of(wall).ok()?).ok()?;
    let thick = |layers: &[Layer]| layers.iter().map(|l| l.thickness).sum::<f64>();
    let core = thick(structure.exterior());
    let core = [core, core + thick(structure.core())];
    let mut found = [vec![], vec![]];
    let coat = |m: Option<ElementId>| Some(doc.material(m?).ok()?.coat);
    let mut add = |side: usize, layer: &Layer, from: f64| {
        if sides[side] && layer.wraps() {
            let out = found[side].last().map_or(0.0, Turn::far);
            found[side].push(Turn {
                from,
                to: from + layer.thickness,
                out,
                reach: 0.0,
                material: layer.material,
                coat: coat(layer.material),
            });
        }
    };
    let mut depth = 0.0;
    for layer in structure.exterior() {
        add(0, layer, depth);
        depth += layer.thickness;
    }
    let mut depth = structure.width();
    for layer in structure.interior().iter().rev() {
        depth -= layer.thickness;
        add(1, layer, depth);
    }
    let meet = !found[0].is_empty() && !found[1].is_empty();
    let middle = (core[0] + core[1]) / 2.0;
    for (side, turns) in found.iter_mut().enumerate() {
        let reach = if meet { middle } else { core[1 - side] };
        turns.iter_mut().for_each(|t| t.reach = reach);
    }
    Some(found)
}

impl Edge {
    fn place(&self, across: f64, along: f64) -> Point2 {
        let (a, b) = (self.across, self.along);
        Point2::new(
            self.at.x + a.0 * across + b.0 * along,
            self.at.y + a.1 * across + b.1 * along,
        )
    }

    /// How far across and along a place is.
    fn local(&self, p: Point2) -> (f64, f64) {
        let by = (p.x - self.at.x, p.y - self.at.y);
        (dot(by, self.across), dot(by, self.along))
    }

    /// How much wall it takes up.
    fn room(&self) -> f64 {
        let far = self.turns.iter().filter_map(|t| t.last());
        far.map(Turn::far).fold(0.0, f64::max)
    }

    /// How far from the edge what is at some depth starts.
    fn cut_at(&self, depth: f64) -> f64 {
        let [outer, inner] = &self.turns;
        // What stops at a layer leaves the face of that layer as it was.
        let meet = !outer.is_empty() && !inner.is_empty();
        let past = if meet { NEAR } else { -NEAR };
        let outer = outer.iter().filter(|t| t.to <= depth + NEAR);
        let outer = outer.filter(|t| depth <= t.reach + past);
        let inner = inner.iter().filter(|t| t.from >= depth - NEAR);
        let inner = inner.filter(|t| depth >= t.reach - past);
        outer.chain(inner).map(Turn::far).fold(0.0, f64::max)
    }

    /// Takes what goes round out of a line between two layers.
    fn mend_line(&self, line: Line2) -> Vec<Line2> {
        let (a, b) = (self.local(line.start), self.local(line.end));
        let cut = self.cut_at(a.0);
        let is_along = (a.0 - b.0).abs() < 1e-3 && a.0 > NEAR && a.0 < self.width - NEAR;
        let (low, high) = (a.1.min(b.1), a.1.max(b.1));
        if !is_along || cut <= 0.0 || high <= NEAR || low >= cut - NEAR {
            return vec![line];
        }
        let parts = [(low, 0.0), (cut, high)];
        let left = parts.into_iter().filter(|(from, to)| to - from > NEAR);
        left.map(|(from, to)| Line2::new(self.place(a.0, from), self.place(a.0, to)))
            .collect()
    }

    /// The lines between what goes round.
    fn own_lines(&self) -> Vec<Line2> {
        let [outer, inner] = &self.turns;
        let up = |t: &Turn, side: f64| {
            Line2::new(self.place(side, t.far()), self.place(t.reach, t.far()))
        };
        let mut lines: Vec<_> = outer.iter().map(|t| up(t, t.to)).collect();
        lines.extend(inner.iter().map(|t| up(t, t.from)));
        // Where the two sides meet, unless they are the same.
        let made = |turns: &[Turn]| {
            let made = turns.iter().map(|t| (t.thickness(), t.material));
            made.collect::<Vec<_>>()
        };
        if let (Some(first), false) = (outer.first(), inner.is_empty())
            && made(outer) != made(inner)
        {
            let at = |along| self.place(first.reach, along);
            lines.push(Line2::new(at(0.0), at(self.room())));
        }
        lines
    }

    /// What is left of one layer, between two depths.
    fn mend_layer(&self, from: f64, to: f64, outlines: Vec<Vec<Point2>>) -> Vec<Vec<Point2>> {
        let [outer, inner] = &self.turns;
        let mut holes = vec![];
        let mut outside = outer.iter().filter(|t| t.to <= from + NEAR);
        if let Some(last) = outside.next_back() {
            holes.push((from, to.min(last.reach), last.far()));
        }
        let mut outside = inner.iter().filter(|t| t.from >= to - NEAR);
        if let Some(last) = outside.next_back() {
            holes.push((from.max(last.reach), to, last.far()));
        }
        holes.retain(|(a, b, _)| b - a > NEAR);
        holes.into_iter().fold(outlines, |outlines, hole| {
            let left = outlines.into_iter().flat_map(|o| self.without(o, hole));
            left.collect()
        })
    }

    /// An outline without what is between two depths, as far along as a place.
    fn without(&self, outline: Vec<Point2>, (low, high, far): (f64, f64, f64)) -> Vec<Vec<Point2>> {
        let along = outline.iter().map(|p| self.local(*p).1);
        let (a, b) = along.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        if b <= NEAR || a >= far - NEAR {
            return vec![outline];
        }
        let (low_on, high_on) = (self.place(low, 0.0), self.place(high, 0.0));
        let between = beside(&outline, low_on, self.along, self.place(low - 1.0, 0.0));
        let between = beside(&between, high_on, self.along, self.place(high + 1.0, 0.0));
        let parts = [
            beside(&outline, low_on, self.along, high_on),
            beside(&outline, high_on, self.along, low_on),
            beside(&between, self.place(low, far), self.across, low_on),
        ];
        let has_size = |o: &Vec<Point2>| {
            let (first, last) = (o.first(), o.last());
            first.zip(last).is_some_and(|(a, b)| {
                let next = o.iter().skip(1).chain([a]);
                let twice = o.iter().zip(next).map(|(p, q)| p.x * q.y - q.x * p.y);
                o.len() > 2 && a != b && twice.sum::<f64>().abs() > 1e-3
            })
        };
        parts.into_iter().filter(has_size).collect()
    }

    fn own_layers(&self) -> impl Iterator<Item = LayerShape> {
        let outer = self.turns[0].iter().map(|t| (t, t.to, t.reach));
        let inner = self.turns[1].iter().map(|t| (t, t.reach, t.from));
        outer.chain(inner).filter_map(|(t, from, to)| {
            let corners = [(from, t.out), (to, t.out), (to, t.far()), (from, t.far())];
            Some(LayerShape {
                id: self.wall,
                outlines: vec![corners.map(|(a, b)| self.place(a, b)).to_vec()],
                coat: t.coat?,
            })
        })
    }
}

/// Where the layers of the walls that a plan cuts through turn the corner.
pub(crate) struct Wraps(BTreeMap<ElementId, Vec<Edge>>);

impl Wraps {
    pub(crate) fn new(
        doc: &Document,
        shapes: &BTreeMap<ElementId, WallShape>,
        walls: &[PlanWall],
    ) -> Self {
        let cut = walls.iter().filter(|w| w.is_cut && !w.is_curtain);
        let all = cut.filter_map(|w| {
            let edges = edges(doc, shapes.get(&w.id)?, w)?;
            (!edges.is_empty()).then_some((w.id, edges))
        });
        Self(all.collect())
    }

    fn of(&self, wall: ElementId) -> &[Edge] {
        self.0.get(&wall).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn mend_lines(&self, lines: Vec<(ElementId, Line2)>) -> Vec<(ElementId, Line2)> {
        let lines = lines.into_iter().flat_map(|(id, line)| {
            let edges = self.of(id).iter();
            let left = edges.fold(vec![line], |left, edge| {
                left.into_iter().flat_map(|l| edge.mend_line(l)).collect()
            });
            left.into_iter().map(move |l| (id, l))
        });
        let edges = self.0.values().flatten();
        let own = edges.flat_map(|e| e.own_lines().into_iter().map(|l| (e.wall, l)));
        lines.chain(own).collect()
    }

    /// What is left of a layer of a wall, between two shares of the way across.
    pub(crate) fn mend_layer(
        &self,
        wall: ElementId,
        [from, to]: [f64; 2],
        outlines: Vec<Vec<Point2>>,
    ) -> Vec<Vec<Point2>> {
        self.of(wall).iter().fold(outlines, |outlines, edge| {
            edge.mend_layer(from * edge.width, to * edge.width, outlines)
        })
    }

    pub(crate) fn own_layers(&self) -> impl Iterator<Item = LayerShape> {
        self.0.values().flatten().flat_map(Edge::own_layers)
    }
}

/// The edges of a wall that something goes round. Walls that curve or lean are
/// left as they are.
fn edges(doc: &Document, shape: &WallShape, wall: &PlanWall) -> Option<Vec<Edge>> {
    let g = &shape.geometry;
    let wrapping = doc.structure(doc.type_of(wall.id).ok()?).ok()?.wrapping();
    if g.location_line.is_arc() || shape.slant != 0.0 || shape.is_part() {
        return None;
    }
    let along = g.location_line.direction_at(0.0);
    let back = (-along.0, -along.1);
    let across = (
        (g.interior_face.start.x - g.exterior_face.start.x) / g.width,
        (g.interior_face.start.y - g.exterior_face.start.y) / g.width,
    );
    let at_openings = turns(doc, wall.id, wrapping.openings.sides())?;
    let at_ends = turns(doc, wall.id, wrapping.ends.sides())?;
    let edge = |at: Point2, along, turns: &[Vec<Turn>; 2]| Edge {
        wall: wall.id,
        at,
        across,
        along,
        width: g.width,
        turns: turns.clone(),
    };
    let none = [vec![], vec![]];
    let corners = shape.end_corners();
    let mut all = vec![];
    for (i, along) in [along, back].into_iter().enumerate() {
        let turns = match shape.joined()[i] {
            // Nothing goes round, but what is next to it keeps clear.
            true => &none,
            false => &at_ends,
        };
        all.push(edge(corners[i][0], along, turns));
    }
    for opening in wall.openings.iter().filter(|o| o.is_cut) {
        let [near, far] = opening.ends;
        all.push(edge(near[0], back, &at_openings));
        all.push(edge(far[0], along, &at_openings));
    }
    // Two that face each other need room between them for both.
    let has_room = |one: &Edge| {
        let mut others = all.iter().filter(|o| dot(o.along, one.along) < 0.0);
        others.all(|o| {
            let apart = one.local(o.at).1;
            apart < -NEAR || apart > one.room() + o.room() + 1.0
        })
    };
    let keep: Vec<_> = all.iter().map(|e| e.room() > 0.0 && has_room(e)).collect();
    let mut keep = keep.into_iter();
    all.retain(|_| keep.next() == Some(true));
    Some(all)
}

#[cfg(test)]
mod tests {
    use paramaxis_core::{
        BuildingModel, BuiltIn, LayerFunction, Transaction, Value, WallExtent, WallPlacement,
        WallStructure, starter,
    };

    use super::*;

    fn area(outlines: &[Vec<Point2>]) -> f64 {
        let one = |outline: &Vec<Point2>| {
            let next = outline.iter().cycle().skip(1);
            let twice = outline.iter().zip(next);
            let twice: f64 = twice.map(|(a, b)| a.x * b.y - b.x * a.y).sum();
            twice.abs() / 2.0
        };
        outlines.iter().map(one).sum()
    }

    /// Brick, cavity, block and plaster, with an opening in the middle.
    fn wall() -> (Document, ElementId, f64) {
        let mut doc = starter::empty().unwrap();
        let made = doc.transact("Wall", |t| {
            t.add_usual_materials()?;
            let named = |t: &Transaction<'_>, name: &str| {
                let mut all = t.materials().into_iter();
                all.find(|m| t.name(*m) == Ok(name))
            };
            let layer = |t: &Transaction<'_>, function, thickness, name: &str| Layer {
                material: named(t, name),
                ..Layer::new(function, thickness)
            };
            use LayerFunction as F;
            let kind = t.duplicate_type(t.default_wall_type(), "Cavity")?;
            let outer = vec![
                layer(t, F::Finish, 100.0, "Facing Brick"),
                layer(t, F::ThermalAir, 50.0, "Plaster"),
            ];
            let core = vec![layer(t, F::Structure, 140.0, "Concrete Block")];
            let inner = vec![layer(t, F::Finish, 10.0, "Plaster")];
            t.set_structure(kind, WallStructure::new(outer, core, inner)?)?;
            let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(6000.0, 0.0));
            let level = t.levels()[0];
            let up = WallExtent::Up(3000.0);
            let wall = t.create_wall(&WallPlacement::new(kind, level, line, up))?;
            t.create_wall_opening(wall, level, 3000.0, 800.0, [900.0, 1200.0])?;
            Ok((wall, 900.0))
        });
        let (wall, wide) = made.unwrap();
        (doc, wall, wide)
    }

    fn set(doc: &mut Document, wall: ElementId, at: BuiltIn, to: &str) {
        let kind = doc.type_of(wall).unwrap();
        let to = Value::Choice(to.into());
        doc.transact("Wrap", |t| t.set_parameter(kind, at, to))
            .unwrap();
    }

    /// The area of each material, and the total length of the lines between.
    fn drawn(doc: &Document, wall: ElementId) -> ([f64; 3], f64) {
        let model = BuildingModel::new(doc);
        let level = doc.levels()[0];
        let walls = crate::walls_on(doc, model.walls(), level, 1200.0).unwrap();
        let shapes = crate::layer_shapes_on(doc, model.walls(), &walls, level, 1200.0);
        let mut areas = [0.0; 3];
        for shape in shapes.iter().filter(|s| s.id == wall) {
            let names = ["Facing Brick", "Concrete Block", "Plaster"];
            let is = |name: &&str| {
                let mut all = doc.materials().into_iter();
                let found = all.find(|m| doc.name(*m) == Ok(*name)).unwrap();
                doc.material(found).unwrap().coat == shape.coat
            };
            areas[names.iter().position(is).unwrap()] += area(&shape.outlines);
        }
        let lines = crate::layers_on(doc, model.walls(), &walls, level, 1200.0);
        (areas, lines.iter().map(|(_, l)| l.length()).sum())
    }

    #[track_caller]
    fn near(found: ([f64; 3], f64), areas: [f64; 3], length: f64) {
        let close = |a: f64, b: f64| (a - b).abs() < 1.0;
        let all = found.0.iter().zip(areas).all(|(a, b)| close(*a, b));
        assert!(
            all && close(found.1, length),
            "{found:?} {areas:?} {length}"
        );
    }

    #[test]
    fn finishes_turn_the_corner() {
        let (mut doc, wall, wide) = wall();
        let long = 6000.0 - wide;
        let plain = [long * 100.0, long * 140.0, long * 60.0];
        near(drawn(&doc, wall), plain, 3.0 * long);

        // Brick goes past the cavity and the block on each side of the opening,
        // and what is behind it is that much shorter.
        set(&mut doc, wall, BuiltIn::WrapsAtOpenings, "Exterior");
        let [b, c, p] = plain;
        let one = [b + 2.0 * 19000.0, c - 2.0 * 14000.0, p - 2.0 * 5000.0];
        // Two lines lose 100 at each side, and there is one across of 190.
        near(drawn(&doc, wall), one, 3.0 * long + 2.0 * (190.0 - 200.0));

        // From both sides they meet in the middle of the block.
        set(&mut doc, wall, BuiltIn::WrapsAtOpenings, "Both");
        let both = [b + 2.0 * 12000.0, c - 2.0 * 7700.0, p - 2.0 * 4300.0];
        let lines = (120.0 + 70.0 + 100.0) - (100.0 + 100.0 + 10.0);
        near(drawn(&doc, wall), both, 3.0 * long + 2.0 * lines);

        // Ends are by themselves, and the same here.
        set(&mut doc, wall, BuiltIn::WrapsAtOpenings, "None");
        set(&mut doc, wall, BuiltIn::WrapsAtEnds, "Exterior");
        near(drawn(&doc, wall), one, 3.0 * long - 20.0);

        // Not where another wall is met, which joins the layers instead.
        let before = drawn(&doc, wall);
        doc.transact("Corner", |t| {
            let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(0.0, -4000.0));
            let (kind, level) = (t.type_of(wall)?, t.levels()[0]);
            t.create_wall(&WallPlacement::new(
                kind,
                level,
                line,
                WallExtent::Up(3000.0),
            ))
        })
        .unwrap();
        let after = drawn(&doc, wall);
        assert!(after.0[1] > before.0[1], "one end has its block back");
    }

    #[test]
    fn a_layer_can_stay_as_it_is() {
        let (mut doc, wall, _) = wall();
        let before = drawn(&doc, wall);
        set(&mut doc, wall, BuiltIn::WrapsAtOpenings, "Interior");
        set(&mut doc, wall, BuiltIn::WrapsAtEnds, "Both");
        let kind = doc.type_of(wall).unwrap();
        let structure = doc.structure(kind).unwrap().clone();
        let stay = |layers: &[Layer]| {
            let layers = layers.iter().cloned();
            let stay = layers.map(|l| Layer {
                wraps: Some(false),
                ..l
            });
            stay.collect::<Vec<_>>()
        };
        let still = WallStructure::new(
            stay(structure.exterior()),
            structure.core().to_vec(),
            stay(structure.interior()),
        );
        let still = still.unwrap().with_wrapping(structure.wrapping());
        doc.transact("Stay", |t| t.set_structure(kind, still))
            .unwrap();
        let after = drawn(&doc, wall);
        near(after, before.0, before.1);
        let wrapping = doc.structure(kind).unwrap().wrapping();
        assert_eq!(wrapping.ends.name(), "Both");
        // There is no such place.
        let odd = Value::Choice("Sideways".into());
        let set = doc.transact("Odd", |t| t.set_parameter(kind, BuiltIn::WrapsAtEnds, odd));
        assert!(set.is_err());
    }
}
