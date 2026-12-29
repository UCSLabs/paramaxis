use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use glam::{DVec3, Vec3};
use paramaxis_core::{
    BuildingModel, Category, Coat, Color, ComponentShape, DetailLevel, ElementId, Graphics, Hatch,
    Layers, Line2, LinePattern, PartShape, Patterns, PlacedCloud, PlacedMesh, Point2, Prism,
    SectionBox, Sight, SlabShape, Texture, WallOpening, WallShape,
};

use crate::Ray;

pub(crate) const MM_PER_M: f64 = 1000.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub material: u32,
    /// Views that leave it out, as [`Prism::unseen`] has them.
    pub skip: u32,
}

/// What a face is made of. The numbers are known to the shader.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Material {
    Wall,
    Frame,
    Leaf,
    Glass,
    Floor,
    Roof,
    Ceiling,
    /// Open ground, which is grass.
    Ground(Color),
    /// A look of its own.
    Coat(Coat),
}

impl Material {
    /// The number of the pattern on it, where vertices have that.
    fn hatch(self) -> u32 {
        match self {
            Self::Coat(coat) => crate::hatching::code(coat.face),
            _ => 0,
        }
    }

    pub fn code(self) -> u32 {
        match self {
            Self::Wall => 0,
            Self::Frame => 1,
            Self::Leaf => 2,
            Self::Glass => 3,
            Self::Floor => 4,
            Self::Roof => 5,
            Self::Ceiling => 6,
            Self::Ground(c) => {
                1 << 31 | 15 << 24 | u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
            }
            Self::Coat(Coat { color, texture, .. }) => {
                let Color { r, g, b } = color;
                let texture = match texture {
                    Texture::Plain => 0,
                    Texture::Plaster => 1,
                    Texture::Concrete => 2,
                    Texture::Brick => 3,
                    Texture::Block => 4,
                    Texture::Stone => 5,
                    Texture::Timber => 6,
                    Texture::Boards => 7,
                    Texture::Tiles => 8,
                    Texture::RoofTiles => 9,
                    Texture::Metal => 10,
                    Texture::Glass => 11,
                    Texture::Grass => 12,
                    Texture::Gravel => 13,
                    Texture::Carpet => 14,
                };
                1 << 31 | texture << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
            }
        }
    }
}

/// Set on what a view fades, and on lines that keep their colour in every
/// style, such as those of things that are nothing else.
/// The first bit of all says that there is a colour.
const FADED: u32 = 1 << 30;
const LOOSE: u32 = 1 << 29;
const COLORED: u32 = 1 << 31;

fn in_color(c: Color) -> u32 {
    COLORED | u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
}

/// A face's material as a view has it, with the texture that it had.
pub(crate) fn painted_face(material: u32, paint: Graphics) -> u32 {
    let faded = if paint.halftone { FADED } else { 0 };
    let Some(color) = paint.color else {
        return material | faded;
    };
    let texture = match material & COLORED {
        // Glass stays glass.
        0 if material == Material::Glass.code() => 11,
        0 => 0,
        _ => material >> 24 & 0x1f,
    };
    in_color(color) | texture << 24 | faded
}

/// The same for an end of a line. That has no normal, so the pen and pattern
/// are kept there.
pub(crate) fn painted_end(vertex: Vertex, paint: Option<Graphics>, is_loose: bool) -> Vertex {
    let Some(paint) = paint else {
        return vertex;
    };
    let color = paint.color.map_or(0, in_color);
    let faded = if paint.halftone { FADED } else { 0 };
    let loose = if is_loose { LOOSE } else { 0 };
    let [low, high] = LinePattern::code(paint.pattern);
    Vertex {
        material: color | faded | loose,
        normal: [f32::from(paint.weight.unwrap_or(0)), low, high],
        ..vertex
    }
}

/// Whether a line keeps its own colour where faces have the colour.
pub(crate) fn keeps_color(end: &Vertex) -> bool {
    end.material & LOOSE != 0
}

/// What [`painted_end`] was given.
pub(crate) fn paint_of(end: &Vertex) -> Graphics {
    let line = end.material;
    let color = Color {
        r: (line >> 16) as u8,
        g: (line >> 8) as u8,
        b: line as u8,
    };
    let [weight, low, high] = end.normal;
    Graphics {
        color: (line & COLORED != 0).then_some(color),
        halftone: line & FADED != 0,
        weight: Some(weight as u8).filter(|w| *w > 0),
        cut_weight: None,
        pattern: LinePattern::from_code([low, high]),
    }
}

/// Walls whose numbers share this many high bits are drawn together, so that
/// an edit sends only a small part of the model to the GPU again.
const CHUNK_BITS: u32 = 8;

/// Triangles and edges of a model, ready for the GPU, plus what picking needs.
///
/// Coordinates are metres from an origin near the model, so `f32` stays precise
/// on sites far from the survey origin.
#[derive(Debug, Default)]
pub struct Scene {
    pub(crate) chunks: BTreeMap<u64, Arc<Chunk>>,
    /// Where the scene's origin is in the model, in metres.
    pub(crate) origin: DVec3,
    /// What it was cut down to, if it was.
    pub(crate) within: Option<SectionBox>,
    pub(crate) centre: Vec3,
    pub(crate) radius: f32,
    /// What the patterns on its faces are.
    pub(crate) patterns: Patterns,
}

