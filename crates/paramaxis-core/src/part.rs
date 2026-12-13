//! Walls, floors, ceilings and roofs taken apart into their layers, and those
//! divided further, for planning how they are built.
//!
//! A part only says which piece of its host it is, so it follows the host. All
//! else, from rooms to schedules of walls, goes on using the whole host.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::cut::ShaftShape;
use crate::document::wrong_kind;
use crate::joins::Role;
use crate::model::Shape;
use crate::transaction::{Transaction, check_straight};
use crate::{
    BuildingModel, Category, Document, ElementId, Error, Layer, Line2, Point2, Result, SlabShape,
    Transform, WallShape,
};

/// A piece of a layered element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Part {
    pub host: ElementId,
    /// The first and last of the host's layers that are in it, from the
    /// exterior or the top. Those without a thickness do not count.
    pub first: usize,
    pub last: usize,
    /// How many layers the host had.
    pub count: usize,
    /// Lines that it was divided along, and whether it is on the left of each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<(Line2, bool)>,
    /// Left out of the building.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
}

impl Part {
    pub fn check(&self) -> Result<()> {
        if self.first > self.last || self.last >= self.count {
            return Err(Error::InvalidValue("a part has no layers".into()));
        }
        self.cuts
            .iter()
            .try_for_each(|(line, _)| check_straight(*line))
    }

    /// The two as one, if one carries on from the other.
    fn with(&self, other: &Self) -> Option<Self> {
        let lacks = |a: &Self, b: &Self| -> Vec<(Line2, bool)> {
            let cuts = a.cuts.iter().filter(|c| !b.cuts.contains(c));
            cuts.copied().collect()
        };
        let (own, others) = (lacks(self, other), lacks(other, self));
        let mut both = self.clone();
        match (&own[..], &others[..]) {
            ([], []) => {
                if self.last + 1 != other.first && other.last + 1 != self.first {
                    return None;
                }
                both.first = self.first.min(other.first);
                both.last = self.last.max(other.last);
            }
            // Either side of the same line.
            ([(a, x)], [(b, y)])
                if a == b && x != y && (self.first, self.last) == (other.first, other.last) =>
            {
                both.cuts.retain(|(line, _)| line != a);
            }
            _ => return None,
        }
        Some(both)
    }

    pub fn carry(&mut self, transform: &Transform) {
        for (line, left) in &mut self.cuts {
            *line = transform.apply_line(*line);
            *left ^= transform.is_mirrored();
        }
    }
}

/// A part as built, in the same terms as what it is part of.
#[derive(Debug, Clone, PartialEq)]
pub enum PartShape {
    Wall(Box<WallShape>),
    Slab(SlabShape),
}

impl PartShape {
    /// Of its face, in square millimetres.
    pub fn area(&self) -> f64 {
        match self {
            Self::Wall(wall) => wall.area(),
            Self::Slab(slab) => slab.area(),
        }
    }

    pub fn volume(&self) -> f64 {
        match self {
            Self::Wall(wall) => wall.volume(),
            Self::Slab(slab) => slab.volume(),
        }
    }

    pub fn thickness(&self) -> f64 {
        match self {
            Self::Wall(wall) => wall.geometry.width,
            Self::Slab(slab) => slab.thickness,
        }
    }
}

/// How far a point is to the left of a line.
fn left_of(line: Line2, p: Point2) -> f64 {
    let (x, y) = line.direction_at(0.0);
    x * (p.y - line.start.y) - y * (p.x - line.start.x)
}

/// What is left of some length of a wall on one side of a line. `None` if
/// nothing is, or if the line crosses a curve twice.
fn trimmed(wall: &WallShape, span: [f64; 2], line: Line2, left: bool) -> Option<[f64; 2]> {
    let middle = wall.geometry.centerline;
    let mut stops = vec![0.0];
    stops.extend(middle.facets());
    stops.push(middle.length());
    let mut crossings = vec![];
    for pair in stops.windows(2) {
        let [a, b] = [pair[0], pair[1]].map(|s| left_of(line, middle.at(s)));
        if (a > 0.0) != (b > 0.0) {
            crossings.push(pair[0] + (pair[1] - pair[0]) * a / (a - b));
        }
    }
    let starts_there = (left_of(line, middle.at(0.0)) > 0.0) == left;
    let span = match crossings[..] {
        [] => starts_there.then_some(span)?,
        [at] => {
            // Its middle and its location line differ in length if it bends.
            let at = at * wall.geometry.length() / middle.length();
            match starts_there {
                true => [span[0], span[1].min(at)],
                false => [span[0].max(at), span[1]],
            }
        }
        _ => return None,
    };
    (span[1] - span[0] >= 1.0).then_some(span)
}

