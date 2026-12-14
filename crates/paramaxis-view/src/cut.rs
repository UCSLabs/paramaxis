//! Scenes cut down to what is in a section box, with the cut faces filled in.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use glam::{DVec2, DVec3, Vec3};
use paramaxis_core::{
    Coat, Color, DetailLevel, ElementId, Graphics, Hatch, PartShape, SectionBox, Texture,
};

use crate::Scene;
use crate::hatching::VIEWS;
use crate::scene::{Chunk, Element, MM_PER_M, Material, Vertex, painted_end, painted_face};

/// What is this close to the side of the box is not in it, in metres. So a
/// face that lies on the side is made again from what is cut there, or else
/// belongs to something outside.
const EDGE: f32 = 1e-4;
/// Places that are no further apart than this are the same.
const SAME: f64 = 2e-4;
/// The colour of what is cut through.
const CUT: Coat = Coat {
    color: Color {
        r: 148,
        g: 151,
        b: 158,
    },
    texture: Texture::Plain,
    hatch: Hatch::None,
    face: Hatch::None,
};

/// One side of the box. Inwards is where `normal · p` is more than `from`.
pub(crate) struct Side {
    normal: Vec3,
    from: f32,
    /// Two directions along it, the first of which is level.
    along: [Vec3; 2],
}

impl Side {
    pub(crate) fn all(of: &SectionBox, origin: DVec3) -> [Self; 6] {
        let axes = of.axes().map(DVec3::from_array);
        std::array::from_fn(|i| {
            let (axis, is_high) = (i / 2, i % 2 == 1);
            let (at, way) = match is_high {
                true => (of.high[axis], -1.0),
                false => (of.low[axis], 1.0),
            };
            let from = at / MM_PER_M - axes[axis].dot(origin);
            let along = match axis {
                0 => [axes[1], axes[2]],
                1 => [axes[0], axes[2]],
                _ => [axes[0], axes[1]],
            };
            Self {
                normal: (axes[axis] * way).as_vec3(),
                from: (from * way) as f32,
                along: along.map(|v| v.as_vec3()),
            }
        })
    }

    /// How far in from it something is.
    fn inwards(&self, p: Vec3) -> f32 {
        self.normal.dot(p) - self.from
    }

    fn flat(&self, p: Vec3) -> DVec2 {
        let [a, b] = self.along.map(|v| f64::from(v.dot(p)));
        DVec2::new(a, b)
    }

    fn place(&self, p: DVec2) -> Vec3 {
        let p = p.as_vec2();
        self.along[0] * p.x + self.along[1] * p.y + self.normal * self.from
    }

    /// The least and most that anything in an upright box is inwards.
    fn reach(&self, low: Vec3, high: Vec3) -> (f32, f32) {
        let middle = self.inwards((low + high) / 2.0);
        let half = self.normal.abs().dot((high - low) / 2.0);
        (middle - half, middle + half)
    }
}

/// Where the side of the box passes between two places, the first of them inside.
fn crossing(side: &Side, a: Vec3, b: Vec3) -> Vec3 {
    let (p, q) = (side.inwards(a), side.inwards(b));
    a.lerp(b, (p / (p - q)).clamp(0.0, 1.0))
}

#[derive(Clone, Copy)]
struct Triangle {
    corners: [Vec3; 3],
    normal: Vec3,
    material: u32,
    skip: u32,
    /// Whether it fills in what was cut through.
    is_cut: bool,
}

#[derive(Clone, Copy)]
struct Line {
    ends: [Vec3; 2],
    skip: u32,
    /// How it is drawn, if not as usual.
    paint: Option<Graphics>,
}

/// Part of the outline of what is cut, with which way is out of it.
#[derive(Debug, Clone, Copy)]
struct Segment {
    ends: [DVec2; 2],
    out: DVec2,
}

impl Segment {
    /// How high it is, some way across.
    fn at(&self, x: f64) -> f64 {
        let [a, b] = self.ends;
        let part = ((x - a.x) / (b.x - a.x)).clamp(0.0, 1.0);
        a.y + (b.y - a.y) * part
    }
}

/// What a cut face is made of.
#[derive(Debug, Default)]
struct Filled {
    /// Each with its corners in turn.
    pieces: Vec<[DVec2; 4]>,
    edges: Vec<[DVec2; 2]>,
}

