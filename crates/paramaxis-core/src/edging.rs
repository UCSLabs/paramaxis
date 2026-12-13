//! Boards, gutters and thickenings that run along the edges of roofs and floors.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::slab::{Boundary, flatten, is_hole, signed_area};
use crate::stair::prism;
use crate::structure::{Strip, Structural, StructuralType};
use crate::transaction::Transaction;
use crate::{Category, Color, Document, ElementId, Error, Line2, Point2, Prism, Result, SlabShape};

/// The shape of something along an edge, seen end on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum EdgeProfile {
    /// A fascia, against the edge of a roof.
    Board {
        width: f64,
        height: f64,
    },
    /// A square gutter, outside the edge, with sides so thick.
    Box {
        width: f64,
        height: f64,
        web: f64,
    },
    HalfRound {
        width: f64,
        web: f64,
    },
    /// Wider in steps towards its top, for where a wall meets a ceiling.
    Cornice {
        width: f64,
        height: f64,
    },
    /// Taken out of a wall, as deep as it is wide.
    Groove {
        width: f64,
        height: f64,
    },
    /// More of a floor under its edge, as far in as it is wide.
    Under {
        width: f64,
        height: f64,
    },
}

impl EdgeProfile {
    pub(crate) fn suits(&self, category: Category) -> bool {
        match self {
            Self::Board { .. } => matches!(category, Category::Fascias | Category::WallSweeps),
            Self::Cornice { .. } => category == Category::WallSweeps,
            Self::Groove { .. } => category == Category::WallReveals,
            Self::Box { .. } | Self::HalfRound { .. } => category == Category::Gutters,
            Self::Under { .. } => category == Category::SlabEdges,
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        let sized = |v: f64| v.is_finite() && (MIN_SIZE..=5000.0).contains(&v);
        let thin = |web: f64, of: f64| web.is_finite() && web >= 0.5 && web * 2.0 < of;
        let fits = match *self {
            Self::Board { width, height }
            | Self::Under { width, height }
            | Self::Cornice { width, height }
            | Self::Groove { width, height } => sized(width) && sized(height),
            Self::Box { width, height, web } => {
                sized(width) && sized(height) && thin(web, width.min(height))
            }
            Self::HalfRound { width, web } => sized(width) && thin(web, width / 2.0),
        };
        match fits {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "a profile needs a width and a height, and sides thinner than half of them".into(),
            )),
        }
    }

    pub(crate) fn height(&self) -> f64 {
        match *self {
            Self::Board { height, .. }
            | Self::Box { height, .. }
            | Self::Under { height, .. }
            | Self::Cornice { height, .. }
            | Self::Groove { height, .. } => height,
            Self::HalfRound { width, .. } => width / 2.0,
        }
    }

    /// Rectangles that make it up: out from the edge, and up from its top.
    pub(crate) fn strips(&self) -> Vec<Strip> {
        match *self {
            Self::Board { width, height } => vec![[0.0, width, -height, 0.0]],
            Self::Under { width, height } => vec![[-width, 0.0, -height, 0.0]],
            Self::Cornice { width, height } => {
                const STEPS: i32 = 4;
                let step = |i: i32| {
                    let [low, high] = [i, i + 1].map(|i| f64::from(i) / f64::from(STEPS));
                    [
                        0.0,
                        width * high,
                        (low - 1.0) * height,
                        (high - 1.0) * height,
                    ]
                };
                (0..STEPS).map(step).collect()
            }
            Self::Groove { .. } => vec![],
            Self::Box { width, height, web } => vec![
                [0.0, width, -height, web - height],
                [0.0, web, web - height, 0.0],
                [width - web, width, web - height, 0.0],
            ],
            Self::HalfRound { width, web } => {
                // Near enough for something so small.
                const SLICES: i32 = 8;
                let (outer, inner) = (width / 2.0, width / 2.0 - web);
                let half = |radius: f64, z: f64| (radius * radius - z * z).max(0.0).sqrt();
                let edge = |i: i32| {
                    let turn = f64::from(i) / f64::from(SLICES) * std::f64::consts::FRAC_PI_2;
                    -outer * turn.cos()
                };
                let slices = (0..SLICES).flat_map(|i| {
                    let (low, high) = (edge(i), edge(i + 1).min(0.0));
                    // As wide as it says at the top, with no gaps between slices.
                    let (out, hollow) = (half(outer, high), half(inner, low));
                    match hollow > 0.0 {
                        true => vec![
                            [outer - out, outer - hollow, low, high],
                            [outer + hollow, outer + out, low, high],
                        ],
                        false => vec![[outer - out, outer + out, low, high]],
                    }
                });
                slices.collect()
            }
        }
    }
}

