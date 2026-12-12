use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use glam::{DVec3, Vec3};
use paramaxis_core::{ElementId, Point2, WallShape};

use crate::Ray;

const MM_PER_M: f64 = 1000.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

/// Triangles and edges of a model, ready for the GPU, plus what picking needs.
///
/// Coordinates are metres from an origin near the model, so `f32` stays precise
/// on sites far from the survey origin.
#[derive(Debug, Default)]
pub struct Scene {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) triangles: Vec<u32>,
    pub(crate) lines: Vec<u32>,
    elements: Vec<Element>,
    /// Where the scene's origin is in the model, in metres.
    origin: DVec3,
    centre: Vec3,
    radius: f32,
}

#[derive(Debug)]
struct Element {
    id: ElementId,
    /// The element's share of `triangles`.
    triangles: Range<usize>,
    low: Vec3,
    high: Vec3,
}

impl Scene {
    /// Builds a scene with its origin at the middle of the model.
    pub fn new(shapes: &BTreeMap<ElementId, WallShape>) -> Self {
        Self::build(shapes, None)
    }

    /// Rebuilds after an edit, keeping the origin so that cameras stay put.
    pub fn updated(&self, shapes: &BTreeMap<ElementId, WallShape>) -> Self {
        Self::build(shapes, (!self.is_empty()).then_some(self.origin))
    }

    fn build(shapes: &BTreeMap<ElementId, WallShape>, origin: Option<DVec3>) -> Self {
        let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        for shape in shapes.values() {
            let g = &shape.geometry;
            for p in shape.outline() {
                low = low.min(DVec3::new(p.x, p.y, g.base_elevation) / MM_PER_M);
                high = high.max(DVec3::new(p.x, p.y, g.top_elevation) / MM_PER_M);
            }
        }
        if shapes.is_empty() {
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
        scene.vertices.reserve(shapes.len() * 26);
        scene.triangles.reserve(shapes.len() * 48);
        scene.lines.reserve(shapes.len() * 24);
        for (id, shape) in shapes {
            scene.add(*id, shape);
        }
        scene
    }

    fn vertex(&mut self, position: Vec3, normal: Vec3) -> u32 {
        self.vertices.push(Vertex {
            position: position.to_array(),
            normal: normal.to_array(),
        });
        self.vertices.len() as u32 - 1
    }

    /// Adds a wall as an upright prism.
    fn add(&mut self, id: ElementId, shape: &WallShape) {
        let g = &shape.geometry;
        let outline = shape.outline();
        let ring = |z: f64| -> Vec<Vec3> {
            let at = |p: &Point2| (DVec3::new(p.x, p.y, z) / MM_PER_M - self.origin).as_vec3();
            outline.iter().map(at).collect()
        };
        let (base, top) = (ring(g.base_elevation), ring(g.top_elevation));
        let first = self.triangles.len();
        let count = base.len();
        // Edges run along the exterior, round the far end, back along the
        // interior, then round the near end.
        let far = shape.end_points();
        let [near_joined, far_joined] = shape.joined();
        let hidden = |edge: usize| match edge {
            0 => false,
            e if e < far => far_joined,
            e if e == far => false,
            _ => near_joined,
        };

        for (points, normal) in [(&base, -Vec3::Z), (&top, Vec3::Z)] {
            // A fan from the middle copes with ends that are not convex.
            let middle = points.iter().sum::<Vec3>() / count as f32;
            let hub = self.vertex(middle, normal);
            let rim: Vec<_> = points.iter().map(|p| self.vertex(*p, normal)).collect();
            for i in 0..count {
                let next = (i + 1) % count;
                self.triangles.extend([hub, rim[i], rim[next]]);
                // Joined walls read as one, so the cut between them is not drawn.
                if !hidden(i) {
                    self.lines.extend([rim[i], rim[next]]);
                }
            }
        }
        let middle = base.iter().sum::<Vec3>() / count as f32;
        for i in 0..count {
            let next = (i + 1) % count;
            let side = base[next] - base[i];
            let normal = side.cross(Vec3::Z).normalize_or_zero();
            let outward = if normal.dot(base[i] - middle) < 0.0 {
                -normal
            } else {
                normal
            };
            let [a, b, c, d] =
                [base[i], base[next], top[next], top[i]].map(|p| self.vertex(p, outward));
            self.triangles.extend([a, b, c, a, c, d]);
            // A corner inside a join is not an edge of either wall.
            if !(hidden(i) && hidden((i + count - 1) % count)) {
                self.lines.extend([a, d]);
            }
        }
        let all = || base.iter().chain(&top);
        self.elements.push(Element {
            id,
            triangles: first..self.triangles.len(),
            low: all().copied().fold(Vec3::INFINITY, Vec3::min),
            high: all().copied().fold(Vec3::NEG_INFINITY, Vec3::max),
        });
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

    /// Triangles of some of the elements.
    pub(crate) fn triangles_of(&self, ids: &BTreeSet<ElementId>) -> Vec<u32> {
        let chosen = self.elements.iter().filter(|e| ids.contains(&e.id));
        chosen
            .flat_map(|e| &self.triangles[e.triangles.clone()])
            .copied()
            .collect()
    }

    /// The nearest element the ray hits.
    // ponytail: linear scan; add a BVH if picking or hover gets slow on large models.
    pub fn pick(&self, ray: Ray) -> Option<ElementId> {
        self.elements
            .iter()
            .filter(|e| enters_box(ray, e.low, e.high))
            .filter_map(|e| {
                let (corners, _) = self.triangles[e.triangles.clone()].as_chunks::<3>();
                let point = |i: u32| Vec3::from_array(self.vertices[i as usize].position);
                let hits = corners.iter().filter_map(|t| hit(ray, t.map(point)));
                Some((hits.min_by(f32::total_cmp)?, e.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

fn enters_box(ray: Ray, low: Vec3, high: Vec3) -> bool {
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
fn hit(ray: Ray, [a, b, c]: [Vec3; 3]) -> Option<f32> {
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