/// Fills in an outline. It is swept from one end to the other, so that it
/// need not be in order, and parts of it can overlap or only just meet.
fn fill(segments: &[Segment]) -> Filled {
    let mut filled = Filled::default();
    let mut places: Vec<f64> = segments
        .iter()
        .flat_map(|s| s.ends.map(|p| p.x))
        .chain(crossings(segments))
        .collect();
    places.sort_by(f64::total_cmp);
    places.dedup_by(|b, a| *b - *a < SAME);
    let nearest = |x: f64| {
        let after = places.partition_point(|p| *p <= x + SAME / 2.0);
        let before = after.saturating_sub(1);
        match places.get(after) {
            Some(next) if next - x < (x - places[before]).abs() => after,
            _ => before,
        }
    };
    let spans: Vec<_> = segments
        .iter()
        .map(|s| {
            let [a, b] = s.ends.map(|p| nearest(p.x));
            (a.min(b), a.max(b))
        })
        .collect();
    // For each one that is an edge, where that starts and ends so far.
    let mut open: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    let mut before: Vec<[f64; 2]> = vec![];
    let edge = |i: usize, (from, to): (usize, usize)| {
        [from, to].map(|k| DVec2::new(places[k], segments[i].at(places[k])))
    };
    for k in 0..places.len() {
        let mut runs: Vec<[usize; 2]> = vec![];
        if let Some(next) = places.get(k + 1) {
            let middle = (places[k] + next) / 2.0;
            let here = spans.iter().enumerate();
            let here = here.filter(|(_, (a, b))| *a <= k && k < *b);
            let mut here: Vec<_> = here.map(|(i, _)| (segments[i].at(middle), i)).collect();
            here.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut depth, mut from) = (0, None);
            for (at, i) in here {
                let was = depth;
                depth += if segments[i].out.y < 0.0 { 1 } else { -1 };
                if was == 0 {
                    from = Some((at, i));
                } else if depth == 0
                    && let Some((low, first)) = from.take()
                    && at - low > SAME / 2.0
                {
                    // What only just meets what came before is the same thing.
                    let met = runs.last_mut();
                    let met = met.filter(|r| low - segments[r[1]].at(middle) < SAME);
                    match met {
                        Some(last) => last[1] = i,
                        None => runs.push([first, i]),
                    }
                }
            }
            for run in &runs {
                let ends = [places[k], *next];
                let [a, b] = run.map(|i| ends.map(|x| DVec2::new(x, segments[i].at(x))));
                filled.pieces.push([a[0], a[1], b[1], b[0]]);
                for i in *run {
                    let held = open.entry(i).or_insert((k, k));
                    if held.1 != k {
                        filled.edges.push(edge(i, *held));
                        held.0 = k;
                    }
                    held.1 = k + 1;
                }
            }
        }
        let heights = |x: f64| runs.iter().map(move |r| r.map(|i| segments[i].at(x)));
        let after: Vec<_> = heights(places[k]).collect();
        let ends = differing(&before, &after).into_iter();
        filled
            .edges
            .extend(ends.map(|y| y.map(|y| DVec2::new(places[k], y))));
        before = places
            .get(k + 1)
            .map_or(vec![], |next| heights(*next).collect());
    }
    let rest = open.into_iter().map(|(i, held)| edge(i, held));
    filled.edges.extend(rest);
    filled
}

/// How far across segments pass through each other.
fn crossings(segments: &[Segment]) -> Vec<f64> {
    // Only things with many parts in one place have any, and not so many parts.
    if segments.len() > 400 {
        return vec![];
    }
    let mut found = vec![];
    for (i, s) in segments.iter().enumerate() {
        let [a, b] = s.ends;
        for t in &segments[i + 1..] {
            let [c, d] = t.ends;
            let (ab, cd) = (b - a, d - c);
            let slant = ab.perp_dot(cd);
            if slant.abs() < 1e-12 {
                continue;
            }
            let (p, q) = ((c - a).perp_dot(cd) / slant, (c - a).perp_dot(ab) / slant);
            if (0.0..=1.0).contains(&p) && (0.0..=1.0).contains(&q) {
                found.push(a.x + ab.x * p);
            }
        }
    }
    found
}

/// The parts that are in one set of ranges and not the other.
fn differing(a: &[[f64; 2]], b: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut stops: Vec<f64> = a.iter().chain(b).flatten().copied().collect();
    stops.sort_by(f64::total_cmp);
    let within = |all: &[[f64; 2]], y: f64| all.iter().any(|[low, high]| *low < y && y < *high);
    let mut found: Vec<[f64; 2]> = vec![];
    for (low, high) in stops.iter().zip(stops.iter().skip(1)) {
        let middle = (low + high) / 2.0;
        if high - low < SAME || within(a, middle) == within(b, middle) {
            continue;
        }
        match found.last_mut().filter(|last| last[1] == *low) {
            Some(last) => last[1] = *high,
            None => found.push([*low, *high]),
        }
    }
    found
}