/// Part of a scene. Never changed once made, so its address says whether it
/// is the one already on the GPU.
#[derive(Debug, Default, Clone)]
pub(crate) struct Chunk {
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<u32>,
    pub lines: Vec<u32>,
    pub elements: Vec<Element>,
    /// What scanners measured, which is drawn as it is.
    pub clouds: Vec<PlacedCloud>,
    pub origin: DVec3,
    /// What is added now is left out of these views.
    pub skip: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct Element {
    pub id: ElementId,
    /// The element's share of `triangles`.
    pub triangles: Range<usize>,
    /// What it is as built, if it has layers to show where it is cut.
    pub layered: Option<Arc<PartShape>>,
    /// Its share of `lines`, if it is nothing else.
    pub lines: Range<usize>,
    /// Its share of `vertices`, until it is cut.
    pub vertices: Range<usize>,
    /// How a view draws it, if not as usual.
    pub paint: Option<Graphics>,
    pub low: Vec3,
    pub high: Vec3,
}

/// The parts of a range of heights that are in none of those `beyond`.
fn without(low: f64, high: f64, beyond: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut gaps = vec![];
    let mut from = low;
    for &(a, b) in beyond {
        if a > from && from < high {
            gaps.push((from, a.min(high)));
        }
        from = from.max(b);
    }
    if from < high {
        gaps.push((from, high));
    }
    gaps
}

/// How far along a ray it passes a line between two points, if close enough,
/// with how close that is and where on the line.
pub(crate) fn passes(ray: Ray, a: Vec3, b: Vec3) -> Option<(f32, f32, Vec3)> {
    let (line, between) = (b - a, a - ray.origin);
    let slant = line.dot(ray.direction);
    let spread = line.length_squared() - slant * slant;
    // Where they run the same way, any place on the line will do.
    let on = match spread > 1e-9 {
        true => (slant * between.dot(ray.direction) - line.dot(between)) / spread,
        false => 0.0,
    };
    let at = a + line * on.clamp(0.0, 1.0);
    let t = (at - ray.origin).dot(ray.direction);
    let gap = at.distance(ray.origin + ray.direction * t);
    (t >= 0.0 && gap <= ray.slack.0 + ray.slack.1 * t).then_some((t, gap, at))
}

fn chunk_of(wall: ElementId) -> u64 {
    wall.number() >> CHUNK_BITS
}

impl Scene {
    /// Builds a scene with its origin at the middle of the model.
    pub fn new(model: &BuildingModel) -> Self {
        let walls = model.walls().values().flat_map(|w| {
            let g = &w.geometry;
            let points = g.location_line.points().into_iter();
            points.map(|p| (p, g.base_elevation, g.top_elevation))
        });
        let slabs = model.slabs().values().flat_map(|s| {
            let points = s.loops.iter().flatten();
            points.map(|p| (*p, s.bottom, s.top))
        });
        let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        let components = model.components().values().flat_map(|c| {
            let prisms = c.prisms.iter();
            let ends = c.strokes.iter().flatten().map(|(p, z)| (*p, *z, *z));
            let built = prisms.flat_map(|p| {
                let (low, high) = p.extent();
                let points = p.outline.iter().chain(p.top_outline());
                points.map(move |q| (*q, low, high))
            });
            built.chain(ends)
        });
        let clouds = model.components().values();
        let clouds = clouds.filter_map(|c| c.cloud.as_ref()).flat_map(|c| {
            let (low, high) = c.extent();
            c.corners().map(|p| (p, low, high))
        });
        for (p, bottom, top) in walls.chain(slabs).chain(components).chain(clouds) {
            low = low.min(DVec3::new(p.x, p.y, bottom) / MM_PER_M);
            high = high.max(DVec3::new(p.x, p.y, top) / MM_PER_M);
        }
        let mut scene = Self {
            patterns: model.patterns().clone(),
            ..Self::default()
        };
        if low.x <= high.x {
            scene.origin = (low + high) / 2.0;
        }
        let ids = model.walls().keys().chain(model.slabs().keys());
        let ids = ids.chain(model.components().keys());
        scene.rebuild(model, ids.map(|id| chunk_of(*id)).collect());
        scene
    }

    /// The scene after some walls and slabs have changed. The origin stays, so
    /// that cameras still point at the same things.
    pub fn updated(&self, model: &BuildingModel, changed: &BTreeSet<ElementId>) -> Self {
        if self.is_empty() {
            return Self::new(model);
        }
        let mut scene = Self {
            chunks: self.chunks.clone(),
            origin: self.origin,
            patterns: model.patterns().clone(),
            ..Self::default()
        };
        scene.rebuild(model, changed.iter().map(|id| chunk_of(*id)).collect());
        scene
    }

    /// Whether the patterns on its faces are as a model has them.
    pub fn has_patterns_of(&self, model: &BuildingModel) -> bool {
        self.patterns == *model.patterns()
    }

    /// The same scene with some things in other colours, or faded.
    pub fn painted(&self, paints: &BTreeMap<ElementId, Graphics>) -> Self {
        let mut scene = Self {
            chunks: self.chunks.clone(),
            origin: self.origin,
            patterns: self.patterns.clone(),
            ..Self::default()
        };
        // Doors and windows are with their walls, wherever those are.
        for chunk in scene.chunks.values_mut() {
            if chunk.elements.iter().any(|e| paints.contains_key(&e.id)) {
                *chunk = Arc::new(chunk.painted(paints));
            }
        }
        scene.measure();
        scene
    }

