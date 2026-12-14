//! How the layers of a wall go on into another that it ends on. What is
//! stronger goes through the finishes of the other as far as something as
//! strong as itself, as blockwork does through plaster to more blockwork.

use std::collections::{BTreeMap, BTreeSet};

use paramaxis_core::{
    Coat, Document, ElementId, Layer, LayerFunction, Line2, Point2, WallShape, WallStructure,
};

use crate::{LayerShape, PlanWall};

const NEAR: f64 = 1e-6;

fn layers(structure: &WallStructure) -> Vec<&Layer> {
    let all = structure.exterior().iter().chain(structure.core());
    let all = all.chain(structure.interior());
    all.filter(|l| l.thickness > 0.0).collect()
}

/// The lower goes through the higher.
fn rank(layer: &Layer) -> u8 {
    match layer.function {
        LayerFunction::Structure => 0,
        LayerFunction::Substrate => 1,
        LayerFunction::ThermalAir => 2,
        LayerFunction::Finish | LayerFunction::Membrane => 3,
    }
}

/// How deep a layer goes into others, the nearest first. It does not bridge a
/// cavity or insulation to get to what is behind.
fn depth(own: &Layer, others: &[&Layer]) -> f64 {
    let mut deep = 0.0;
    for other in others {
        if rank(other) <= rank(own) {
            return deep;
        }
        if other.function == LayerFunction::ThermalAir {
            return 0.0;
        }
        deep += other.thickness;
    }
    // Nothing there is as strong, so there is nothing to reach.
    0.0
}

/// One layer of a wall where it goes on into another.
struct Band {
    /// How far across its wall it is from and to.
    share: [f64; 2],
    deep: f64,
    material: Option<ElementId>,
    coat: Option<Coat>,
}

/// Where a wall ends on the side of another.
struct LayerJoin {
    guest: ElementId,
    /// The end of the guest, on the face of the host, from its exterior.
    end: [Point2; 2],
    /// How far to go for each millimetre into the host.
    into: (f64, f64),
    bands: Vec<Band>,
    /// Whether it ends on the interior of the host.
    from_interior: bool,
    host_width: f64,
    /// The layers of the host from where the guest comes.
    met: Vec<(f64, Option<ElementId>)>,
}

impl LayerJoin {
    fn new(
        doc: &Document,
        (id, guest, i): (ElementId, &WallShape, usize),
        (host_id, host): (ElementId, &WallShape),
    ) -> Option<Self> {
        let plain = |w: &WallShape| w.slant == 0.0 && !w.geometry.location_line.is_arc();
        if !plain(guest) || !plain(host) {
            return None;
        }
        let end = guest.end_corners()[i];
        let g = &host.geometry;
        let middle = Point2::new((end[0].x + end[1].x) / 2.0, (end[0].y + end[1].y) / 2.0);
        let off = |face: Line2| face.left_of(middle).abs();
        let from_interior = off(g.interior_face) < off(g.exterior_face);
        let (near, far) = match from_interior {
            true => (g.interior_face.start, g.exterior_face.start),
            false => (g.exterior_face.start, g.interior_face.start),
        };
        let inwards = ((far.x - near.x) / g.width, (far.y - near.y) / g.width);
        let line = guest.geometry.location_line;
        let (x, y) = line.direction_at(0.0);
        let (x, y) = if i == 0 { (-x, -y) } else { (x, y) };
        let straight = x * inwards.0 + y * inwards.1;
        if straight < 0.1 {
            return None;
        }
        let of = |id| doc.structure(doc.type_of(id).ok()?).ok();
        let (own, theirs) = (of(id)?, of(host_id)?);
        let mut theirs = layers(theirs);
        if from_interior {
            theirs.reverse();
        }
        let coat = |m: Option<ElementId>| Some(doc.material(m?).ok()?.coat);
        let width = own.width();
        let mut so_far = 0.0;
        let bands: Vec<_> = layers(own)
            .into_iter()
            .map(|layer| {
                let from = so_far;
                so_far += layer.thickness;
                Band {
                    share: [from / width, so_far / width],
                    deep: depth(layer, &theirs),
                    material: layer.material,
                    coat: coat(layer.material),
                }
            })
            .collect();
        if bands.iter().all(|b| b.deep <= 0.0) {
            return None;
        }
        Some(Self {
            guest: id,
            end,
            into: (x / straight, y / straight),
            bands,
            from_interior,
            host_width: g.width,
            met: theirs.iter().map(|l| (l.thickness, l.material)).collect(),
        })
    }

