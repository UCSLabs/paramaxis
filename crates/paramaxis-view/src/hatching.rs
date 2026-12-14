//! Patterns on faces that are looked at, such as courses of bricks on walls and
//! tiles on roofs. The GPU works them out for each pixel, and for paper they
//! are lines, less whatever is hidden.

use std::collections::BTreeMap;
use std::sync::Mutex;

use glam::{DVec2, DVec3, Vec2, Vec3};
use paramaxis_core::{Hatch, Patterns, Point2};

use crate::outline::{Grid, clip};
use crate::{Scene, Viewpoint};

/// Vertices keep the number of their pattern above the views that leave them
/// out.
pub(crate) const SHIFT: u32 = 24;
/// The bits that say which views leave out a vertex.
pub(crate) const VIEWS: u32 = (1 << SHIFT) - 1;

/// How many patterns there is room for. Faces with any more are plain.
const MOST: usize = 255;
/// How many rows of four numbers the shader has for them all.
pub(crate) const ROWS: usize = 1024;

/// Every pattern that a face has had since the program started, so that one
/// has the same number in every scene.
static KNOWN: Mutex<Vec<Hatch>> = Mutex::new(Vec::new());

fn known() -> std::sync::MutexGuard<'static, Vec<Hatch>> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The number of a pattern, where a vertex has it. 0 is none.
pub(crate) fn code(hatch: Hatch) -> u32 {
    if hatch == Hatch::None {
        return 0;
    }
    let mut known = known();
    let found = known.iter().position(|h| *h == hatch);
    let at = found.unwrap_or_else(|| {
        if known.len() < MOST {
            known.push(hatch);
        }
        known.iter().position(|h| *h == hatch).unwrap_or(MOST)
    });
    match at < MOST {
        true => (at as u32 + 1) << SHIFT,
        false => 0,
    }
}

/// How many patterns have a number.
pub(crate) fn count() -> usize {
    known().len()
}

/// What the shader looks patterns up in: for each number where its families
/// are, then the families with their dashes. Those that do not fit are left out.
pub(crate) fn table(patterns: &Patterns) -> Vec<[f32; 4]> {
    let mut rows = vec![[0.0; 4]; MOST + 1];
    for (i, hatch) in known().iter().enumerate() {
        let (families, is_real) = patterns.families(*hatch);
        // What is real is in metres, and the rest in millimetres on paper.
        let unit = if is_real { 0.001 } else { 1.0 };
        let mut own = vec![];
        for f in families {
            let (sin, cos) = f.angle.to_radians().sin_cos();
            let step: f64 = f.dashes.iter().map(|d| d.abs()).sum();
            let first = [cos, sin, f.spacing * unit, f.start[1] * unit];
            let count = f.dashes.len() as f64;
            let second = [f.start[0] * unit, f.shift * unit, step * unit, count];
            own.push(first.map(|v| v as f32));
            own.push(second.map(|v| v as f32));
            for four in f.dashes.chunks(4) {
                let mut row = [0.0; 4];
                let lengths = four.iter().map(|v| (v * unit) as f32);
                row.iter_mut().zip(lengths).for_each(|(to, v)| *to = v);
                own.push(row);
            }
        }
        if rows.len() + own.len() > ROWS {
            continue;
        }
        let is_real = f32::from(u8::from(is_real));
        rows[i + 1] = [rows.len() as f32, families.len() as f32, is_real, 0.0];
        rows.extend(own);
    }
    rows.resize(ROWS, [0.0; 4]);
    rows
}

/// Lines of patterns side by side, as a view sees them.
#[derive(Debug, Clone)]
pub struct Ruled {
    /// In metres to the right of where the view looks from, and up.
    pub lines: Vec<[Vec2; 2]>,
    /// How far apart they are there.
    pub spacing: f64,
}

/// Across a face and up it, as the shader has them. `None` if it is level.
fn axes(normal: Vec3) -> Option<[DVec3; 3]> {
    let n = normal.as_dvec3().normalize_or_zero();
    if n == DVec3::ZERO || n.z.abs() > 0.999 {
        return None;
    }
    let across = DVec3::new(-n.y, n.x, 0.0).normalize();
    Some([across, n.cross(across), n])
}

impl Scene {
    /// Where the scene is, as far as patterns need to know. Far away they only
    /// know it within a length that usual ones go into, or they would be coarse.
    pub(crate) fn hatched_from(&self) -> DVec3 {
        let origin = self.origin();
        match origin.length() < 10_000.0 {
            true => origin,
            false => origin.rem_euclid(DVec3::splat(3.6)),
        }
    }