/// Cuts away what is outside one side, and fills in where it was joined on.
fn trim(side: &Side, triangles: Vec<Triangle>, lines: &mut Vec<Line>) -> Vec<Triangle> {
    let mut kept = Vec::with_capacity(triangles.len());
    // What some views leave out cannot be filled in as one with the rest.
    let mut outlines: BTreeMap<u32, Vec<Segment>> = BTreeMap::new();
    for triangle in triangles {
        let corners = triangle.corners;
        let inside = corners.map(|p| side.inwards(p) > EDGE);
        if inside == [true; 3] {
            kept.push(triangle);
            continue;
        }
        if inside == [false; 3] {
            continue;
        }
        let (mut rim, mut cut) = (vec![], vec![]);
        for i in 0..3 {
            let (a, b) = (i, (i + 1) % 3);
            if inside[a] {
                rim.push(corners[a]);
            }
            if inside[a] != inside[b] {
                // Always from the inside, so that neighbours agree.
                let (from, to) = if inside[a] { (a, b) } else { (b, a) };
                let at = crossing(side, corners[from], corners[to]);
                rim.push(at);
                cut.push(at);
            }
        }
        for i in 1..rim.len() - 1 {
            let corners = [rim[0], rim[i], rim[i + 1]];
            kept.push(Triangle {
                corners,
                ..triangle
            });
        }
        let ends = [cut[0], cut[1]].map(|p| side.flat(p));
        let across = (ends[1] - ends[0]).perp();
        let normal = match triangle.normal == Vec3::ZERO {
            true => (corners[1] - corners[0]).cross(corners[2] - corners[0]),
            false => triangle.normal,
        };
        let out = match across.dot(side.flat(normal)) < 0.0 {
            true => -across,
            false => across,
        };
        let outline = outlines.entry(triangle.skip & VIEWS).or_default();
        outline.push(Segment { ends, out });
    }
    for (skip, outline) in outlines {
        let filled = fill(&outline);
        for piece in filled.pieces {
            let [a, b, c, d] = piece.map(|p| side.place(p));
            let triangle = |corners| Triangle {
                corners,
                normal: -side.normal,
                material: Material::Coat(CUT).code(),
                skip,
                is_cut: true,
            };
            kept.extend([triangle([a, b, c]), triangle([a, c, d])]);
        }
        lines.extend(filled.edges.into_iter().map(|ends| Line {
            paint: None,
            ends: ends.map(|p| side.place(p)),
            skip,
        }));
    }
    kept
}

/// The part of a line that is in the box.
pub(crate) fn shorten(sides: &[Side], [mut a, mut b]: [Vec3; 2]) -> Option<[Vec3; 2]> {
    for side in sides {
        match [a, b].map(|p| side.inwards(p) > EDGE) {
            [true, true] => {}
            [true, false] => b = crossing(side, a, b),
            [false, true] => a = crossing(side, b, a),
            [false, false] => return None,
        }
    }
    Some([a, b])
}

fn shorten_all(side: &Side, lines: &mut Vec<Line>) {
    lines.retain_mut(|line| {
        let part = shorten(std::slice::from_ref(side), line.ends);
        line.ends = part.unwrap_or(line.ends);
        part.is_some()
    });
}

impl Chunk {
    /// What the cut faces of an element are made of, with the lines between.
    fn cut_layers(
        &self,
        id: ElementId,
        of: &PartShape,
        sides: &[&Side],
    ) -> (Vec<Triangle>, Vec<Line>) {
        let mut faces = vec![];
        let mut lines: Vec<Line> = vec![];
        let mut add = |fill: &dyn Fn(&mut Self), coat: Option<Coat>| {
            let mut layer = Self {
                origin: self.origin,
                ..Self::default()
            };
            fill(&mut layer);
            let mut triangles = layer.loose(0..layer.triangles.len());
            let mut edges: Vec<Line> = vec![];
            for side in sides {
                let mut fresh = vec![];
                triangles = trim(side, triangles, &mut fresh);
                shorten_all(side, &mut edges);
                edges.extend(fresh);
            }
            let coat = coat.map_or(CUT, |c| Coat {
                texture: Texture::Plain,
                ..c
            });
            let cut = triangles.into_iter().filter(|t| t.is_cut);
            faces.extend(cut.map(|t| Triangle {
                material: Material::Coat(coat).code(),
                // What is cut has no pattern of what is looked at.
                skip: t.skip & VIEWS | DetailLevel::Coarse.bit(),
                ..t
            }));
            lines.extend(edges.into_iter().map(|l| Line {
                skip: l.skip | DetailLevel::Coarse.bit(),
                ..l
            }));
        };
        match of {
            PartShape::Wall(wall) => {
                for (layer, coat) in wall.each_layer() {
                    let solids = layer.solids(id);
                    let fill = |chunk: &mut Self| match &solids {
                        Some(solids) => chunk.add_component(solids),
                        None => chunk.add_wall(&layer),
                    };
                    add(&fill, coat);
                }
            }
            PartShape::Slab(slab) => {
                for (layer, coat) in slab.each_layer() {
                    add(&|chunk| chunk.add_slab(&layer), coat);
                }
            }
        }
        (faces, lines)
    }