    fn rebuild(&mut self, model: &BuildingModel, keys: BTreeSet<u64>) {
        let mut walls: BTreeMap<u64, Vec<(ElementId, &WallShape)>> = BTreeMap::new();
        for (id, shape) in model.walls() {
            let key = chunk_of(*id);
            if keys.contains(&key) {
                walls.entry(key).or_default().push((*id, shape));
            }
        }
        let mut slabs: BTreeMap<u64, Vec<&SlabShape>> = BTreeMap::new();
        for (id, shape) in model.slabs() {
            let key = chunk_of(*id);
            if keys.contains(&key) {
                slabs.entry(key).or_default().push(shape);
            }
        }
        let mut components: BTreeMap<u64, Vec<&ComponentShape>> = BTreeMap::new();
        for (id, shape) in model.components() {
            let key = chunk_of(*id);
            if keys.contains(&key) {
                components.entry(key).or_default().push(shape);
            }
        }
        for key in keys {
            let mut chunk = Chunk {
                origin: self.origin,
                ..Chunk::default()
            };
            for (id, shape) in walls.get(&key).into_iter().flatten() {
                chunk.add(*id, shape);
            }
            for shape in slabs.get(&key).into_iter().flatten() {
                chunk.add_slab(shape);
            }
            for shape in components.get(&key).into_iter().flatten() {
                chunk.add_component(shape);
                // One that leans is drawn as solids, but made of layers.
                if let Some(wall) = model.walls().get(&shape.id).filter(|w| w.is_leaning()) {
                    chunk.keep_layers(&wall.layers, || PartShape::Wall(Box::new(wall.clone())));
                }
            }
            if chunk.elements.is_empty() {
                self.chunks.remove(&key);
            } else {
                self.chunks.insert(key, Arc::new(chunk));
            }
        }
        self.measure();
    }

    /// A scene of some things by themselves, such as a family being edited.
    pub fn of_components(shapes: &[ComponentShape]) -> Self {
        let mut chunk = Chunk::default();
        for shape in shapes {
            chunk.add_component(shape);
        }
        let mut scene = Self::default();
        if !chunk.elements.is_empty() {
            scene.chunks.insert(0, Arc::new(chunk));
        }
        scene.measure();
        scene
    }

