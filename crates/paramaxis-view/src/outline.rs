//! Line drawings of a scene: its edges, less whatever is hidden behind faces.

use glam::{Vec2, Vec3};

use paramaxis_core::{ElementId, Graphics, Sight};

use crate::Scene;
use crate::scene::{keeps_color, paint_of};

/// A level or tilted view without perspective, from which lines are drawn.
#[derive(Debug, Clone, Copy)]
pub struct Viewpoint {
    /// A point on the plane where the view starts. Anything nearer is cut away.
    pub origin: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    /// How far it sees.
    pub depth: f32,
    pub sight: Sight,
    /// Whether faces hide nothing.
    pub see_through: bool,
    /// Left and right limits, measured from the origin.
    pub crop: Option<(f32, f32)>,
}

/// How far in front a face must be to hide a line, in metres, so that faces do
/// not hide their own edges.
const BIAS: f32 = 0.004;
/// The longest gap between places where a line is tested.
const STEP: f32 = 0.05;
const MOST_STEPS: usize = 400;

/// A triangle seen from the front, with its depth as a function of position.
struct Face {
    corners: [Vec2; 3],
    /// Depth is `slope · p + base`.
    slope: Vec2,
    base: f32,
}

impl Face {
    fn new(points: [Vec3; 3]) -> Option<Self> {
        let [a, b, c] = points;
        let (ab, ac) = (b - a, c - a);
        let area = ab.truncate().perp_dot(ac.truncate());
        // Seen edge on, it hides nothing.
        if area.abs() < 1e-7 {
            return None;
        }
        let slope = Vec2::new(
            (ab.z * ac.y - ac.z * ab.y) / area,
            (ab.x * ac.z - ac.x * ab.z) / area,
        );
        let mut corners = points.map(Vec3::truncate);
        if area < 0.0 {
            corners.swap(1, 2);
        }
        Some(Self {
            corners,
            slope,
            base: a.z - slope.dot(a.truncate()),
        })
    }

    fn hides(&self, p: Vec3) -> bool {
        let at = p.truncate();
        let depth = self.slope.dot(at) + self.base;
        // What is nearer than the start of the view has been cut away.
        if depth < -1e-4 || depth > p.z - BIAS {
            return false;
        }
        (0..3).all(|i| {
            let (a, b) = (self.corners[i], self.corners[(i + 1) % 3]);
            let side = b - a;
            side.perp_dot(at - a) >= -1e-4 * side.length()
        })
    }
}

/// Faces by the part of the view they cover.
pub(crate) struct Grid {
    low: Vec2,
    cell: f32,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
    faces: Vec<Face>,
}

impl Grid {
    fn new(faces: Vec<Face>) -> Self {
        let points = || faces.iter().flat_map(|f| f.corners);
        let low = points().fold(Vec2::INFINITY, Vec2::min);
        let high = points().fold(Vec2::NEG_INFINITY, Vec2::max);
        let size = if faces.is_empty() {
            Vec2::ONE
        } else {
            (high - low).max(Vec2::splat(0.1))
        };
        let cell = (size.x.max(size.y) / 300.0).max(0.25);
        let columns = (size.x / cell) as usize + 1;
        let rows = (size.y / cell) as usize + 1;
        let mut grid = Self {
            low,
            cell,
            columns,
            rows,
            cells: vec![vec![]; columns * rows],
            faces: vec![],
        };
        for (i, face) in faces.iter().enumerate() {
            let [a, b, c] = face.corners;
            let (x0, y0) = grid.cell_of(a.min(b).min(c) - 1e-3);
            let (x1, y1) = grid.cell_of(a.max(b).max(c) + 1e-3);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    grid.cells[y * columns + x].push(i as u32);
                }
            }
        }
        grid.faces = faces;
        grid
    }

    fn cell_of(&self, p: Vec2) -> (usize, usize) {
        let at = ((p - self.low) / self.cell).max(Vec2::ZERO);
        (
            (at.x as usize).min(self.columns - 1),
            (at.y as usize).min(self.rows - 1),
        )
    }

    fn hides(&self, p: Vec3) -> bool {
        if self.faces.is_empty() {
            return false;
        }
        let (x, y) = self.cell_of(p.truncate());
        let here = &self.cells[y * self.columns + x];
        here.iter().any(|i| self.faces[*i as usize].hides(p))
    }

    /// The parts of a line that can be seen.
    fn visible(&self, [a, b]: [Vec3; 2], mut found: impl FnMut([Vec2; 2])) {
        let length = (b - a).truncate().length();
        if length < 1e-4 {
            return;
        }
        let steps = ((length / STEP).ceil() as usize).clamp(2, MOST_STEPS);
        let at = |part: f32| a.lerp(b, part);
        // Tested just inside its ends, which other things often touch.
        let part = |i: usize| (i as f32 / steps as f32).clamp(0.002, 0.998);
        let mut from = None;
        let mut hidden = true;
        for i in 0..=steps {
            let now = self.hides(at(part(i)));
            if now != hidden {
                // Home in on where it passes behind something, or comes out.
                let change = if i == 0 {
                    0.0
                } else {
                    let (mut low, mut high) = (part(i - 1), part(i));
                    for _ in 0..10 {
                        let middle = (low + high) / 2.0;
                        if self.hides(at(middle)) == hidden {
                            low = middle;
                        } else {
                            high = middle;
                        }
                    }
                    high
                };
                match from.take() {
                    None => from = Some(change),
                    Some(start) => found([at(start), at(change)].map(Vec3::truncate)),
                }
                hidden = now;
            }
        }
        if let Some(start) = from {
            found([at(start).truncate(), b.truncate()]);
        }
    }
}