    /// A place across the guest, so deep in the host.
    fn at(&self, share: f64, deep: f64) -> Point2 {
        let [a, b] = self.end;
        Point2::new(
            a.x + (b.x - a.x) * share + self.into.0 * deep,
            a.y + (b.y - a.y) * share + self.into.1 * deep,
        )
    }

    /// Where the guest takes the place of what is between two depths.
    fn taken(&self, upto: f64) -> Vec<[f64; 2]> {
        let mut taken: Vec<[f64; 2]> = vec![];
        for band in self.bands.iter().filter(|b| b.deep >= upto - NEAR) {
            match taken.last_mut() {
                Some(last) if band.share[0] - last[1] < NEAR => last[1] = band.share[1],
                _ => taken.push(band.share),
            }
        }
        taken
    }

    /// Where nothing parts the guest from the host at one of its joints.
    fn open_at(&self, joint: f64) -> Vec<[f64; 2]> {
        let mut before = 0.0;
        let beyond = self.met.iter().find(|(thickness, _)| {
            let is_next = before >= joint - NEAR;
            before += thickness;
            is_next
        });
        let beyond = beyond.and_then(|(_, material)| *material);
        let open = self.bands.iter().filter(|b| {
            b.deep > joint + NEAR
                || (b.deep - joint).abs() <= NEAR && beyond.is_some() && b.material == beyond
        });
        open.map(|b| b.share).collect()
    }

    /// What is left of a line between two layers of the host.
    fn mend_line(&self, line: Line2) -> Vec<Line2> {
        let length = line.length();
        let (x, y) = line.direction_at(0.0);
        let off = |p: Point2| (p.x - line.start.x) * y - (p.y - line.start.y) * x;
        // How deep in the host it is, measured the way that the guest goes.
        let joint = -off(self.end[0]) / (self.into.0 * y - self.into.1 * x);
        if !(joint > NEAR && joint < self.host_width) {
            return vec![line];
        }
        let gaps = self.open_at(joint).into_iter().map(|share| {
            let [a, b] = share.map(|s| {
                let p = self.at(s, joint);
                (p.x - line.start.x) * x + (p.y - line.start.y) * y
            });
            [a.min(b), a.max(b)]
        });
        let mut gaps: Vec<_> = gaps.filter(|[a, b]| *b > 0.0 && *a < length).collect();
        gaps.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (mut left, mut from) = (vec![], 0.0);
        for [a, b] in gaps.into_iter().chain([[length, length]]) {
            if a > from + NEAR {
                left.push(line.part(from, a));
            }
            from = f64::max(from, b);
        }
        left
    }

    /// The lines between the layers of the guest, as far as they go on.
    fn own_lines(&self) -> Vec<(ElementId, Line2)> {
        let deep = || self.bands.iter().map(|b| b.deep);
        let before = std::iter::once(0.0).chain(deep());
        let after = deep().chain([0.0]);
        let shares = std::iter::once(0.0).chain(self.bands.iter().map(|b| b.share[1]));
        let all = before.zip(after).zip(shares);
        let all = all.map(|((a, b), share)| (f64::max(a, b), share));
        all.filter(|(deep, _)| *deep > 0.0)
            .map(|(deep, share)| {
                let line = Line2::new(self.at(share, 0.0), self.at(share, deep));
                (self.guest, line)
            })
            .collect()
    }

    /// What is left of one layer of the host, between two shares of the way
    /// across it.
    fn mend_layer(&self, [from, to]: [f64; 2], outlines: &mut Vec<Vec<Point2>>) {
        let deep = match self.from_interior {
            true => (1.0 - from) * self.host_width,
            false => to * self.host_width,
        };
        for [a, b] in self.taken(deep) {
            let parts = outlines.iter().flat_map(|outline| {
                let one = beside(outline, self.at(a, 0.0), self.into, self.at(b, 0.0));
                let other = beside(outline, self.at(b, 0.0), self.into, self.at(a, 0.0));
                [one, other]
            });
            *outlines = parts.filter(|o| o.len() > 2).collect();
        }
    }

    fn own_layers(&self) -> impl Iterator<Item = LayerShape> {
        let deep = self.bands.iter().filter(|b| b.deep > 0.0);
        deep.filter_map(|band| {
            let [a, b] = band.share;
            let corners = [(a, 0.0), (b, 0.0), (b, band.deep), (a, band.deep)];
            Some(LayerShape {
                id: self.guest,
                outlines: vec![corners.map(|(s, d)| self.at(s, d)).to_vec()],
                coat: band.coat?,
            })
        })
    }
}