    /// The patterns on faces that can be seen from a viewpoint, at a scale of
    /// one to so many, less those with lines closer than `least` metres.
    pub fn hatching(&self, from: &Viewpoint, scale: f64, least: f64) -> Vec<Ruled> {
        if from.see_through {
            return vec![];
        }
        let known = known().clone();
        let start = self.hatched_from();
        let right = from.forward.cross(from.up).normalize();
        let up = right.cross(from.forward);
        let flat = |v: DVec3| DVec2::new(v.dot(right.as_dvec3()), v.dot(up.as_dvec3()));
        let mut found: Vec<(f64, Vec<[Vec3; 2]>)> = vec![];
        for chunk in self.chunks.values() {
            for element in &chunk.elements {
                // Triangles of one face are filled together.
                let mut faces: BTreeMap<_, (Vec3, Vec<[Vec3; 3]>)> = BTreeMap::new();
                let (corners, _) = chunk.triangles[element.triangles.clone()].as_chunks::<3>();
                for t in corners {
                    let first = &chunk.vertices[t[0] as usize];
                    let number = first.skip >> SHIFT;
                    let normal = Vec3::from_array(first.normal);
                    let is_seen = number > 0
                        && first.skip & from.sight.bits() == 0
                        && normal.dot(from.forward) < -0.01;
                    if !is_seen {
                        continue;
                    }
                    let points = t.map(|i| Vec3::from_array(chunk.vertices[i as usize].position));
                    let way = normal.to_array().map(|v| (v * 1.0e4).round() as i32);
                    let off = (points[0].dot(normal) * 1.0e3).round() as i32;
                    let face = faces.entry((number, way, off)).or_default();
                    face.0 = normal;
                    face.1.push(points);
                }
                for ((number, ..), (normal, triangles)) in faces {
                    let Some([across, rise, n]) = axes(normal) else {
                        continue;
                    };
                    let (families, is_real) = self.patterns.families(known[number as usize - 1]);
                    let unit = if is_real { 1.0 } else { scale };
                    let deep = (triangles[0][0].as_dvec3() + start).dot(n);
                    let on_face = |p: &Vec3| {
                        let p = p.as_dvec3() + start;
                        Point2::new(p.dot(across) * 1000.0, p.dot(rise) * 1000.0)
                    };
                    let loops: Vec<[Point2; 3]> = triangles
                        .iter()
                        .map(|t| t.each_ref().map(on_face))
                        .collect();
                    let loops: Vec<_> = loops.iter().map(|l| &l[..]).collect();
                    // Closer together the more the face turns away.
                    let apart = families.iter().map(|family| {
                        let (sin, cos) = family.angle.to_radians().sin_cos();
                        let along = flat(across * cos + rise * sin);
                        let beside = flat(rise * cos - across * sin);
                        let spread = along.perp_dot(beside).abs() / along.length().max(1e-9);
                        family.spacing * unit / 1000.0 * spread
                    });
                    // All of it or nothing, as some of it would look like another.
                    let spacing = apart.fold(f64::INFINITY, f64::min);
                    if spacing < least || families.is_empty() {
                        continue;
                    }
                    let back = |p: Point2| {
                        let at = across * (p.x / 1000.0) + rise * (p.y / 1000.0) + n * deep;
                        let p = (at - start).as_vec3() - from.origin;
                        Vec3::new(p.dot(right), p.dot(up), p.dot(from.forward))
                    };
                    let lines = families
                        .iter()
                        .flat_map(|f| whole(f.lines(&loops, unit, scale)));
                    let placed = lines.filter_map(|l| {
                        let line = clip(l.map(back), |p| p.z, 0.0, from.depth)?;
                        match from.crop {
                            Some((left, right)) => clip(line, |p| p.x, left, right),
                            None => Some(line),
                        }
                    });
                    let like = |(s, _): &&mut (f64, _)| (*s - spacing).abs() < 1e-5;
                    match found.iter_mut().find(like) {
                        Some((_, all)) => all.extend(placed),
                        None => found.push((spacing, placed.collect())),
                    }
                }
            }
        }
        if found.iter().all(|(_, lines)| lines.is_empty()) {
            return vec![];
        }
        let grid = Grid::of(self, from);
        let seen = found.into_iter().map(|(spacing, lines)| Ruled {
            lines: grid.seen(&lines, |line| *line, |ends, _| ends),
            spacing,
        });
        seen.filter(|r| !r.lines.is_empty()).collect()
    }
}

/// Puts together again what the sides of triangles cut in two.
fn whole(lines: Vec<[Point2; 2]>) -> Vec<[Point2; 2]> {
    let mut joined: Vec<[Point2; 2]> = vec![];
    for line in lines {
        match joined.last_mut() {
            Some(last) if (last[1].x - line[0].x).hypot(last[1].y - line[0].y) < 0.01 => {
                last[1] = line[1]
            }
            _ => joined.push(line),
        }
    }
    joined
}