    pub(crate) fn measure(&mut self) {
        let (low, high) = self
            .elements()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), (_, e)| {
                (a.min(e.low), b.max(e.high))
            });
        if !self.is_empty() {
            self.centre = (low + high) / 2.0;
            self.radius = (high - low).length() / 2.0;
        }
    }

    pub(crate) fn elements(&self) -> impl Iterator<Item = (&Chunk, &Element)> {
        let chunks = self.chunks.values();
        chunks.flat_map(|c| c.elements.iter().map(move |e| (&**c, e)))
    }

    /// How many lines there are, straight from one corner to the next.
    pub fn line_count(&self) -> usize {
        self.chunks.values().map(|c| c.lines.len() / 2).sum()
    }

    pub fn len(&self) -> usize {
        self.chunks.values().map(|c| c.elements.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Whether it has anything that a scanner measured.
    pub fn has_clouds(&self) -> bool {
        self.clouds().next().is_some()
    }

    pub(crate) fn clouds(&self) -> impl Iterator<Item = &PlacedCloud> {
        self.chunks.values().flat_map(|c| &c.clouds)
    }

    pub(crate) fn origin(&self) -> DVec3 {
        self.origin
    }

    /// Where a point in the model, in millimetres, is in the scene.
    pub fn locate(&self, p: Point2, elevation: f64) -> Vec3 {
        (DVec3::new(p.x, p.y, elevation) / MM_PER_M - self.origin).as_vec3()
    }

    /// Where a place in the scene is in the model, in millimetres.
    pub fn place(&self, p: Vec3) -> [f64; 3] {
        ((p.as_dvec3() + self.origin) * MM_PER_M).to_array()
    }

    /// Centre of a sphere that holds everything.
    pub fn centre(&self) -> Vec3 {
        self.centre
    }

    /// Radius of that sphere.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// The nearest element the ray hits, with everything shown.
    pub fn pick(&self, ray: Ray) -> Option<ElementId> {
        self.pick_at(ray, DetailLevel::Fine)
    }

    /// The same among what a view shows.
    // ponytail: linear scan; add a BVH if picking or hover gets slow on large models.
    pub fn pick_at(&self, ray: Ray, sight: impl Into<Sight>) -> Option<ElementId> {
        self.pick_but(ray, sight, &BTreeSet::new())
    }

    /// The same, looking through some things at what is behind them.
    pub fn pick_but(
        &self,
        ray: Ray,
        sight: impl Into<Sight>,
        skip: &BTreeSet<ElementId>,
    ) -> Option<ElementId> {
        self.hit_but(ray, sight, skip).map(|(_, id)| id)
    }

    /// The same, with how far along the ray it is.
    pub fn hit_but(
        &self,
        ray: Ray,
        sight: impl Into<Sight>,
        skip: &BTreeSet<ElementId>,
    ) -> Option<(f32, ElementId)> {
        let sight = sight.into().bits();
        self.elements()
            .filter(|(_, e)| !skip.contains(&e.id))
            .filter(|(_, e)| !e.lines.is_empty() || enters_box(ray, e.low, e.high))
            .filter_map(|(chunk, e)| {
                let (corners, _) = chunk.triangles[e.triangles.clone()].as_chunks::<3>();
                let point = |i: u32| Vec3::from_array(chunk.vertices[i as usize].position);
                let shown = |t: &&[u32; 3]| chunk.vertices[t[0] as usize].skip & sight == 0;
                let hits = corners
                    .iter()
                    .filter(shown)
                    .filter_map(|t| hit(ray, t.map(point)));
                let hits = hits.chain(chunk.near(ray, e));
                let nearest = hits.min_by(f32::total_cmp)?;
                (nearest <= ray.reach).then_some((nearest, e.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The edges of some elements, from point to point. Only for a scene that
    /// has not been cut.
    pub fn outlines_of(
        &self,
        ids: &BTreeSet<ElementId>,
        sight: impl Into<Sight>,
    ) -> Vec<[Vec3; 2]> {
        let sight = sight.into().bits();
        let mut found = vec![];
        for chunk in self.chunks.values() {
            let chosen = chunk.elements.iter().filter(|e| ids.contains(&e.id));
            let chosen: Vec<_> = chosen.map(|e| e.vertices.clone()).collect();
            if chosen.is_empty() {
                continue;
            }
            let (lines, _) = chunk.lines.as_chunks::<2>();
            for line in lines {
                let is_one = chosen.iter().any(|v| v.contains(&(line[0] as usize)));
                let ends = line.map(|i| chunk.vertices[i as usize]);
                if is_one && ends[0].skip & sight == 0 {
                    found.push(ends.map(|v| Vec3::from_array(v.position)));
                }
            }
        }
        found
    }
}

impl Chunk {
    fn painted(&self, paints: &BTreeMap<ElementId, Graphics>) -> Self {
        let mut chunk = self.clone();
        let mut on_line = vec![false; chunk.vertices.len()];
        for i in &chunk.lines {
            on_line[*i as usize] = true;
        }
        for element in &mut chunk.elements {
            let Some(paint) = paints.get(&element.id) else {
                continue;
            };
            element.paint = Some(*paint);
            for i in element.vertices.clone() {
                let is_loose = !element.lines.is_empty();
                let vertex = &mut chunk.vertices[i];
                match on_line[i] {
                    true => *vertex = painted_end(*vertex, Some(*paint), is_loose),
                    false => vertex.material = painted_face(vertex.material, *paint),
                }
            }
        }
        chunk
    }

    /// Triangles of some of the elements.
    pub fn triangles_of(&self, ids: &BTreeSet<ElementId>) -> Vec<u32> {
        let chosen = self.elements.iter().filter(|e| ids.contains(&e.id));
        chosen
            .flat_map(|e| &self.triangles[e.triangles.clone()])
            .copied()
            .collect()
    }

    /// The same for those that are only lines.
    pub fn lines_of(&self, ids: &BTreeSet<ElementId>) -> Vec<u32> {
        let chosen = self.elements.iter().filter(|e| ids.contains(&e.id));
        chosen
            .flat_map(|e| &self.lines[e.lines.clone()])
            .copied()
            .collect()
    }

    /// How far along a ray its nearest pass to an element's lines is, if close.
    fn near(&self, ray: Ray, e: &Element) -> Option<f32> {
        let (lines, _) = self.lines[e.lines.clone()].as_chunks::<2>();
        let at = |i: u32| Vec3::from_array(self.vertices[i as usize].position);
        let passes = lines
            .iter()
            .filter_map(|[a, b]| passes(ray, at(*a), at(*b)))
            .map(|(t, ..)| t);
        passes.min_by(f32::total_cmp)
    }

    fn vertex(&mut self, position: Vec3, normal: Vec3, material: Material) -> u32 {
        self.vertices.push(Vertex {
            position: position.to_array(),
            normal: normal.to_array(),
            material: material.code(),
            skip: self.skip | material.hatch(),
        });
        self.vertices.len() as u32 - 1
    }

    /// Adds a flat face with the given corners, facing `normal`.
    fn face(&mut self, corners: &[Vec3], normal: Vec3, material: Material) {
        // A fan from the middle copes with wall ends that are not convex.
        let middle = corners.iter().sum::<Vec3>() / corners.len() as f32;
        let rim: Vec<_> = corners
            .iter()
            .map(|p| self.vertex(*p, normal, material))
            .collect();
        if let [a, b, c, d] = rim[..] {
            self.triangles.extend([a, b, c, a, c, d]);
            return;
        }
        let hub = self.vertex(middle, normal, material);
        for (i, corner) in rim.iter().enumerate() {
            self.triangles
                .extend([hub, *corner, rim[(i + 1) % rim.len()]]);
        }
    }

    fn line(&mut self, a: Vec3, b: Vec3) {
        let ends = [a, b].map(|p| self.vertex(p, Vec3::Z, Material::Wall));
        self.lines.extend(ends);
    }

    fn point(&self, p: Point2, z: f64) -> Vec3 {
        (DVec3::new(p.x, p.y, z) / MM_PER_M - self.origin).as_vec3()
    }

    /// Everything since `first` in `triangles` and `vertex` in `vertices` is one element.
    fn finish(&mut self, id: ElementId, first: usize, vertex: usize) {
        let points = || {
            self.vertices[vertex..]
                .iter()
                .map(|v| Vec3::from(v.position))
        };
        self.elements.push(Element {
            id,
            triangles: first..self.triangles.len(),
            layered: None,
            lines: 0..0,
            vertices: vertex..self.vertices.len(),
            paint: None,
            low: points().fold(Vec3::INFINITY, Vec3::min),
            high: points().fold(Vec3::NEG_INFINITY, Vec3::max),
        });
    }

    fn add(&mut self, id: ElementId, shape: &WallShape) {
        let (first, vertex) = (self.triangles.len(), self.vertices.len());
        // A curtain wall is drawn as the parts it is made of.
        if !shape.is_in_parts() {
            self.add_wall(shape);
            self.finish(id, first, vertex);
            self.keep_layers(&shape.layers, || PartShape::Wall(Box::new(shape.clone())));
        }
        // A plain opening is only the hole in the wall.
        for opening in shape
            .openings()
            .iter()
            .filter(|o| o.design.is_some() && !o.has_parts && !shape.is_leaning())
        {
            let (first, vertex) = (self.triangles.len(), self.vertices.len());
            self.add_opening(shape, opening);
            self.finish(opening.id, first, vertex);
        }
    }

    /// Has the last element keep its shape, if it has layers to speak of.
    fn keep_layers(&mut self, layers: &Layers, shape: impl Fn() -> PartShape) {
        if let Some(element) = self.elements.last_mut()
            && !matches!(layers[..], [] | [(_, None)])
        {
            element.layered = Some(Arc::new(shape()));
        }
    }

    pub(crate) fn add_wall(&mut self, shape: &WallShape) {
        let Some(courses) = shape.courses() else {
            return self.add_body(shape);
        };
        for course in &courses {
            self.add_body(course);
        }
        // Along the ends of the steps between them.
        for (below, above) in courses.iter().zip(&courses[1..]) {
            let z = above.lowest();
            let corners = [below, above].map(WallShape::end_corners);
            for (end, joined) in shape.joined().into_iter().enumerate() {
                for side in 0..2 {
                    let [a, b] = corners.map(|c| c[end][side]);
                    if !joined && above.is_met(z) && !above.is_seam(z, side == 1) {
                        self.line(self.point(a, z), self.point(b, z));
                    }
                }
            }
        }
    }

    fn add_body(&mut self, shape: &WallShape) {
        let pieces = shape.pieces();
        let [outside, inside] = shape
            .coats
            .map(|c| c.map_or(Material::Wall, Material::Coat));
        let joined = shape.joined();
        for (i, piece) in pieces.iter().enumerate() {
            let outline = piece.outline();
            let last = outline.len() - 1;
            let middle = outline
                .iter()
                .fold((0.0, 0.0), |m, p| (m.0 + p.x, m.1 + p.y));
            let middle = Point2::new(
                middle.0 / outline.len() as f64,
                middle.1 / outline.len() as f64,
            );
            for &(low, high) in &piece.solid {
                // The first point and those after the far end are at the near end.
                let upper = piece.upper(high);
                let is_far = |i: usize| (1..=piece.far.len()).contains(&i);
                let lower = piece.lower(low);
                let height = |i: usize| upper[usize::from(is_far(i))];
                let depth = |i: usize| lower[usize::from(is_far(i))];
                let ring = |z: &dyn Fn(usize) -> f64| -> Vec<Vec3> {
                    let points = outline.iter().enumerate();
                    points.map(|(i, p)| self.point(*p, z(i))).collect()
                };
                let (under, over) = (ring(&depth), ring(&height));
                let centre = self.point(middle, low);
                self.face(&under, -Vec3::Z, outside);
                self.face(&over, Vec3::Z, outside);
                for e in 0..=last {
                    let next = (e + 1) % outline.len();
                    // Edges run along the exterior, round the far end, back
                    // along the interior, then round the near end.
                    let side = if e == 0 || e == piece.far.len() {
                        None
                    } else if e < piece.far.len() {
                        Some((pieces.get(i + 1), joined[1]))
                    } else {
                        Some((i.checked_sub(1).map(|i| &pieces[i]), joined[0]))
                    };
                    let along = (under[next] - under[e]).with_z(0.0);
                    let normal = along.cross(Vec3::Z).normalize_or_zero();
                    let outward = if normal.dot(under[e] - centre) < 0.0 {
                        -normal
                    } else {
                        normal
                    };
                    let Some((neighbour, joined)) = side else {
                        self.face(
                            &[under[e], under[next], over[next], over[e]],
                            outward,
                            if e == 0 { outside } else { inside },
                        );
                        let interior = e != 0;
                        if !shape.is_seam(low, interior) {
                            self.line(under[e], under[next]);
                        }
                        if !shape.is_seam(high, interior) {
                            self.line(over[e], over[next]);
                        }
                        continue;
                    };
                    // Across the wall: shown where there is nothing beyond it.
                    let end = usize::from(is_far(e));
                    let (top, base) = (piece.top[end], piece.foot[end]);
                    // As high as the neighbour is where the two meet.
                    let beyond: Vec<_> = neighbour.map_or(vec![], |n| {
                        let solid = n.solid.iter();
                        solid
                            .map(|(a, b)| (n.lower(*a)[1 - end], n.upper(*b)[1 - end]))
                            .collect()
                    });
                    for (from, to) in without(lower[end], upper[end], &beyond) {
                        let [a, b] = [e, next].map(|i| self.point(outline[i], from));
                        let [c, d] = [next, e].map(|i| self.point(outline[i], to));
                        self.face(&[a, b, c, d], outward, outside);
                        // The cut between joined walls is not an edge of either,
                        // but the corners on their faces are.
                        let (starts, ends) = match e < piece.far.len() {
                            true => (e == 1, next == piece.far.len()),
                            false => (e == piece.far.len() + 1, next == 0),
                        };
                        if !joined || neighbour.is_some() || starts {
                            self.line(a, d);
                        }
                        if !joined || neighbour.is_some() || ends {
                            self.line(b, c);
                        }
                        let is_end = neighbour.is_none() && !joined;
                        let (sits, carries) = (shape.is_met(from), shape.is_met(to));
                        if !sits && (is_end || (neighbour.is_some() && from > base)) {
                            self.line(a, b);
                        }
                        if !carries && (is_end || (neighbour.is_some() && to < top)) {
                            self.line(c, d);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn add_slab(&mut self, shape: &SlabShape) {
        let (first, vertex) = (self.triangles.len(), self.vertices.len());
        let material = match shape.category {
            Category::Floors => Material::Floor,
            Category::Roofs => Material::Roof,
            _ => Material::Ceiling,
        };
        let [top, bottom] = shape.coats.map(|c| c.map_or(material, Material::Coat));
        if !shape.faces.is_empty() {
            self.add_roof(shape, [top, bottom]);
            self.finish(shape.id, first, vertex);
            self.keep_layers(&shape.layers, || PartShape::Slab(shape.clone()));
            return;
        }
        for region in shape.regions() {
            let points: Vec<_> = std::iter::once(region.outline)
                .chain(region.holes.iter().copied())
                .flatten()
                .copied()
                .collect();
            let mut starts = vec![];
            let mut count = region.outline.len();
            for hole in &region.holes {
                starts.push(count as u32);
                count += hole.len();
            }
            // Cut up near the origin, where there is precision to spare.
            let o = points[0];
            let flat = points.iter().map(|p| [p.x - o.x, p.y - o.y]);
            let mut triangles: Vec<u32> = vec![];
            earcut::Earcut::new().earcut(flat, &starts, &mut triangles);
            for (z, normal, material) in
                [(shape.bottom, -Vec3::Z, bottom), (shape.top, Vec3::Z, top)]
            {
                let base = self.vertices.len() as u32;
                for p in &points {
                    self.vertex(self.point(*p, z), normal, material);
                }
                self.triangles.extend(triangles.iter().map(|i| base + i));
            }
        }
        for points in &shape.loops {
            for (i, p) in points.iter().enumerate() {
                let q = points[(i + 1) % points.len()];
                let [a, b] = [*p, q].map(|p| self.point(p, shape.bottom));
                let [c, d] = [q, *p].map(|p| self.point(p, shape.top));
                let normal = (b - a).cross(Vec3::Z).normalize_or_zero();
                // Outwards is whichever side the slab does not cover.
                let step = normal.as_dvec3() * 5.0;
                let beside = Point2::new((p.x + q.x) / 2.0 + step.x, (p.y + q.y) / 2.0 + step.y);
                let normal = if shape.covers(beside) {
                    -normal
                } else {
                    normal
                };
                self.face(&[a, b, c, d], normal, top);
                self.line(a, b);
                self.line(c, d);
                self.line(a, d);
            }
        }
        self.finish(shape.id, first, vertex);
        self.keep_layers(&shape.layers, || PartShape::Slab(shape.clone()));
    }

    pub(crate) fn add_component(&mut self, shape: &ComponentShape) {
        if let Some(cloud) = &shape.cloud {
            let (bottom, top) = cloud.extent();
            let corners = cloud.corners();
            let corners = corners.map(|p| [self.point(p, bottom), self.point(p, top)]);
            let corners = || corners.iter().flatten().copied();
            let here = self.triangles.len();
            self.elements.push(Element {
                id: shape.id,
                triangles: here..here,
                layered: None,
                lines: 0..0,
                vertices: 0..0,
                paint: None,
                low: corners().fold(Vec3::INFINITY, Vec3::min),
                high: corners().fold(Vec3::NEG_INFINITY, Vec3::max),
            });
            self.clouds.push(cloud.clone());
            return;
        }
        let (first, vertex) = (self.triangles.len(), self.vertices.len());
        // Ground is many triangles, which should not be told apart.
        // Only where they meet at the same height: beside a pit is a drop.
        let side = |prism: &Prism, p: Point2, q: Point2| {
            let top = |p: Point2| prism.high + prism.rise_at(p);
            [p.x, p.y, top(p), q.x, q.y, top(q)].map(|v| (v * 2.0).round() as i64)
        };
        let mut sides = BTreeSet::new();
        if shape.category == Category::Topography {
            for prism in &shape.prisms {
                let next = prism.outline.iter().cycle().skip(1);
                let pairs = prism.outline.iter().zip(next);
                sides.extend(pairs.map(|(p, q)| side(prism, *p, *q)));
            }
        }
        for prism in &shape.prisms {
            self.skip = prism.unseen();
            let material = match (shape.category, prism.texture) {
                (Category::Topography, Texture::Grass) => Material::Ground(prism.color),
                (_, texture) => Material::Coat(Coat {
                    color: prism.color,
                    texture,
                    hatch: Hatch::None,
                    face: Hatch::None,
                }),
            };
            if let Some(mesh) = &prism.mesh {
                self.add_mesh(mesh, material);
                continue;
            }
            let points = &prism.outline;
            let o = points[0];
            let flat = points.iter().map(|p| [p.x - o.x, p.y - o.y]);
            let mut triangles: Vec<u32> = vec![];
            earcut::Earcut::new().earcut(flat, &[], &mut triangles);
            let up = Vec3::new(-prism.tilt.0 as f32, -prism.tilt.1 as f32, 1.0).normalize();
            let over = prism.top_outline();
            for (z, normal, points) in [(prism.low, -up, &points[..]), (prism.high, up, over)] {
                let base = self.vertices.len() as u32;
                for p in points {
                    self.vertex(self.point(*p, z + prism.rise_at(*p)), normal, material);
                }
                self.triangles.extend(triangles.iter().map(|i| base + i));
            }
            for (i, p) in points.iter().enumerate() {
                let q = points[(i + 1) % points.len()];
                if sides.contains(&side(prism, q, *p)) {
                    continue;
                }
                let [a, b] = [*p, q].map(|p| self.point(p, prism.low + prism.rise_at(p)));
                let top = [over[(i + 1) % over.len()], over[i]];
                let [c, d] = top.map(|p| self.point(p, prism.high + prism.rise_at(p)));
                // Outlines run anticlockwise, so outwards is to the right.
                let normal = match prism.top.is_some() {
                    // By its diagonals, as two of its corners can be in one place.
                    true => (c - a).cross(d - b).normalize_or_zero(),
                    false => (b - a).with_z(0.0).cross(Vec3::Z).normalize_or_zero(),
                };
                let flat = normal.with_z(0.0).normalize_or_zero();
                let inside = prism
                    .inside
                    .filter(|i| flat.dot(Vec3::new(i.way.0 as f32, i.way.1 as f32, 0.0)) > 0.95);
                let material = inside.map_or(material, |i| {
                    Material::Coat(Coat {
                        color: i.color,
                        texture: i.texture,
                        hatch: Hatch::None,
                        face: Hatch::None,
                    })
                });
                self.face(&[a, b, c, d], normal, material);
                if prism.is_bare {
                    continue;
                }
                self.line(a, b);
                self.line(c, d);
                if !prism.is_round {
                    self.line(a, d);
                }
            }
        }
        self.skip = 0;
        let line = self.lines.len();
        for stroke in &shape.strokes {
            let [a, b] = stroke.map(|(p, z)| self.point(p, z));
            self.line(a, b);
        }
        self.finish(shape.id, first, vertex);
        if shape.prisms.is_empty()
            && let Some(element) = self.elements.last_mut()
        {
            element.lines = line..self.lines.len();
        }
    }

    /// Adds the faces of a mesh, with lines where they meet at an angle.
    fn add_mesh(&mut self, mesh: &PlacedMesh, material: Material) {
        // Sides that stand for a curve turn by less than this at each edge.
        const SMOOTH: f32 = 0.8;
        let points: Vec<_> = mesh.points().collect();
        let mut edges: BTreeMap<(u32, u32), (Vec3, bool)> = BTreeMap::new();
        for face in mesh.mesh.faces() {
            let from = points[face[0][0] as usize];
            let near = |i: u32| {
                let p = points[i as usize];
                DVec3::new(p[0] - from[0], p[1] - from[1], p[2] - from[2])
            };
            let sides = face.iter().flat_map(|l| {
                let next = l.iter().cycle().skip(1);
                l.iter().zip(next).map(|(a, b)| near(*a).cross(near(*b)))
            });
            let normal = sides.sum::<DVec3>().normalize_or_zero();
            if normal == DVec3::ZERO {
                continue;
            }
            // Seen along whichever axis it faces most, where nothing overlaps.
            let size = normal.abs();
            let flat = |p: DVec3| match (size.x > size.y && size.x > size.z, size.y > size.z) {
                (true, _) => [p.y, p.z],
                (_, true) => [p.x, p.z],
                _ => [p.x, p.y],
            };
            let mut starts = vec![];
            let mut count = 0;
            for l in face {
                if count > 0 {
                    starts.push(count);
                }
                count += l.len() as u32;
            }
            let corners = || face.iter().flatten().copied();
            let mut triangles: Vec<u32> = vec![];
            let seen: Vec<_> = corners().map(|i| flat(near(i))).collect();
            earcut::Earcut::new().earcut(seen, &starts, &mut triangles);
            let normal = match mesh.is_flipped() {
                true => -normal.as_vec3(),
                false => normal.as_vec3(),
            };
            let base = self.vertices.len() as u32;
            for i in corners() {
                let p = points[i as usize];
                let p = self.point(Point2::new(p[0], p[1]), p[2]);
                self.vertex(p, normal, material);
            }
            self.triangles.extend(triangles.iter().map(|i| base + i));
            for l in face {
                for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
                    let edge = edges.entry((*a.min(b), *a.max(b)));
                    edge.and_modify(|(other, sharp)| *sharp = other.dot(normal) < SMOOTH)
                        .or_insert((normal, true));
                }
            }
        }
        for ((a, b), _) in edges.into_iter().filter(|(_, (_, sharp))| *sharp) {
            let ends = [a, b].map(|i| points[i as usize]);
            let [a, b] = ends.map(|p| self.point(Point2::new(p[0], p[1]), p[2]));
            self.line(a, b);
        }
    }

    fn add_roof(&mut self, shape: &SlabShape, [top, bottom]: [Material; 2]) {
        for face in &shape.faces {
            let o = face.corners[0].0;
            let flat = face.corners.iter().map(|(p, _)| [p.x - o.x, p.y - o.y]);
            let mut triangles: Vec<u32> = vec![];
            earcut::Earcut::new().earcut(flat, &[], &mut triangles);
            // Not a side of the face itself, which a shaft may have cut.
            let (dx, dy) = face.edge.direction_at(0.0);
            let along = Vec3::new(dx as f32, dy as f32, 0.0);
            let inwards = Vec3::Z.cross(along);
            let up = (Vec3::Z - inwards * face.pitch as f32).normalize();
            let heights = [shape.bottom, shape.bottom + shape.thickness];
            // An opening square to the slope is not under where it comes out.
            let tops = face.corners_up(shape.thickness);
            for (z, (normal, material)) in heights.into_iter().zip([(-up, bottom), (up, top)]) {
                let base = self.vertices.len() as u32;
                let corners = match z == heights[0] {
                    true => &face.corners,
                    false => &tops,
                };
                for (p, rise) in corners {
                    self.vertex(self.point(*p, z + rise), normal, material);
                }
                self.triangles.extend(triangles.iter().map(|i| base + i));
            }
            for (i, (p, rise)) in face.corners.iter().enumerate() {
                let (q, next) = face.corners[(i + 1) % face.corners.len()];
                let corner = |p, rise, z: usize| self.point(p, heights[z] + rise);
                let (a, b) = (corner(*p, *rise, 0), corner(q, next, 0));
                let (here, there) = (tops[i], tops[(i + 1) % tops.len()]);
                let (c, d) = (corner(there.0, there.1, 1), corner(here.0, here.1, 1));
                if shape.is_seam(Line2::new(*p, q)) {
                    continue;
                }
                self.line(a, b);
                self.line(c, d);
                if shape.is_rim(Line2::new(*p, q)) {
                    // The face is on the left, so outwards is to the right.
                    let normal = (b - a).cross(d - a).normalize_or_zero();
                    self.face(&[a, b, c, d], normal, top);
                    self.line(a, d);
                }
            }
        }
    }

    /// Frame and leaf of a door, or frame and glass of a window.
    fn add_opening(&mut self, shape: &WallShape, o: &WallOpening) {
        let [frame, panel, glass] = o.coats;
        for part in o.parts(shape) {
            let (usual, coat) = match part.piece {
                paramaxis_core::Piece::Frame => (Material::Frame, frame),
                paramaxis_core::Piece::Panel => (Material::Leaf, panel),
                paramaxis_core::Piece::Glass => (Material::Glass, glass),
            };
            let material = coat.map_or(usual, Material::Coat);
            self.block(shape, part.along, part.up, part.depth, material);
        }
    }

    /// A box within a wall: a range along it, a range of heights, and a range
    /// of its thickness from the exterior face to the interior.
    fn block(
        &mut self,
        shape: &WallShape,
        along: [f64; 2],
        heights: [f64; 2],
        depth: [f64; 2],
        material: Material,
    ) {
        let corner = |along: f64, depth: f64| {
            let [a, b] = shape.across(along);
            Point2::new(a.x + (b.x - a.x) * depth, a.y + (b.y - a.y) * depth)
        };
        let plan = [
            corner(along[0], depth[0]),
            corner(along[1], depth[0]),
            corner(along[1], depth[1]),
            corner(along[0], depth[1]),
        ];
        let [under, over] = heights.map(|z| plan.map(|p| self.point(p, z)));
        self.face(&under, -Vec3::Z, material);
        self.face(&over, Vec3::Z, material);
        let centre = under.iter().sum::<Vec3>() / 4.0;
        for i in 0..4 {
            let next = (i + 1) % 4;
            let normal = (under[next] - under[i]).cross(Vec3::Z).normalize_or_zero();
            let outward = if normal.dot(under[i] - centre) < 0.0 {
                -normal
            } else {
                normal
            };
            let side = [under[i], under[next], over[next], over[i]];
            self.face(&side, outward, material);
            if i % 2 == 0 {
                self.line(under[i], under[next]);
                self.line(over[i], over[next]);
                self.line(under[i], over[i]);
                self.line(under[next], over[next]);
            }
        }
    }
}

pub(crate) fn enters_box(ray: Ray, low: Vec3, high: Vec3) -> bool {
    // Padded, so that rounding cannot lose a grazing hit.
    let (a, b) = (low - 1e-3 - ray.origin, high + 1e-3 - ray.origin);
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for axis in 0..3 {
        let speed = ray.direction[axis];
        if speed.abs() < 1e-9 {
            if a[axis] > 0.0 || b[axis] < 0.0 {
                return false;
            }
            continue;
        }
        let (s, t) = (a[axis] / speed, b[axis] / speed);
        near = near.max(s.min(t));
        far = far.min(s.max(t));
    }
    near <= far
}

/// Distance along the ray to a triangle, from either side (Möller–Trumbore).
pub(crate) fn hit(ray: Ray, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let (ab, ac) = (b - a, c - a);
    let p = ray.direction.cross(ac);
    let det = ab.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let from = ray.origin - a;
    let u = from.dot(p) / det;
    let q = from.cross(ab);
    let v = ray.direction.dot(q) / det;
    let distance = ac.dot(q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance >= 0.0).then_some(distance)
}
