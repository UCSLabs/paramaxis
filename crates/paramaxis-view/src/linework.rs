//! Edges that a view draws in a way of its own, and finding the edge that is
//! under the pointer.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::Vec3;
use paramaxis_core::{EdgeLine, ElementId, Place, Relined, Sight, divide, whole_edge};

use crate::camera::Ray;
use crate::cut::{Side, shorten};
use crate::scene::{Chunk, Element, Scene, Vertex, enters_box, hit, painted_end, passes};

/// How near the start of a line of sight what is there is taken to be part of
/// the same thing, in metres.
const TOUCHING: f32 = 0.01;

/// An edge that is close to the pointer.
struct Near {
    gap: f32,
    along: f32,
    at: Vec3,
    of: ElementId,
    ends: [Place; 2],
}

impl Chunk {
    fn at(&self, i: u32) -> Vec3 {
        Vec3::from_array(self.vertices[i as usize].position)
    }

    /// The lines of one of its elements, until it is cut. They are in the same
    /// order as the corners that they are between.
    fn lines_in(&self, element: &Element) -> &[[u32; 2]] {
        let (pairs, _) = self.lines.as_chunks::<2>();
        let place = |i: usize| pairs.partition_point(|p| (p[0] as usize) < i);
        &pairs[place(element.vertices.start)..place(element.vertices.end)]
    }

    fn relined(&self, edges: &BTreeMap<ElementId, Vec<Relined>>, scene: &Scene) -> Self {
        let mut new = Self {
            vertices: Vec::with_capacity(self.vertices.len()),
            triangles: self.triangles.clone(),
            lines: Vec::with_capacity(self.lines.len()),
            elements: self.elements.clone(),
            clouds: self.clouds.clone(),
            ..*self
        };
        for element in &mut new.elements {
            let pairs = self.lines_in(element);
            let moved = new.vertices.len() as i64 - element.vertices.start as i64;
            let moved = |i: u32| (i64::from(i) + moved) as u32;
            let is_loose = !element.lines.is_empty();
            let (vertex, line) = (new.vertices.len(), new.lines.len());
            let own = &self.vertices[element.vertices.clone()];
            new.vertices.extend_from_slice(own);
            for i in &mut new.triangles[element.triangles.clone()] {
                *i = moved(*i);
            }
            let Some(edges) = edges.get(&element.id) else {
                new.lines.extend(pairs.iter().flatten().map(|i| moved(*i)));
                element.vertices = vertex..new.vertices.len();
                if is_loose {
                    element.lines = line..new.lines.len();
                }
                continue;
            };
            for pair in pairs {
                let like = self.vertices[pair[0] as usize];
                let ends = pair.map(|i| scene.place(self.at(i)));
                for (edge, run) in divide(edges, &ends) {
                    let end = match edge.map(|e| e.graphics) {
                        None => like,
                        Some(None) => continue,
                        own @ Some(Some(_)) => painted_end(like, own.flatten(), true),
                    };
                    for pair in run.windows(2) {
                        for place in [pair[0], pair[1]] {
                            new.lines.push(new.vertices.len() as u32);
                            new.vertices.push(Vertex {
                                position: scene.found(place).to_array(),
                                ..end
                            });
                        }
                    }
                }
            }
            element.vertices = vertex..new.vertices.len();
            if is_loose {
                element.lines = line..new.lines.len();
            }
        }
        new
    }
}

impl Scene {
    /// Where a place in the model is in the scene.
    fn found(&self, [x, y, z]: Place) -> Vec3 {
        self.locate(paramaxis_core::Point2::new(x, y), z)
    }

    /// The same scene with some edges drawn otherwise, or left out.
    pub fn relined(&self, edges: &BTreeMap<ElementId, Vec<Relined>>) -> Self {
        let mut scene = Self {
            chunks: self.chunks.clone(),
            origin: self.origin,
            patterns: self.patterns.clone(),
            ..Self::default()
        };
        for chunk in scene.chunks.values_mut() {
            if chunk.elements.iter().any(|e| edges.contains_key(&e.id)) {
                *chunk = Arc::new(chunk.relined(edges, self));
            }
        }
        scene.measure();
        scene
    }