    fn loose(&self, range: std::ops::Range<usize>) -> Vec<Triangle> {
        let (corners, _) = self.triangles[range].as_chunks::<3>();
        let loose = corners.iter().map(|t| {
            let vertex = &self.vertices[t[0] as usize];
            Triangle {
                corners: t.map(|i| Vec3::from_array(self.vertices[i as usize].position)),
                normal: Vec3::from_array(vertex.normal),
                material: vertex.material,
                skip: vertex.skip,
                is_cut: false,
            }
        });
        loose.collect()
    }

    fn cut(&self, sides: &[Side; 6], layers: bool) -> Self {
        let mut cut = Self {
            clouds: self.clouds.clone(),
            origin: self.origin,
            ..Self::default()
        };
        let at = |i: u32| Vec3::from_array(self.vertices[i as usize].position);
        let mut fresh = vec![];
        // What is not cut keeps the corners that its faces share.
        let mut moved = vec![u32::MAX; self.vertices.len()];
        for element in &self.elements {
            let reach = sides.each_ref().map(|s| s.reach(element.low, element.high));
            if reach.iter().any(|(_, most)| *most <= EDGE) {
                continue;
            }
            let first = cut.triangles.len();
            if reach.iter().all(|(least, _)| *least > EDGE) {
                for i in &self.triangles[element.triangles.clone()] {
                    let place = &mut moved[*i as usize];
                    if *place == u32::MAX {
                        *place = cut.vertices.len() as u32;
                        cut.vertices.push(self.vertices[*i as usize]);
                    }
                    cut.triangles.push(*place);
                }
                cut.elements.push(Element {
                    triangles: first..cut.triangles.len(),
                    ..element.clone()
                });
                continue;
            }
            let mut triangles = self.loose(element.triangles.clone());
            let mut lines: Vec<Line> = vec![];
            for (i, side) in sides.iter().enumerate() {
                if reach[i].0 > EDGE {
                    continue;
                }
                let mut edges = vec![];
                triangles = trim(side, triangles, &mut edges);
                shorten_all(side, &mut lines);
                lines.extend(edges);
            }
            if layers && let Some(of) = &element.layered {
                let crossed = sides.iter().zip(&reach);
                let crossed = crossed.filter(|(_, (least, _))| *least <= EDGE);
                let crossed: Vec<_> = crossed.map(|(side, _)| side).collect();
                let (faces, between) = self.cut_layers(element.id, of, &crossed);
                if !faces.is_empty() {
                    // Seen instead of the plain ones, except from afar.
                    let detailed = DetailLevel::Medium.bit() | DetailLevel::Fine.bit();
                    let plain = triangles.iter_mut().filter(|t| t.is_cut);
                    plain.for_each(|t| t.skip |= detailed);
                    triangles.extend(faces);
                    lines.extend(between);
                }
            }
            if element.paint.is_some_and(|p| p.halftone) {
                // Faces that were cut are as faded as the rest.
                let faded = Graphics {
                    color: None,
                    halftone: true,
                    ..Graphics::default()
                };
                let filled = triangles.iter_mut();
                filled.for_each(|t| t.material = painted_face(t.material, faded));
            }
            let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for t in &triangles {
                for p in t.corners {
                    (low, high) = (low.min(p), high.max(p));
                    cut.triangles.push(cut.vertices.len() as u32);
                    cut.vertices.push(Vertex {
                        position: p.to_array(),
                        normal: t.normal.to_array(),
                        material: t.material,
                        skip: t.skip,
                    });
                }
            }
            // What is cut through has a pen of its own.
            let paint = element.paint.map(|p| Graphics {
                weight: p.cut_weight,
                ..p
            });
            fresh.extend(lines.into_iter().map(|l| Line { paint, ..l }));
            if triangles.is_empty() {
                // A scan, or only lines. Those are measured again below.
                (low, high) = (element.low, element.high);
            }
            let is_empty = triangles.is_empty() && !element.triangles.is_empty();
            if !is_empty {
                cut.elements.push(Element {
                    triangles: first..cut.triangles.len(),
                    low,
                    high,
                    ..element.clone()
                });
            }
        }
        // Where each line of the whole went, for those that belong to something.
        let (pairs, _) = self.lines.as_chunks::<2>();
        let mut places = Vec::with_capacity(pairs.len() + 1);
        let line = |cut: &mut Self, ends: [Vec3; 2], like: Vertex| {
            for p in ends {
                cut.lines.push(cut.vertices.len() as u32);
                cut.vertices.push(Vertex {
                    position: p.to_array(),
                    ..like
                });
            }
        };
        for pair in pairs {
            places.push(cut.lines.len());
            if let Some(ends) = shorten(sides, pair.map(at)) {
                line(&mut cut, ends, self.vertices[pair[0] as usize]);
            }
        }
        places.push(cut.lines.len());
        for Line { ends, skip, paint } in fresh {
            let usual = Vertex {
                position: [0.0; 3],
                normal: Vec3::Z.to_array(),
                material: Material::Wall.code(),
                skip,
            };
            line(&mut cut, ends, painted_end(usual, paint, false));
        }
        let mut elements = std::mem::take(&mut cut.elements);
        elements.retain_mut(|e| {
            if e.lines.is_empty() {
                return true;
            }
            e.lines = places[e.lines.start / 2]..places[e.lines.end / 2];
            let points = cut.lines[e.lines.clone()].iter();
            let points = points.map(|i| Vec3::from_array(cut.vertices[*i as usize].position));
            (e.low, e.high) = points.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| {
                (a.min(p), b.max(p))
            });
            !e.lines.is_empty()
        });
        cut.elements = elements;
        cut
    }
}

