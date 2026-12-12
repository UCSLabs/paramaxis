use glam::{DVec3, Vec3};
use paramaxis_core::{Document, ElementId, Point2, WallGeometry};

use crate::Ray;

const MM_PER_M: f64 = 1000.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Position in [`Scene::elements`] plus one, so zero means nothing.
    pub element: u32,
}

/// Corners of each face as indices into a wall's eight corners, which run
/// round the base (exterior start, exterior end, interior end, interior
/// start) and then round the top.
const FACES: [[usize; 4]; 6] = [
    [0, 1, 2, 3],
    [4, 5, 6, 7],
    [0, 1, 5, 4],
    [1, 2, 6, 5],
    [2, 3, 7, 6],
    [3, 0, 4, 7],
];

/// Triangles and edges of a model, ready for the GPU, plus what picking needs.
///
/// Coordinates are metres from an origin near the model, so `f32` stays precise
/// on sites far from the survey origin.
#[derive(Debug, Default)]
pub struct Scene {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) triangles: Vec<u32>,
    pub(crate) lines: Vec<u32>,
    elements: Vec<(ElementId, [Vec3; 8])>,
    /// Where the scene's origin is in the model, in metres.
    origin: DVec3,
    centre: Vec3,
    radius: f32,
}

fn corners(g: &WallGeometry) -> [DVec3; 8] {
    let at = |p: Point2, z: f64| DVec3::new(p.x, p.y, z) / MM_PER_M;
    let ring = |z| {
        [
            at(g.exterior_face.start, z),
            at(g.exterior_face.end, z),
            at(g.interior_face.end, z),
            at(g.interior_face.start, z),
        ]
    };
    let ([a, b, c, d], [e, f, g, h]) = (ring(g.base_elevation), ring(g.top_elevation));
    [a, b, c, d, e, f, g, h]
}

impl Scene {
    /// Builds a scene with its origin at the middle of the model.
    pub fn new(doc: &Document) -> Self {
        Self::build(doc, None)
    }

    /// Rebuilds after an edit, keeping the origin so that cameras stay put.
    pub fn updated(&self, doc: &Document) -> Self {
        Self::build(doc, (!self.is_empty()).then_some(self.origin))
    }

    fn build(doc: &Document, origin: Option<DVec3>) -> Self {
        let walls: Vec<_> = doc
            .types_of(doc.wall_family())
            .into_iter()
            .flat_map(|t| doc.instances_of(t))
            .filter_map(|id| Some((id, corners(&doc.wall_geometry(id).ok()?))))
            .collect();

        let points = || walls.iter().flat_map(|(_, c)| c);
        let low = points().fold(DVec3::INFINITY, |a, &b| a.min(b));
        let high = points().fold(DVec3::NEG_INFINITY, |a, &b| a.max(b));
        if walls.is_empty() {
            return Self {
                origin: origin.unwrap_or_default(),
                ..Self::default()
            };
        }
        let middle = (low + high) / 2.0;
        let origin = origin.unwrap_or(middle);

        let mut scene = Self {
            origin,
            centre: (middle - origin).as_vec3(),
            radius: ((high - low).length() / 2.0) as f32,
            ..Self::default()
        };
        scene.vertices.reserve(walls.len() * 24);
        scene.triangles.reserve(walls.len() * 36);
        scene.lines.reserve(walls.len() * 24);
        for (id, corners) in walls {
            scene.add(id, corners.map(|c| (c - origin).as_vec3()));
        }
        scene
    }

    fn add(&mut self, id: ElementId, corners: [Vec3; 8]) {
        let element = self.elements.len() as u32 + 1;
        let middle = corners.iter().sum::<Vec3>() / 8.0;
        for (i, face) in FACES.into_iter().enumerate() {
            let [a, b, c, d] = face.map(|i| corners[i]);
            let normal = (b - a).cross(d - a).normalize_or_zero();
            let outward = if normal.dot(a - middle) < 0.0 {
                -normal
            } else {
                normal
            };
            let first = self.vertices.len() as u32;
            self.vertices.extend([a, b, c, d].map(|p| Vertex {
                position: p.to_array(),
                normal: outward.to_array(),
                element,
            }));
            self.triangles.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
            let edges: &[u32] = match i {
                // Base and top give their outlines, and the long faces the verticals.
                0 | 1 => &[0, 1, 1, 2, 2, 3, 3, 0],
                2 | 4 => &[1, 2, 3, 0],
                _ => &[],
            };
            self.lines.extend(edges.iter().map(|i| first + i));
        }
        self.elements.push((id, corners));
    }

    pub fn len(&self) -> usize {
        self.elements.len()
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Centre of a sphere that holds everything.
    pub fn centre(&self) -> Vec3 {
        self.centre
    }

    /// Radius of that sphere.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    pub(crate) fn marker(&self, id: ElementId) -> u32 {
        let found = self.elements.iter().position(|(e, _)| *e == id);
        found.map_or(0, |i| i as u32 + 1)
    }

    /// The nearest element the ray hits.
    // ponytail: linear scan; add a BVH if picking or hover gets slow on large models.
    pub fn pick(&self, ray: Ray) -> Option<ElementId> {
        self.elements
            .iter()
            .filter_map(|(id, corners)| Some((hit(ray, corners)?, *id)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

/// Distance to where `ray` enters the box, using its own axes.
fn hit(ray: Ray, corners: &[Vec3; 8]) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for other in [1, 3, 4] {
        let side = corners[other] - corners[0];
        let length = side.length();
        let axis = side / length;
        let start = (ray.origin - corners[0]).dot(axis);
        let speed = ray.direction.dot(axis);
        if speed.abs() < 1e-9 {
            if !(0.0..=length).contains(&start) {
                return None;
            }
            continue;
        }
        let (a, b) = (-start / speed, (length - start) / speed);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}