/// Something that follows edges of a roof or a floor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Edging {
    pub host: ElementId,
    /// Which edges, counting through every loop of its boundary.
    pub edges: BTreeSet<usize>,
    /// How far it is above where it would be, and out from the edge.
    pub up: f64,
    pub out: f64,
}

/// A straight piece of an edge, with the outside on its right.
#[derive(Debug, Clone, Copy)]
struct Piece {
    line: Line2,
    /// Elevations of the underside of the host at its ends.
    heights: [f64; 2],
}

impl Piece {
    fn outwards(&self) -> (f64, f64) {
        let (dx, dy) = self.line.direction_at(0.0);
        (dy, -dx)
    }

    fn slope(&self) -> f64 {
        (self.heights[1] - self.heights[0]) / self.line.length()
    }
}

fn near(a: Point2, b: Point2) -> bool {
    (a.x - b.x).hypot(a.y - b.y) < 0.5
}

/// Which loop each edge of a boundary is in, counting through them all.
fn loop_of(boundary: &Boundary, edge: usize) -> Option<usize> {
    let mut before = 0;
    boundary.loops.iter().position(|l| {
        before += l.len();
        edge < before
    })
}

/// The straight pieces of some edges of a slab, each from the end of the last.
fn pieces(boundary: &Boundary, slab: &SlabShape, edges: &BTreeSet<usize>) -> Vec<Piece> {
    let flat = flatten(&boundary.loops, &boundary.bulges);
    let all = boundary.edges();
    let mut pieces = vec![];
    for edge in edges {
        let (Some(line), Some(l)) = (all.get(*edge), loop_of(boundary, *edge)) else {
            continue;
        };
        let points = line.points();
        for pair in points.windows(2) {
            let straight = Line2::new(pair[0], pair[1]);
            for piece in along_faces(straight, slab) {
                pieces.push((l, piece));
            }
        }
    }
    // With what is solid on the left, outside is on the right.
    let turned: Vec<_> = (0..flat.len())
        .map(|l| (signed_area(&flat[l]) < 0.0) != is_hole(&flat, l))
        .collect();
    let turn = |(l, p): (usize, Piece)| match turned[l] {
        false => p,
        true => Piece {
            line: Line2::new(p.line.end, p.line.start),
            heights: [p.heights[1], p.heights[0]],
        },
    };
    pieces.into_iter().map(turn).collect()
}

/// A straight edge, in as many pieces as the roof has slopes along it.
fn along_faces(edge: Line2, slab: &SlabShape) -> Vec<Piece> {
    if slab.faces.is_empty() {
        return vec![Piece {
            line: edge,
            heights: [slab.bottom; 2],
        }];
    }
    let mut found: Vec<[(f64, f64); 2]> = vec![];
    for face in &slab.faces {
        let next = face.corners.iter().cycle().skip(1);
        for ((a, low), (b, high)) in face.corners.iter().zip(next) {
            let on = |p: Point2| edge.left_of(p).abs() < 0.5;
            let (from, to) = (edge.distance_along(*a), edge.distance_along(*b));
            let mut ends = [(from, *low), (to, *high)];
            ends.sort_by(|a, b| a.0.total_cmp(&b.0));
            let inside = ends[0].0 > -0.5 && ends[1].0 < edge.length() + 0.5;
            if on(*a) && on(*b) && inside && ends[1].0 - ends[0].0 > 0.5 {
                found.push(ends);
            }
        }
    }
    found.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
    let piece = |[(from, low), (to, high)]: [(f64, f64); 2]| Piece {
        line: edge.part(from, to),
        heights: [slab.bottom + low, slab.bottom + high],
    };
    found.into_iter().map(piece).collect()
}

/// How far each step out from a corner goes, to meet the same from the piece
/// next to it.
pub(crate) fn mitre(own: (f64, f64), other: Option<(f64, f64)>) -> (f64, f64) {
    match other {
        Some(other) if own.0 * other.0 + own.1 * other.1 > -0.9 => {
            let share = 1.0 + own.0 * other.0 + own.1 * other.1;
            ((own.0 + other.0) / share, (own.1 + other.1) / share)
        }
        _ => own,
    }
}

impl Document {
    /// What runs along the edges of something.
    pub(crate) fn edging(&self, id: ElementId) -> Result<&Edging> {
        match self.structural(id) {
            Ok(Structural::Edging(edging)) => Ok(edging),
            _ => Err(wrong_kind(id, "fascia, gutter or slab edge")),
        }
    }

    /// The edges that a fascia, gutter or slab edge is along, and of what. They
    /// are counted as in [`Boundary::edges`].
    pub fn edges_followed(&self, id: ElementId) -> Result<(ElementId, &BTreeSet<usize>)> {
        self.edging(id).map(|e| (e.host, &e.edges))
    }