impl Scene {
    /// What is left of it in a box. What is cut through is filled in, with the
    /// layers of walls, floors, ceilings and roofs at all but the coarse level.
    pub fn cut(&self, within: &SectionBox) -> Self {
        self.cut_to(within, true)
    }

    /// The same without layers, where how it looks is of no matter.
    pub fn cut_plainly(&self, within: &SectionBox) -> Self {
        self.cut_to(within, false)
    }

    fn cut_to(&self, within: &SectionBox, layers: bool) -> Self {
        let sides = Side::all(within, self.origin);
        let mut scene = Self {
            origin: self.origin,
            within: Some(*within),
            patterns: self.patterns.clone(),
            ..Self::default()
        };
        let trimmed = |(key, chunk): &(&u64, &Arc<Chunk>)| {
            let reach = |e: &Element| sides.each_ref().map(|s| s.reach(e.low, e.high));
            let is_whole = chunk
                .elements
                .iter()
                .all(|e| reach(e).iter().all(|(least, _)| *least > EDGE));
            let chunk = match is_whole {
                true => Arc::clone(chunk),
                false => Arc::new(chunk.cut(&sides, layers)),
            };
            (!chunk.elements.is_empty()).then_some((**key, chunk))
        };
        let chunks: Vec<_> = self.chunks.iter().collect();
        // A side can be dragged, so this has to keep up with the pointer. What
        // is cut is mostly together, so it is dealt out a little at a time.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let cores = cores.min(chunks.len().div_ceil(4));
        if cores < 2 {
            scene.chunks.extend(chunks.iter().filter_map(trimmed));
        } else {
            let next = AtomicUsize::new(0);
            std::thread::scope(|scope| {
                let work = || {
                    let turns = std::iter::from_fn(|| {
                        let turn = next.fetch_add(1, Ordering::Relaxed);
                        chunks.get(turn)
                    });
                    turns.filter_map(trimmed).collect::<Vec<_>>()
                };
                let parts: Vec<_> = (0..cores).map(|_| scope.spawn(work)).collect();
                for part in parts {
                    let part = part.join().expect("cutting does not panic");
                    scene.chunks.extend(part);
                }
            });
        }
        scene.measure();
        scene
    }