    /// The edge nearest to the pointer that can be seen and is not drawn as
    /// `line` already, from one end to the other. Those left out, which are
    /// only among `edges`, count too.
    ///
    /// `shown` is this scene as far as it is in sight. Nothing in it hides an
    /// edge if the view sees through it all.
    pub fn edge_at(
        &self,
        ray: Ray,
        sight: impl Into<Sight>,
        (shown, see_through): (&Self, bool),
        edges: &BTreeMap<ElementId, Vec<Relined>>,
        line: EdgeLine,
    ) -> Option<(ElementId, Vec<[Place; 2]>)> {
        let sight = sight.into().bits();
        let sides = shown.within.map(|within| Side::all(&within, self.origin));
        let mut near = vec![];
        for (chunk, element) in self.elements().filter(|(_, e)| e.lines.is_empty()) {
            let own = edges.get(&element.id).map_or(&[][..], Vec::as_slice);
            let mut add = |ends: [Vec3; 2]| {
                let part = match &sides {
                    Some(sides) => shorten(sides, ends),
                    None => Some(ends),
                };
                let found = part.and_then(|[a, b]| passes(ray, a, b));
                let found = found.filter(|(along, ..)| *along <= ray.reach);
                near.extend(found.map(|(along, gap, at)| Near {
                    gap,
                    along,
                    at,
                    of: element.id,
                    ends: ends.map(|p| self.place(p)),
                }));
            };
            for pair in chunk.lines_in(element) {
                if chunk.vertices[pair[0] as usize].skip & sight == 0 {
                    add(pair.map(|i| chunk.at(i)));
                }
            }
            for left_out in own.iter().filter(|e| e.graphics.is_none()) {
                add(left_out.ends.map(|p| self.found(p)));
            }
        }
        // Of those that look like one, the nearest.
        let rank = |n: &Near| ((n.gap * 2000.0).round(), n.along);
        near.sort_by(|a, b| {
            let ((a, p), (b, q)) = (rank(a), rank(b));
            a.total_cmp(&b).then(p.total_cmp(&q))
        });
        let found = near.into_iter().find(|n| {
            let own = edges.get(&n.of).map_or(&[][..], Vec::as_slice);
            let parts = divide(own, &n.ends);
            let is_so = |e: &Option<&Relined>| e.map_or(EdgeLine::Usual, |e| e.line) == line;
            !parts.iter().all(|(e, _)| is_so(e)) && (see_through || !shown.hides(ray, n, sight))
        })?;
        let (chunk, element) = self.elements().find(|(_, e)| e.id == found.of)?;
        let drawn = chunk.lines_in(element).iter();
        let mut lines: Vec<_> = drawn
            .filter(|p| chunk.vertices[p[0] as usize].skip & sight == 0)
            .map(|p| p.map(|i| self.place(chunk.at(i))))
            .collect();
        let own = edges.get(&found.of).into_iter().flatten();
        lines.extend(own.filter(|e| e.graphics.is_none()).map(|e| {
            // As near as the scene has it, which is how it was found.
            e.ends.map(|p| self.place(self.found(p)))
        }));
        let from = lines.iter().position(|l| *l == found.ends)?;
        Some((found.of, whole_edge(&lines, from)))
    }

    /// Whether something is between an edge and where it is seen from.
    fn hides(&self, ray: Ray, near: &Near, sight: u32) -> bool {
        let is_flat = ray.slack.1 == 0.0;
        let (back, reach) = match is_flat {
            true => (-ray.direction, near.along),
            false => {
                let back = ray.origin - near.at;
                (back.normalize_or_zero(), back.length())
            }
        };
        let back = Ray {
            origin: near.at,
            direction: back,
            reach,
            slack: (0.0, 0.0),
        };
        let mut around = self
            .elements()
            .filter(|(_, e)| enters_box(back, e.low, e.high));
        around.any(|(chunk, e)| {
            let (corners, _) = chunk.triangles[e.triangles.clone()].as_chunks::<3>();
            corners.iter().any(|t| {
                chunk.vertices[t[0] as usize].skip & sight == 0
                    && hit(back, t.map(|i| chunk.at(i)))
                        .is_some_and(|d| d > TOUCHING && d < reach - TOUCHING / 10.0)
            })
        })
    }
}