/// Shortens a line to where `value` is between two limits along it.
pub(crate) fn clip(
    line: [Vec3; 2],
    value: fn(Vec3) -> f32,
    low: f32,
    high: f32,
) -> Option<[Vec3; 2]> {
    let [a, b] = line;
    let (p, q) = (value(a), value(b));
    if p.max(q) < low || p.min(q) > high {
        return None;
    }
    let cut = |v: f32| match (p, q) {
        _ if v < low => a.lerp(b, (low - p) / (q - p)),
        _ if v > high => a.lerp(b, (high - p) / (q - p)),
        _ if v == p => a,
        _ => b,
    };
    Some([cut(p), if q < low || q > high { cut(q) } else { b }])
}

impl Scene {
    /// Every edge that can be seen from a viewpoint, in metres to the right of
    /// its origin and up from it.
    pub fn outline(&self, from: &Viewpoint) -> Vec<[Vec2; 2]> {
        let lines = self.painted_outline(from).into_iter();
        lines.map(|(ends, ..)| ends).collect()
    }

    /// The same, with how the view draws each, and whether it keeps its own
    /// colour where faces have the colour.
    pub fn painted_outline(&self, from: &Viewpoint) -> Vec<([Vec2; 2], Graphics, bool)> {
        let lines = self.owned_outline(from).into_iter();
        lines
            .map(|(ends, paint, keeps, _)| (ends, paint, keeps))
            .collect()
    }

    /// The same, with the element that each is an edge of, where that is known.
    pub fn owned_outline(
        &self,
        from: &Viewpoint,
    ) -> Vec<([Vec2; 2], Graphics, bool, Option<ElementId>)> {
        let seen = from.placed();
        let mut lines = vec![];
        for chunk in self.chunks.values() {
            let shown = |i: u32| chunk.vertices[i as usize].skip & from.sight.bits() == 0;
            // Whose each corner is, by where their shares start.
            let mut spans: Vec<_> = chunk
                .elements
                .iter()
                .filter(|e| !e.vertices.is_empty())
                .map(|e| (e.vertices.clone(), e.id))
                .collect();
            spans.sort_by_key(|(range, _)| range.start);
            let owner = |i: u32| {
                let i = i as usize;
                let at = spans.partition_point(|(range, _)| range.start <= i);
                let (range, id) = spans.get(at.checked_sub(1)?)?;
                range.contains(&i).then_some(*id)
            };
            let (ends, _) = chunk.lines.as_chunks::<2>();
            let ends = ends.iter().filter(|e| shown(e[0]));
            lines.extend(ends.filter_map(|e| {
                let end = &chunk.vertices[e[0] as usize];
                let paint = (paint_of(end), keeps_color(end), owner(e[0]));
                let line = e.map(|i| seen(chunk.vertices[i as usize].position));
                let line = clip(line, |p| p.z, 0.0, from.depth)?;
                let line = match from.crop {
                    Some((left, right)) => clip(line, |p| p.x, left, right)?,
                    None => line,
                };
                Some((line, paint))
            }));
        }
        let grid = Grid::of(self, from);
        grid.seen(
            &lines,
            |(line, _)| *line,
            |ends, (_, (paint, own, id))| (ends, *paint, *own, *id),
        )
    }
}

impl Viewpoint {
    /// Where things in the scene are from here: to the right, up and away.
    fn placed(&self) -> impl Fn([f32; 3]) -> Vec3 {
        let Self {
            origin, forward, ..
        } = *self;
        let right = forward.cross(self.up).normalize();
        let up = right.cross(forward);
        move |p| {
            let p = Vec3::from_array(p) - origin;
            Vec3::new(p.dot(right), p.dot(up), p.dot(forward))
        }
    }
}

impl Grid {
    /// Every face that hides something from a viewpoint.
    pub(crate) fn of(scene: &Scene, from: &Viewpoint) -> Self {
        if from.see_through {
            return Self::new(vec![]);
        }
        let seen = from.placed();
        let mut faces = vec![];
        for chunk in scene.chunks.values() {
            let points: Vec<_> = chunk.vertices.iter().map(|v| seen(v.position)).collect();
            let (corners, _) = chunk.triangles.as_chunks::<3>();
            let shown = |i: u32| chunk.vertices[i as usize].skip & from.sight.bits() == 0;
            let corners = corners.iter().filter(|t| shown(t[0]));
            let triangles = corners.map(|t| t.map(|i| points[i as usize]));
            let ahead = triangles.filter(|t| t.iter().any(|p| p.z > 0.0));
            faces.extend(ahead.filter_map(Face::new));
        }
        Self::new(faces)
    }

    /// The parts of many things that can be seen, each the line of one.
    pub(crate) fn seen<T: Sync, U: Send>(
        &self,
        all: &[T],
        line: impl Fn(&T) -> [Vec3; 2] + Sync,
        make: impl Fn([Vec2; 2], &T) -> U + Sync,
    ) -> Vec<U> {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let share = all.len().div_ceil(cores).max(200);
        let (line, make) = (&line, &make);
        std::thread::scope(|scope| {
            let parts = all.chunks(share).map(|part| {
                scope.spawn(move || {
                    let mut found = vec![];
                    for one in part {
                        self.visible(line(one), |seen| found.push(make(seen, one)));
                    }
                    found
                })
            });
            let parts: Vec<_> = parts.collect();
            let parts = parts.into_iter();
            parts
                .flat_map(|p| p.join().expect("drawing lines does not panic"))
                .collect()
        })
    }
}