    /// The box that just holds some things, or everything if `None`, turned
    /// some way round. In millimetres, as the model has them.
    pub fn extent(&self, of: Option<&BTreeSet<ElementId>>, turn: f64) -> Option<SectionBox> {
        let mut found = SectionBox {
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
            turn,
            off: false,
        };
        let axes = found.axes().map(DVec3::from_array);
        let chunks = self.chunks.values();
        for (chunk, e) in chunks.flat_map(|c| c.elements.iter().map(move |e| (c, e))) {
            if of.is_some_and(|ids| !ids.contains(&e.id)) {
                continue;
            }
            let mut add = |p: Vec3| {
                let p = (p.as_dvec3() + self.origin) * MM_PER_M;
                for (i, axis) in axes.iter().enumerate() {
                    let at = axis.dot(p);
                    found.low[i] = found.low[i].min(at);
                    found.high[i] = found.high[i].max(at);
                }
            };
            let triangles = chunk.triangles[e.triangles.clone()].iter();
            let corners = triangles.chain(&chunk.lines[e.lines.clone()]);
            let mut corners = corners.peekable();
            if corners.peek().is_none() {
                for i in 0..8 {
                    let corner = |axis: usize| [e.low, e.high][i >> axis & 1][axis];
                    add(Vec3::new(corner(0), corner(1), corner(2)));
                }
            }
            for i in corners {
                add(Vec3::from_array(chunk.vertices[*i as usize].position));
            }
        }
        (found.low[0] <= found.high[0]).then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ray;
    use paramaxis_core::*;

    /// The outline of a rectangle.
    fn rectangle(low: (f64, f64), high: (f64, f64)) -> Vec<Segment> {
        let at = |x, y| DVec2::new(x, y);
        let corners = [
            at(low.0, low.1),
            at(high.0, low.1),
            at(high.0, high.1),
            at(low.0, high.1),
        ];
        let middle = (corners[0] + corners[2]) / 2.0;
        let side = |i: usize| {
            let ends = [corners[i], corners[(i + 1) % 4]];
            let out = (ends[0] + ends[1]) / 2.0 - middle;
            Segment { ends, out }
        };
        (0..4).map(side).collect()
    }

    fn area(filled: &Filled) -> f64 {
        let pieces = filled.pieces.iter();
        let areas = pieces.map(|[a, b, c, d]| ((*c - *a).perp_dot(*d - *b) / 2.0).abs());
        areas.sum()
    }

    fn rim(filled: &Filled) -> f64 {
        filled.edges.iter().map(|[a, b]| a.distance(*b)).sum()
    }

    #[test]
    fn overlapping_and_touching_outlines_become_one() {
        let one = fill(&rectangle((0.0, 0.0), (2.0, 1.0)));
        assert!((area(&one) - 2.0).abs() < 1e-9);
        assert_eq!(one.edges.len(), 4, "{:?}", one.edges);
        // A second beside it, higher, and a third that overlaps both.
        let mut three = rectangle((0.0, 0.0), (2.0, 1.0));
        three.extend(rectangle((2.0, 0.0), (3.0, 3.0)));
        three.extend(rectangle((1.5, 0.5), (2.5, 2.0)));
        let three = fill(&three);
        let wanted = 2.0 + 3.0 + 0.5;
        assert!((area(&three) - wanted).abs() < 1e-9, "{}", area(&three));
        assert!((rim(&three) - 12.0).abs() < 1e-9, "{:?}", three.edges);
        // Side by side, one above the other.
        let mut two = rectangle((0.0, 0.0), (2.0, 1.0));
        two.extend(rectangle((0.0, 1.0), (2.0, 2.0)));
        let two = fill(&two);
        assert!((area(&two) - 4.0).abs() < 1e-9);
        assert!((rim(&two) - 8.0).abs() < 1e-9, "{:?}", two.edges);
    }

    /// How much the faces close in, in cubic metres.
    fn volume(scene: &Scene) -> f64 {
        let mut all = 0.0;
        for chunk in scene.chunks.values() {
            let (corners, _) = chunk.triangles.as_chunks::<3>();
            for t in corners {
                let vertex = |i: u32| &chunk.vertices[i as usize];
                let at = |i: u32| Vec3::from_array(vertex(i).position).as_dvec3();
                let [a, b, c] = t.map(at);
                let normal = Vec3::from_array(vertex(t[0]).normal).as_dvec3();
                let cross = (b - a).cross(c - a);
                all += a.dot(cross) / 6.0 * cross.dot(normal).signum();
            }
        }
        all
    }

    /// A room of four walls 200 mm thick, 6 m by 4 m to their middles and 3 m
    /// high, on a floor of 300 mm, with a window.
    fn room(turn: f64, away: f64) -> (Document, Vec<ElementId>) {
        let mut doc = Document::new();
        let (sin, cos) = turn.sin_cos();
        let at =
            move |x: f64, y: f64| Point2::new(away + x * cos - y * sin, away + x * sin + y * cos);
        let made = doc
            .transact("Room", |t| {
                let level = t.create_level(None, 0.0)?;
                let kind = t.default_wall_type();
                let corners = [
                    at(0.0, 0.0),
                    at(6000.0, 0.0),
                    at(6000.0, 4000.0),
                    at(0.0, 4000.0),
                ];
                let mut made = vec![];
                for i in 0..4 {
                    let line = Line2::new(corners[i], corners[(i + 1) % 4]);
                    let up = WallExtent::Up(3000.0);
                    made.push(t.create_wall(&WallPlacement::new(kind, level, line, up))?);
                }
                let floor = t.types_in(Category::Floors)[0];
                let layer = Layer::new(LayerFunction::Structure, 300.0);
                t.set_structure(floor, WallStructure::new(vec![], vec![layer], vec![])?)?;
                let boundary = Boundary {
                    loops: vec![corners.to_vec()],
                    slopes: vec![],
                    bulges: vec![],
                    profile: None,
                };
                made.push(t.create_slab(floor, level, 0.0, boundary)?);
                Ok(made)
            })
            .unwrap();
        (doc, made)
    }

    fn near(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() < by, "{a} is not {b}");
    }