    /// Everything of a category along the edges of something.
    pub fn edgings_on(&self, host: ElementId, category: Category) -> Vec<ElementId> {
        let all = self.supported().filter(|(_, h)| *h == host);
        let all = all.map(|(id, _)| id);
        all.filter(|id| self.edging(*id).is_ok() && self.category(*id) == Ok(category))
            .collect()
    }

    /// The edge nearest a point, within reach of it, of the roofs or floors that
    /// stand on a level: those that suit something of a category.
    pub fn edge_near(
        &self,
        category: Category,
        level: ElementId,
        at: Point2,
        reach: f64,
    ) -> Option<(ElementId, usize)> {
        let wanted = host_of(category)?;
        let all = self.instances().map(|(id, _)| id);
        let hosts = all.filter(|id| {
            self.category(*id) == Ok(wanted)
                && self.slab(*id).is_ok()
                && self.base_level(*id) == Some(level)
        });
        let mut best: Option<(f64, (ElementId, usize))> = None;
        for host in hosts {
            for (i, edge) in self.slab_boundary(host).ok()?.edges().iter().enumerate() {
                let points = edge.points();
                let away = points.windows(2).map(|w| {
                    let line = Line2::new(w[0], w[1]);
                    let along = line.distance_along(at).clamp(0.0, line.length());
                    let on = line.at(along);
                    (on.x - at.x).hypot(on.y - at.y)
                });
                let away = away.fold(f64::INFINITY, f64::min);
                if away <= reach && best.is_none_or(|(b, _)| away < b) {
                    best = Some((away, (host, i)));
                }
            }
        }
        best.map(|(_, found)| found)
    }

    /// The edges of something that are level, as gutters have to be.
    pub fn level_edges(&self, host: ElementId) -> Result<BTreeSet<usize>> {
        let (boundary, slab) = (self.slab_boundary(host)?, self.uncut_slab(host)?);
        let level = |edge: &usize| {
            let pieces = pieces(&boundary, &slab, &[*edge].into());
            !pieces.is_empty() && pieces.iter().all(|p| p.slope().abs() < 1e-4)
        };
        Ok((0..boundary.edges().len()).filter(level).collect())
    }

    fn edging_pieces(&self, edging: &Edging) -> Result<(Vec<Piece>, f64)> {
        let (boundary, slab) = (
            self.slab_boundary(edging.host)?,
            self.uncut_slab(edging.host)?,
        );
        let pieces = pieces(&boundary, &slab, &edging.edges);
        Ok((pieces, slab.thickness))
    }

    pub(crate) fn edging_length(&self, edging: &Edging) -> Result<f64> {
        let (pieces, _) = self.edging_pieces(edging)?;
        let long = |p: &Piece| p.line.length() * p.slope().hypot(1.0);
        Ok(pieces.iter().map(long).sum())
    }

    /// What one is made of, from its profile swept along its edges.
    pub(crate) fn edging_prisms(
        &self,
        edging: &Edging,
        profile: &EdgeProfile,
        color: Color,
    ) -> Option<Vec<Prism>> {
        let (pieces, thickness) = self.edging_pieces(edging).ok()?;
        let strips = profile.strips();
        // From the top of a roof, but the underside of a floor.
        let up = match profile {
            EdgeProfile::Under { .. } => edging.up,
            _ => edging.up + thickness,
        };
        let mut prisms = vec![];
        for piece in &pieces {
            let Line2 { start, end, .. } = piece.line;
            let own = piece.outwards();
            let before = pieces.iter().find(|p| near(p.line.end, start));
            let after = pieces.iter().find(|p| near(p.line.start, end));
            let first = mitre(own, before.map(Piece::outwards));
            let last = mitre(own, after.map(Piece::outwards));
            let place = |p: Point2, by: (f64, f64), out: f64| {
                let out = out + edging.out;
                Point2::new(p.x + by.0 * out, p.y + by.1 * out)
            };
            let (slope, (dx, dy)) = (piece.slope(), piece.line.direction_at(0.0));
            for [inner, outer, low, high] in &strips {
                let outline = vec![
                    place(start, first, *outer),
                    place(end, last, *outer),
                    place(end, last, *inner),
                    place(start, first, *inner),
                ];
                // Nothing is left of a piece shorter than its corners take up.
                let long = |a: Point2, b: Point2| (b.x - a.x) * dx + (b.y - a.y) * dy > 0.1;
                if !long(outline[0], outline[1]) || !long(outline[3], outline[2]) {
                    continue;
                }
                let along = (outline[0].x - start.x) * dx + (outline[0].y - start.y) * dy;
                let z = piece.heights[0] + up + slope * along;
                prisms.push(Prism {
                    tilt: (dx * slope, dy * slope),
                    ..prism(outline, z + low, z + high, color)
                });
            }
        }
        (!prisms.is_empty()).then_some(prisms)
    }
}