/// Everything on the left of a line, as far as some loops go, or on the right.
fn half(loops: &[Vec<Point2>], line: Line2, left: bool) -> Vec<Point2> {
    let (x, y) = line.direction_at(0.0);
    let points = || loops.iter().flatten();
    let along = points().map(|p| x * (p.x - line.start.x) + y * (p.y - line.start.y));
    let (low, high) = along.fold((0.0, 0.0), |(a, b): (f64, f64), v| (a.min(v), b.max(v)));
    let deep = points()
        .map(|p| left_of(line, *p).abs())
        .fold(0.0, f64::max)
        + 1000.0;
    let deep = if left { deep } else { -deep };
    let at =
        |u: f64, v: f64| Point2::new(line.start.x + x * u - y * v, line.start.y + y * u + x * v);
    let (low, high) = (low - 1000.0, high + 1000.0);
    vec![at(low, 0.0), at(high, 0.0), at(high, deep), at(low, deep)]
}

impl Document {
    pub(crate) fn part(&self, id: ElementId) -> Result<&Part> {
        match &self.instance(id)?.shape {
            Shape::Part(part) => Ok(part),
            _ => Err(wrong_kind(id, "part")),
        }
    }

    fn parts(&self) -> impl Iterator<Item = (ElementId, &Part)> {
        self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Part(part) => Some((id, part)),
            _ => None,
        })
    }

    pub fn has_parts(&self) -> bool {
        self.parts().next().is_some()
    }

    /// The parts that an element was taken apart into.
    pub fn parts_of(&self, host: ElementId) -> Vec<ElementId> {
        let parts = self.parts().filter(|(_, p)| p.host == host);
        parts.map(|(id, _)| id).collect()
    }

    /// What a part is part of.
    pub fn host_of_part(&self, part: ElementId) -> Result<ElementId> {
        Ok(self.part(part)?.host)
    }

    pub fn is_excluded(&self, part: ElementId) -> bool {
        self.part(part).is_ok_and(|p| p.excluded)
    }

    /// Layers with a thickness, from the exterior or the top.
    fn solid_layers(&self, host: ElementId) -> Result<Vec<&Layer>> {
        let structure = self.structure(self.type_of(host)?)?;
        let all = [structure.exterior(), structure.core(), structure.interior()];
        let layers = all.into_iter().flatten();
        Ok(layers.filter(|l| l.thickness > 0.0).collect())
    }

    /// What a part is made of.
    pub fn part_material(&self, id: ElementId) -> Result<String> {
        let part = self.part(id)?;
        let layers = self.solid_layers(part.host)?;
        let layers = layers.get(part.first..=part.last).unwrap_or_default();
        let mut names: Vec<&str> = vec![];
        for layer in layers {
            let material = layer.material.and_then(|m| self.name(m).ok());
            let name = material.unwrap_or(layer.function.name());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Ok(names.join(" + "))
    }

    /// A part out of its host as built. `None` if the host no longer has the
    /// same number of layers, or cannot be taken apart, or if there is nothing
    /// where the part was.
    pub(crate) fn part_shape(
        &self,
        id: ElementId,
        part: &Part,
        wall: Option<&WallShape>,
        slab: Option<&SlabShape>,
    ) -> Option<PartShape> {
        let layers = self.solid_layers(part.host).ok()?;
        if layers.len() != part.count {
            return None;
        }
        let whole: f64 = layers.iter().map(|l| l.thickness).sum();
        let upto = |n: usize| layers[..n].iter().map(|l| l.thickness).sum::<f64>() / whole;
        let (from, to) = (upto(part.first), upto(part.last + 1));
        let coats = [part.first, part.last].map(|i| {
            let material = self.material(layers[i].material?).ok()?;
            Some(material.coat)
        });
        let within = (part.first..=part.last).map(|i| {
            let material = layers[i].material.and_then(|m| self.material(m).ok());
            let share = (upto(i + 1) - from) / (to - from);
            (share, material.map(|m| m.coat))
        });
        let within: crate::Layers = within.collect();
        if let Some(wall) = wall {
            if wall.is_in_parts() {
                return None;
            }
            let mut span = [0.0, wall.geometry.length()];
            for (line, left) in &part.cuts {
                span = trimmed(wall, span, *line, *left)?;
            }
            let mut piece = wall.sliced([from, to], span);
            piece.coats = coats;
            piece.layers = within;
            return Some(PartShape::Wall(Box::new(piece)));
        }
        let mut slab = slab?.clone();
        for (line, left) in &part.cuts {
            let beyond = half(&slab.loops, *line, !left);
            slab.cut([&ShaftShape {
                id,
                loops: vec![beyond],
                bottom: f64::NEG_INFINITY,
                top: f64::INFINITY,
                through: None,
            }]);
            if slab.loops.is_empty() {
                return None;
            }
        }
        slab.id = id;
        slab.coats = coats;
        slab = slab.sliced([from, to]);
        slab.layers = within;
        Some(PartShape::Slab(slab))
    }

    /// Whether an element can be taken apart, and if not, why.
    fn check_divisible(&self, host: ElementId) -> Result<()> {
        if self.slab(host).is_ok() {
            return Ok(());
        }
        let shape = self.wall(host).and_then(|_| self.wall_shape(host));
        match shape.map_err(|_| wrong_kind(host, "wall, floor, ceiling or roof"))? {
            shape if shape.is_in_parts() => Err(Error::InvalidValue(
                "curtain walls and walls that lean cannot be made into parts".into(),
            )),
            _ => Ok(()),
        }
    }
}