    #[test]
    fn what_is_cut_is_closed_again_wherever_it_is_and_however_turned() {
        for (turn, away) in [(0.0, 0.0), (0.4, 0.0), (0.0, 3.0e8), (1.1, 2.0e7)] {
            let (doc, made) = room(turn, away);
            let whole = Scene::new(&BuildingModel::new(&doc));
            let around = whole.extent(None, turn).unwrap();
            let [x, y, z] = around.low;
            near(around.high[0] - x, 6200.0, 1.0);
            near(z, -300.0, 1.0);
            assert!((volume(&whole) - (20.0 * 0.2 * 3.0 + 24.0 * 0.3)).abs() < 0.01);

            // From the middle of the room on, between the floor and halfway up.
            let half = SectionBox {
                low: [x + 3100.0, y - 500.0, -100.0],
                high: [x + 9000.0, y + 2100.0, 1500.0],
                ..around
            };
            let cut = whole.cut(&half);
            // One whole half wall, and half of the end one less that corner.
            let walls = (3.1 + 1.9) * 0.2 * 1.5;
            let floor = 3.0 * 2.0 * 0.1;
            near(volume(&cut), walls + floor, 0.005);
            assert_eq!(cut.len(), 3, "two walls and the floor");
            let left = cut.extent(None, turn).unwrap();
            near(left.low[0], half.low[0], 0.5);
            near(left.high[1], half.high[1], 0.5);
            near(left.high[2], 1500.0, 0.5);
            near(left.high[0], around.high[0], 0.5);

            // Looking down on it, the cut wall is what is seen first.
            let top = Vec3::new(0.0, 0.0, 50.0);
            let on = half.place([x + 4000.0, y + 100.0, 1500.0]);
            let on = whole.locate(Point2::new(on[0], on[1]), on[2]);
            let ray = Ray {
                origin: on + top,
                direction: -Vec3::Z,
                reach: 50.01,
                slack: (0.0, 0.0),
            };
            assert!(made[..4].contains(&cut.pick(ray).expect("a cut wall")));
            assert_eq!(whole.cut(&around.grown(10.0)).len(), whole.len());
        }
    }

    #[test]
    fn a_box_that_ends_on_a_face_neither_loses_nor_doubles_it() {
        let (doc, made) = room(0.0, 0.0);
        let whole = Scene::new(&BuildingModel::new(&doc));
        let around = whole.extent(None, 0.0).unwrap();
        // Exactly from the top of the floor, which is then below it.
        let above = SectionBox {
            low: [around.low[0], around.low[1], 0.0],
            ..around.grown(500.0)
        };
        let above = whole.cut(&above);
        assert_eq!(above.len(), 4);
        near(volume(&above), 20.0 * 0.2 * 3.0, 0.005);
        let below = SectionBox {
            high: [around.high[0], around.high[1], 0.0],
            ..around.grown(500.0)
        };
        let below = whole.cut(&below);
        near(volume(&below), 24.0 * 0.3, 0.005);
        assert_eq!(
            below
                .extent(Some(&BTreeSet::from([made[4]])), 0.0)
                .unwrap()
                .high[2]
                .round(),
            0.0
        );
        // Nothing is left of it here, and that is no trouble.
        let nowhere = SectionBox {
            low: [9.0e5; 3],
            high: [9.1e5; 3],
            ..around
        };
        let nothing = whole.cut(&nowhere);
        assert!(nothing.is_empty() && nothing.extent(None, 0.0).is_none());
    }