/// What something of a category runs along the edges of.
fn host_of(category: Category) -> Option<Category> {
    match category {
        Category::Fascias | Category::Gutters => Some(Category::Roofs),
        Category::SlabEdges => Some(Category::Floors),
        _ => None,
    }
}

impl Transaction<'_> {
    /// Runs a fascia, gutter or slab edge along edges of a roof or a floor,
    /// which it follows from then on. A gutter goes outside any fascia there.
    pub fn create_edging(
        &mut self,
        type_id: ElementId,
        host: ElementId,
        edges: &BTreeSet<usize>,
    ) -> Result<ElementId> {
        let category = self.category(type_id)?;
        if host_of(category) != Some(self.category(host)?) {
            return Err(Error::InvalidValue(
                "fascias and gutters go along roofs, and slab edges along floors".into(),
            ));
        }
        self.check_edges(host, category, None, edges)?;
        let behind = self.edgings_on(host, Category::Fascias).into_iter();
        let behind = behind.filter(|_| category == Category::Gutters);
        let out = behind.filter_map(|id| {
            let fascia = self.edging(id).ok()?;
            let kind = self.structural_type(self.type_of(id).ok()?)?;
            match kind {
                StructuralType::Edge {
                    profile: EdgeProfile::Board { width, .. },
                    ..
                } if !fascia.edges.is_disjoint(edges) => Some(fascia.out + width),
                _ => None,
            }
        });
        let edging = Edging {
            host,
            edges: edges.clone(),
            up: 0.0,
            out: out.fold(0.0, f64::max),
        };
        self.add_structural(type_id, category, Structural::Edging(edging))
    }

    /// Has one follow other edges of what it is on.
    pub fn set_edges_followed(&mut self, id: ElementId, edges: &BTreeSet<usize>) -> Result<()> {
        let mut edging = self.edging(id)?.clone();
        self.check_edges(edging.host, self.category(id)?, Some(id), edges)?;
        edging.edges = edges.clone();
        self.set_structural(id, Structural::Edging(edging))
    }

    fn check_edges(
        &self,
        host: ElementId,
        category: Category,
        own: Option<ElementId>,
        edges: &BTreeSet<usize>,
    ) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        let count = self.slab_boundary(host)?.edges().len();
        if edges.is_empty() || edges.iter().any(|e| *e >= count) {
            return invalid("it has to run along an edge that is there");
        }
        if category == Category::Gutters && !edges.is_subset(&self.level_edges(host)?) {
            return invalid("gutters only run along level edges, not up a gable");
        }
        let mut others = self.edgings_on(host, category).into_iter();
        let taken = |id: ElementId| {
            own != Some(id) && self.edging(id).is_ok_and(|e| !e.edges.is_disjoint(edges))
        };
        match others.any(taken) {
            true => Err(Error::InUse("an edge, which has one already,".into())),
            false => Ok(()),
        }
    }

    /// Keeps what runs along the edges of something on the same ones, as its
    /// boundary is about to change.
    pub(crate) fn follow_edges(&mut self, host: ElementId, to: &Boundary) -> Result<()> {
        let all = self.supported().filter(|(_, h)| *h == host);
        let all: Vec<_> = all
            .filter_map(|(id, _)| Some((id, self.edging(id).ok()?.clone())))
            .collect();
        if all.is_empty() {
            return Ok(());
        }
        let (old, new) = (self.slab_boundary(host)?.edges(), to.edges());
        let same = |a: &Line2, b: &Line2| {
            let (length, other) = (a.length(), b.length());
            let ends = [a.distance_along(b.start), a.distance_along(b.end)];
            let (low, high) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
            let straight = a.bulge == 0.0 && b.bulge == 0.0;
            let on = |p: Point2| a.left_of(p).abs() < 1.0;
            let whole = near(a.start, b.start) && near(a.end, b.end);
            whole
                || straight
                    && on(b.start)
                    && on(b.end)
                    && high.min(length) - low.max(0.0) > length.min(other) / 2.0
        };
        let mut moved: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for (i, a) in old.iter().enumerate() {
            let on = new.iter().enumerate().filter(|(_, b)| same(a, b));
            moved.insert(i, on.map(|(j, _)| j).collect());
        }
        let found: BTreeSet<usize> = moved.values().flatten().copied().collect();
        for (id, mut edging) in all {
            let mut edges = BTreeSet::new();
            for edge in &edging.edges {
                match moved.get(edge) {
                    Some(to) if !to.is_empty() => edges.extend(to),
                    // It was moved sideways, if nothing else has its place.
                    Some(_) if old.len() == new.len() && !found.contains(edge) => {
                        edges.insert(*edge);
                    }
                    _ => {}
                }
            }
            if edges.is_empty() {
                self.delete(id)?;
            } else if edges != edging.edges {
                edging.edges = edges;
                self.set_structural(id, Structural::Edging(edging))?;
            }
        }
        Ok(())
    }
}