impl BuildingModel {
    /// The parts of everything that has been taken apart, by what they are part
    /// of, as `None` if excluded. Hosts that can no longer be, or are not in
    /// this model, are left out.
    pub fn parts(
        &self,
        doc: &Document,
    ) -> BTreeMap<ElementId, Vec<(ElementId, Option<PartShape>)>> {
        let mut all = BTreeMap::<_, Vec<_>>::new();
        for (id, part) in doc.parts() {
            let (wall, slab) = (self.walls().get(&part.host), self.slabs().get(&part.host));
            let same = || doc.solid_layers(part.host).map(|l| l.len()) == Ok(part.count);
            if wall.is_none_or(|w| w.is_in_parts()) && slab.is_none() || !same() {
                continue;
            }
            let shape = (!part.excluded).then(|| doc.part_shape(id, part, wall, slab));
            all.entry(part.host)
                .or_default()
                .push((id, shape.flatten()));
        }
        all
    }

    /// Puts parts in the place of what they are part of, for showing. Notes
    /// everything that this affects.
    pub(crate) fn divide(&mut self, doc: &Document, touched: &mut BTreeSet<ElementId>) {
        for (host, parts) in self.parts(doc) {
            touched.insert(host);
            self.set_divided(host);
            for (id, shape) in parts {
                touched.insert(id);
                match shape {
                    Some(PartShape::Wall(wall)) => self.add_wall_part(id, *wall),
                    Some(PartShape::Slab(slab)) => self.add_slab_part(id, slab),
                    None => {}
                }
            }
        }
    }
}

impl WallShape {
    /// Whether it is shown as its parts instead.
    pub fn is_divided(&self) -> bool {
        self.role == Role::Divided
    }

    /// Whether it is part of a wall.
    pub fn is_part(&self) -> bool {
        self.role == Role::Part
    }
}