    #[test]
    fn layers_fill_what_is_cut_at_all_but_the_coarse_level() {
        for (turn, away) in [(0.0, 0.0), (0.4, 2.0e7)] {
            let (mut doc, made) = room(turn, away);
            let brick = doc
                .transact("Layers", |t| {
                    let brick = t.add_usual_materials()?[0];
                    let wall = t.default_wall_type();
                    let outer = Layer {
                        material: Some(brick),
                        ..Layer::new(LayerFunction::Finish, 50.0)
                    };
                    let core = Layer::new(LayerFunction::Structure, 140.0);
                    let inner = Layer::new(LayerFunction::Finish, 10.0);
                    let made = WallStructure::new(vec![outer], vec![core], vec![inner])?;
                    t.set_structure(wall, made)?;
                    Ok(brick)
                })
                .unwrap();
            let whole = Scene::new(&BuildingModel::new(&doc));
            let around = whole.extent(None, turn).unwrap();
            // Across two walls and their corner, halfway up, and through both.
            let [x, y, _] = around.low;
            let half = SectionBox {
                low: [x + 3100.0, y - 500.0, -100.0],
                high: [x + 9000.0, y + 2100.0, 1500.0],
                ..around
            };
            let cut = whole.cut(&half);
            let color = doc.material(brick).unwrap().coat.color;
            let coat = Coat {
                color,
                texture: Texture::Plain,
                hatch: Hatch::None,
                face: Hatch::None,
            };
            // Areas of what faces up at the top of the box.
            let area = |scene: &Scene, level: DetailLevel, material: Option<u32>| -> f64 {
                let mut all = 0.0;
                for chunk in scene.chunks.values() {
                    let (corners, _) = chunk.triangles.as_chunks::<3>();
                    for t in corners {
                        let v = t.map(|i| chunk.vertices[i as usize]);
                        let is_top = v[0].normal[2] > 0.9
                            && (scene.place(Vec3::from_array(v[0].position))[2] - 1500.0).abs()
                                < 1.0;
                        let is_of = material.is_none_or(|m| v[0].material == m);
                        if is_top && is_of && v[0].skip & level.bit() == 0 {
                            let [a, b, c] = v.map(|v| Vec3::from_array(v.position));
                            all += f64::from((b - a).cross(c - a).length()) / 2.0;
                        }
                    }
                }
                all
            };
            let all = (3.1 + 1.9) * 0.2;
            for level in DetailLevel::ALL {
                near(area(&cut, level, None), all, 0.002);
            }
            let brick = Some(crate::scene::Material::Coat(coat).code());
            near(area(&cut, DetailLevel::Coarse, brick), 0.0, 1e-9);
            // The walls run anticlockwise, with what is inside on their left.
            let outside = (3.1 + 2.1) * 0.05 - 0.0025;
            let inside = (2.9 + 1.9) * 0.05 + 0.0025;
            let found = area(&cut, DetailLevel::Fine, brick);
            let is_either = [outside, inside].iter().any(|v| (found - v).abs() < 0.002);
            assert!(is_either, "{found} is not {outside} or {inside}");
            near(
                area(&whole.cut_plainly(&half), DetailLevel::Fine, None),
                all,
                0.002,
            );
            assert_eq!(made.len(), 5);
        }
    }

    #[test]
    fn walls_that_lean_show_their_layers_where_cut() {
        let mut doc = Document::new();
        let (wall, coats) = doc
            .transact("Wall", |t| {
                let usual = t.add_usual_materials()?;
                let layer = |function, thickness, i: usize| Layer {
                    material: Some(usual[i]),
                    ..Layer::new(function, thickness)
                };
                let outer = layer(LayerFunction::Finish, 50.0, 0);
                let core = layer(LayerFunction::Structure, 150.0, 1);
                let kind = t.default_wall_type();
                t.set_structure(kind, WallStructure::new(vec![outer], vec![core], vec![])?)?;
                let level = t.create_level(None, 0.0)?;
                let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(4000.0, 0.0));
                let place = WallPlacement::new(kind, level, line, WallExtent::Up(3000.0));
                let wall = t.create_wall(&place)?;
                t.set_parameter(wall, BuiltIn::Slant, Value::Angle(0.3))?;
                let coat = |i: usize| t.material(usual[i]).map(|m| m.coat);
                Ok((wall, [coat(0)?, coat(1)?]))
            })
            .unwrap();
        let model = BuildingModel::new(&doc);
        assert!(model.walls()[&wall].is_leaning());
        let whole = Scene::new(&model);
        let around = whole.extent(None, 0.0).unwrap();
        let half = SectionBox {
            high: [1.0e5, 1.0e5, 1500.0],
            ..around
        };
        let cut = whole.cut(&half);
        let area = |coat: Coat| -> f64 {
            let coat = Coat {
                texture: Texture::Plain,
                ..coat
            };
            let code = crate::scene::Material::Coat(coat).code();
            let mut all = 0.0;
            for chunk in cut.chunks.values() {
                let (corners, _) = chunk.triangles.as_chunks::<3>();
                for t in corners {
                    let v = t.map(|i| chunk.vertices[i as usize]);
                    let is_seen = v[0].skip & DetailLevel::Fine.bit() == 0;
                    if v[0].normal[2] > 0.9 && v[0].material == code && is_seen {
                        let [a, b, c] = v.map(|v| Vec3::from_array(v.position));
                        all += f64::from((b - a).cross(c - a).length()) / 2.0;
                    }
                }
            }
            all
        };
        near(area(coats[0]), 4.0 * 0.05, 0.002);
        near(area(coats[1]), 4.0 * 0.15, 0.002);
        // Its two sides look like what is on each, and face opposite ways.
        let ways = coats.map(|coat| {
            let code = crate::scene::Material::Coat(Coat {
                hatch: Hatch::None,
                ..coat
            });
            let all = whole.chunks.values().flat_map(|c| &c.vertices);
            let mut side = all.filter(|v| v.material == code.code() && v.normal[1].abs() > 0.9);
            side.next().unwrap().normal[1]
        });
        assert!(ways[0] * ways[1] < 0.0, "{ways:?}");
    }
}