/// As much of an outline as is on the other side of a line from a place.
pub(crate) fn beside(
    outline: &[Point2],
    on: Point2,
    along: (f64, f64),
    not: Point2,
) -> Vec<Point2> {
    let side = |p: Point2| (p.x - on.x) * along.1 - (p.y - on.y) * along.0;
    let sign = -side(not).signum();
    let next = outline.iter().cycle().skip(1);
    let mut left = vec![];
    for (a, b) in outline.iter().zip(next) {
        let (da, db) = (side(*a) * sign, side(*b) * sign);
        if da >= 0.0 {
            left.push(*a);
        }
        if da * db < 0.0 {
            let t = da / (da - db);
            left.push(Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
        }
    }
    left
}

/// Where the walls that a plan cuts through end on each other, by the wall that
/// they end on.
pub(crate) struct LayerJoins(BTreeMap<ElementId, Vec<LayerJoin>>);

impl LayerJoins {
    pub(crate) fn new(
        doc: &Document,
        shapes: &BTreeMap<ElementId, WallShape>,
        walls: &[PlanWall],
    ) -> Self {
        let cut = || walls.iter().filter(|w| w.is_cut && !w.is_curtain);
        let known: BTreeSet<_> = cut().map(|w| w.id).collect();
        let mut all = BTreeMap::<_, Vec<_>>::new();
        for id in cut().map(|w| w.id) {
            let Some(guest) = shapes.get(&id) else {
                continue;
            };
            for (i, host) in guest.ends_on().into_iter().enumerate() {
                let host = host.filter(|h| known.contains(h));
                let of = host.and_then(|h| Some((h, shapes.get(&h)?)));
                let join = of.and_then(|of| LayerJoin::new(doc, (id, guest, i), of));
                if let (Some(host), Some(join)) = (host, join) {
                    all.entry(host).or_default().push(join);
                }
            }
        }
        Self(all)
    }

    fn on(&self, host: ElementId) -> &[LayerJoin] {
        self.0.get(&host).map_or(&[], Vec::as_slice)
    }

    /// Takes what goes through them out of the lines between the layers of
    /// walls, and adds those of what does.
    pub(crate) fn mend_lines(&self, lines: Vec<(ElementId, Line2)>) -> Vec<(ElementId, Line2)> {
        let lines = lines.into_iter().flat_map(|(id, line)| {
            let mut left = vec![line];
            for join in self.on(id) {
                left = left.into_iter().flat_map(|l| join.mend_line(l)).collect();
            }
            left.into_iter().map(move |l| (id, l))
        });
        let own = self.0.values().flatten().flat_map(LayerJoin::own_lines);
        lines.chain(own).collect()
    }

    /// What is left of a layer of a wall, between two shares of the way across
    /// it.
    pub(crate) fn mend_layer(
        &self,
        wall: ElementId,
        share: [f64; 2],
        mut outlines: Vec<Vec<Point2>>,
    ) -> Vec<Vec<Point2>> {
        for join in self.on(wall) {
            join.mend_layer(share, &mut outlines);
        }
        outlines
    }

    /// The layers that go on into other walls, as far as they do.
    pub(crate) fn own_layers(&self) -> impl Iterator<Item = LayerShape> {
        self.0.values().flatten().flat_map(LayerJoin::own_layers)
    }
}

#[cfg(test)]
mod tests {
    use paramaxis_core::{
        BuildingModel, Category, Transaction, WallExtent, WallPlacement, starter,
    };

    use super::*;

    const CUT: f64 = 1200.0;

    fn area(outlines: &[Vec<Point2>]) -> f64 {
        let one = |outline: &Vec<Point2>| {
            let next = outline.iter().cycle().skip(1);
            let twice = outline.iter().zip(next);
            let twice: f64 = twice.map(|(a, b)| a.x * b.y - b.x * a.y).sum();
            twice.abs() / 2.0
        };
        outlines.iter().map(one).sum()
    }

    /// Blockwork plastered on both sides that ends on an outer wall of brick,
    /// cavity, block and plaster, from within at some lean, and more brick that
    /// comes to it from outside.
    struct Meeting {
        doc: Document,
        outer: ElementId,
        inner: ElementId,
        garden: ElementId,
    }

    fn meeting(by: f64) -> Meeting {
        let mut doc = starter::empty().unwrap();
        let ids = doc.transact("Walls", |t| {
            let l1 = t.levels()[0];
            t.add_usual_materials()?;
            let named = |t: &Transaction<'_>, name: &str| {
                t.materials()
                    .into_iter()
                    .find(|m| t.name(*m) == Ok(name))
                    .unwrap()
            };
            let [block, plaster, brick] =
                ["Concrete Block", "Plaster", "Facing Brick"].map(|n| named(t, n));
            let layer = |function, thickness, material: Option<ElementId>| Layer {
                material,
                ..Layer::new(function, thickness)
            };
            use LayerFunction as F;
            let usual = t.default_wall_type();
            let kind = |t: &mut Transaction<'_>, name: &str, structure| {
                let kind = t.duplicate_type(usual, name)?;
                t.set_structure(kind, structure)?;
                paramaxis_core::Result::Ok(kind)
            };
            let cavity = WallStructure::new(
                vec![
                    layer(F::Finish, 100.0, Some(brick)),
                    layer(F::ThermalAir, 50.0, None),
                ],
                vec![layer(F::Structure, 140.0, Some(block))],
                vec![layer(F::Finish, 10.0, Some(plaster))],
            )?;
            let plastered = WallStructure::new(
                vec![layer(F::Finish, 10.0, Some(plaster))],
                vec![layer(F::Structure, 100.0, Some(block))],
                vec![layer(F::Finish, 10.0, Some(plaster))],
            )?;
            let cavity = kind(t, "Cavity", cavity)?;
            let plastered = kind(t, "Plastered", plastered)?;
            let solid = kind(t, "Garden", WallStructure::single(200.0)?)?;
            let p = Point2::new;
            let mut wall = |kind, a, b| {
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(kind, l1, Line2::new(a, b), up))
            };
            // Drawn so that its outside is up the page.
            let outer = wall(cavity, p(0.0, 0.0), p(8000.0, 0.0))?;
            let inner = wall(plastered, p(4000.0, 0.0), p(4000.0 + by, -3000.0))?;
            let garden = wall(solid, p(2000.0, 0.0), p(2000.0, 3000.0))?;
            Ok([outer, inner, garden])
        });
        let [outer, inner, garden] = ids.unwrap();
        Meeting {
            doc,
            outer,
            inner,
            garden,
        }
    }

    #[test]
    fn blockwork_goes_through_plaster_to_blockwork() {
        for by in [0.0, 1500.0, -1500.0] {
            let Meeting {
                doc,
                outer,
                inner,
                garden,
            } = meeting(by);
            let model = BuildingModel::new(&doc);
            assert_eq!(doc.category(outer), Ok(Category::Walls));
            let level = doc.levels()[0];
            let walls = crate::walls_on(&doc, model.walls(), level, CUT).unwrap();
            assert_eq!(model.walls()[&inner].ends_on()[0], Some(outer));

            let shapes = crate::layer_shapes_on(&doc, model.walls(), &walls, level, CUT);
            let of = |id| shapes.iter().filter(move |s| s.id == id);
            // The plaster of the outer wall is in two, with the block between.
            let plaster = of(outer).next_back().unwrap();
            assert_eq!(plaster.outlines.len(), 2, "{by}");
            let wide = 100.0 * f64::hypot(1.0, by / 3000.0);
            assert!(
                (area(&plaster.outlines) - (8000.0 - wide) * 10.0).abs() < 1.0,
                "{by}"
            );
            // That is one more shape of the inner wall, as thick as the plaster.
            assert_eq!(of(inner).count(), 4);
            let more = of(inner).next_back().unwrap();
            assert!((area(&more.outlines) - wide * 10.0).abs() < 1.0, "{by}");
            // A wall from outside stops at the brick, as there is a cavity behind.
            assert!(of(garden).count() <= 1);
            assert_eq!(of(outer).next().unwrap().outlines.len(), 1);

            let lines = crate::layers_on(&doc, model.walls(), &walls, level, CUT);
            let of = |id| lines.iter().filter(move |(wall, _)| *wall == id);
            // Brick and cavity are one line each, and nothing parts the blocks.
            let long: Vec<_> = of(outer).map(|(_, l)| l.length()).collect();
            assert_eq!(long.len(), 4, "{by} {long:?}");
            let total: f64 = long.iter().sum();
            assert!((total - (3.0 * 8000.0 - wide)).abs() < 1.0, "{total}");
            // Its own joints go on through the plaster.
            assert_eq!(of(inner).count(), 4);
        }
    }
}