impl Transaction<'_> {
    /// Takes walls, floors, ceilings and roofs apart into their layers. Any
    /// that already were are taken apart afresh.
    pub fn create_parts(&mut self, hosts: &BTreeSet<ElementId>) -> Result<Vec<ElementId>> {
        let mut made = vec![];
        for &host in hosts {
            self.check_divisible(host)?;
            for old in self.parts_of(host) {
                self.write(old, None);
            }
            let count = self.solid_layers(host)?.len();
            for layer in 0..count {
                let part = Part {
                    host,
                    first: layer,
                    last: layer,
                    count,
                    cuts: vec![],
                    excluded: false,
                };
                made.push(self.add_to(Category::Parts, Shape::Part(part))?);
            }
        }
        Ok(made)
    }

    fn update_part(&mut self, id: ElementId, part: Part) -> Result<()> {
        part.check()?;
        self.update_instance(id, |i| i.shape = Shape::Part(part))
    }

    /// Divides parts along a line, which carries on past its ends. Returns the
    /// parts that were added. Those that it does not cross are left as they are.
    pub fn divide_parts(
        &mut self,
        parts: &BTreeSet<ElementId>,
        line: Line2,
    ) -> Result<Vec<ElementId>> {
        check_straight(line)?;
        let mut made = vec![];
        for &id in parts {
            let part = self.part(id)?.clone();
            let host = part.host;
            let (wall, slab) = (self.wall_shape(host).ok(), self.slab_shape(host).ok());
            let sides = [true, false].map(|left| {
                let mut side = part.clone();
                side.cuts.push((line, left));
                side
            });
            let there = |side: &Part| {
                self.part_shape(id, side, wall.as_ref(), slab.as_ref())
                    .is_some()
            };
            if !sides.iter().all(there) {
                continue;
            }
            let [one, other] = sides;
            self.update_part(id, one)?;
            made.push(self.add_to(Category::Parts, Shape::Part(other))?);
        }
        match made.is_empty() {
            true => Err(Error::InvalidValue(
                "that line does not divide any of the parts".into(),
            )),
            false => Ok(made),
        }
    }

    /// Makes one part of several that carry on from each other.
    pub fn merge_parts(&mut self, parts: &BTreeSet<ElementId>) -> Result<ElementId> {
        let refused = |reason: &str| Err(Error::InvalidValue(reason.into()));
        let all = parts.iter().map(|id| Ok((*id, self.part(*id)?.clone())));
        let mut left: Vec<(ElementId, Part)> = all.collect::<Result<_>>()?;
        if left.len() < 2 {
            return refused("select two parts or more to merge");
        }
        if left.iter().any(|(_, p)| p.host != left[0].1.host) {
            return refused("only parts of the same element can be merged");
        }
        while left.len() > 1 {
            let pairs = (0..left.len()).flat_map(|i| (i + 1..left.len()).map(move |j| (i, j)));
            let mut joined = pairs.filter_map(|(i, j)| Some((i, j, left[i].1.with(&left[j].1)?)));
            let Some((i, j, both)) = joined.next() else {
                return refused("those parts do not make up a single one");
            };
            let (gone, _) = left.remove(j);
            left[i].1 = both;
            self.write(gone, None);
        }
        let (id, part) = left.remove(0);
        self.update_part(id, part)?;
        Ok(id)
    }

    /// Leaves parts out of the building, or puts them back.
    pub fn exclude_parts(&mut self, parts: &BTreeSet<ElementId>, excluded: bool) -> Result<()> {
        for id in parts {
            let part = self.part(*id)?.clone();
            let host = part.host;
            self.update_part(*id, Part { excluded, ..part })?;
            let all = self.parts_of(host);
            if all.iter().all(|p| self.is_excluded(*p)) {
                // There would be nothing left to select to put them back.
                return Err(Error::InvalidValue(
                    "one part has to stay; to leave everything out, delete the whole element"
                        .into(),
                ));
            }
        }
        Ok(())
    }

    /// Moves the lines that parts were divided along with what they divide.
    pub(crate) fn carry_parts(
        &mut self,
        hosts: &BTreeSet<ElementId>,
        transform: &Transform,
    ) -> Result<()> {
        let parts = self
            .parts()
            .filter(|(_, p)| hosts.contains(&p.host) && !p.cuts.is_empty());
        let parts: Vec<_> = parts.map(|(id, p)| (id, p.clone())).collect();
        parts.into_iter().try_for_each(|(id, mut part)| {
            part.carry(transform);
            self.update_part(id, part)
        })
    }
}
